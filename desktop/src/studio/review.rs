// SPDX-License-Identifier: MIT
//! Operate on a separate in-memory review of previously verified project bytes.
//! No file paths or commands are accepted from the webview or the companion.
use super::*;
use crate::windows::{self, display, job::Job, replay::Sample, Completed, Display};
use std::{
    io::{BufRead, BufReader, Write},
    os::windows::process::CommandExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

const ROLES: [&str; 3] = ["Designer", "Editor", "Engineer"];
const OPS: [&[&str]; 3] = [&["mesh", "rotate"], &["draft"], &["source", "highlight"]];

fn operation(
    line: &str,
    screen: &Display,
    steps: &mut [usize; 3],
    expected: &[String; 3],
    ms: u64,
) -> Result<Sample> {
    let split = line.split('|').collect::<Vec<_>>();
    if split.len() != 5 {
        return Err("Unknown Windows response.".into());
    }
    let n = split[0]
        .parse::<usize>()
        .map_err(|_| "Unknown review worker.")?;
    let x = split[2].parse::<i32>().map_err(|_| "Invalid review X.")?;
    let y = split[3].parse::<i32>().map_err(|_| "Invalid review Y.")?;
    if !screen.contains(x, y)
        || n >= 3
        || OPS[n].get(steps[n]) != Some(&split[1])
        || split[4] != expected[n]
    {
        return Err("The review control, screen or document changed.".into());
    }
    steps[n] += 1;
    Ok(Sample {
        slot: n,
        role: ROLES[n].to_string(),
        action: split[1].to_string(),
        x,
        y,
        elapsed_ms: ms,
        readback_hash: expected[n].clone(),
    })
}

pub fn inspect(
    base: &Path,
    project: &Project,
    preflight: &[Display],
    target: &Display,
    stop: &AtomicBool,
    emit: impl Fn(&Sample),
) -> Result<(Completed, PathBuf)> {
    let stored = &project.plan;
    let current = windows::displays()?;
    if current != preflight {
        return Err("Display setup changed. Review the display again.".into());
    }
    let screen = display::select(&current, Some(target))?;
    directory(&stored.dir)?;
    let records = verify(
        &path_read(&stored.dir.join("receipts.jsonl"), 256 * 1024)?,
        &project.anchor,
    )?;
    if records.last().map(|r| r.tool_invocations.as_slice())
        != Some(&["studio.complete".to_string()][..])
        || path_read(&stored.dir.join("plan.json"), 8192)? != stored.manifest
    {
        return Err("Incomplete project plan.".into());
    }
    for i in 0..PATHS.len() {
        stored.read(i)?;
    }
    let model = stored.read(0)?;
    let draft = &stored.preview.draft;
    let source = stored.read(2)?;
    if stored.read(1)? != draft.encode()? || source != stored.preview.code.text.as_bytes() {
        return Err("Review input changed.".into());
    }
    let expected = [hash(&model), hash(&draft.body), hash(&source)];
    let payload = format!(
        "{}\n{}\n{}\n{}\n",
        STANDARD.encode(&model),
        STANDARD.encode(&draft.body),
        STANDARD.encode(&source),
        screen.id
    );
    let exe = windows::executable()?;
    let guard = Job::new()?;
    if stop.load(Ordering::SeqCst) {
        return Err("Review cancelled.".into());
    }
    let run = token();
    let dir = base.join(format!("review-{run}"));
    let key = identity(base)?;
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    directory(&dir)?;
    let mut chain = Chain::new(
        &dir.join("receipts.jsonl"),
        &run,
        &hash(rand::random::<[u8; 32]>()),
        key,
    )?;
    let policy = hash(bytes(&(
        "studio.review.v1",
        "approved-once/no-send/no-print/keep-edits-only",
        option_env!("SWARM_HOST_SHA256"),
        &screen,
    ))?);
    let plan = hash(bytes(&(&policy, &project.anchor.final_hash, &expected))?);
    let mut state = plan.clone();
    chain.record(
        &plan,
        &policy,
        &state,
        &state,
        "review.start",
        "prepared",
        "none",
    )?;
    let mut child = Command::new(exe)
        .args(["studio", "--display"])
        .current_dir(&dir)
        .env(
            "SWARM_APPROVED_DISPLAY",
            serde_json::to_string(&screen).map_err(|_| "Invalid monitor selection.")?,
        )
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|_| "Windows review unavailable.")?;
    guard.bind(&mut child)?;
    let mut changed = false;
    let mut samples = Vec::new();
    let result = (|| -> Result<()> {
        let mut input = child.stdin.take().ok_or("Unable to start the review.")?;
        let write = thread::spawn(move || input.write_all(payload.as_bytes()));
        let output = child.stdout.take().ok_or("Unable to read the review.")?;
        let (tx, rx) = mpsc::sync_channel(8);
        thread::spawn(move || {
            for line in BufReader::new(output.take(128 * 1024)).lines() {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut steps = [0usize; 3];
        let mut edited = None;
        let start = Instant::now();
        loop {
            if stop.load(Ordering::SeqCst) || start.elapsed() > Duration::from_secs(200) {
                return Err("Review stopped. No message was sent.".into());
            }
            let line = match rx.recv_timeout(Duration::from_millis(40)) {
                Ok(line) => line.map_err(|_| "Windows review interrupted.")?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => {
                    match child.try_wait().map_err(|_|"Could not inspect the review.")?{
                        None=>{thread::sleep(Duration::from_millis(12));continue},
                        Some(status) if status.success()=>break,
                        Some(status)=>return Err(match status.code(){
                            Some(5)=>"Review closed. No email sent.",
                            Some(11)=>"Display unavailable or changed. Refresh your display selection.",
                            _=>"Windows could not verify a review control. Keep the workspace visible and try again.",
                        }.into())
                    }
                }
            };
            if edited.is_some() {
                return Err("Unexpected event after approval.".into());
            }
            if let Some(body) = line.strip_prefix("draft64|") {
                if steps != [2, 1, 2] || body.len() > 86000 {
                    return Err("Draft review incomplete.".into());
                }
                let body = STANDARD
                    .decode(body)
                    .map_err(|_| "Invalid draft encoding.")?;
                let text = String::from_utf8(body).map_err(|_| "Invalid draft text.")?;
                if text == draft.body || text.encode_utf16().count() > 16000 {
                    return Err("Unexpected draft change.".into());
                }
                edited = Some(Draft {
                    body: text,
                    ..draft.clone()
                });
                continue;
            }
            let e = operation(
                &line,
                &screen,
                &mut steps,
                &expected,
                start.elapsed().as_millis() as u64,
            )?;
            let next = e.commitment("studio", &screen)?;
            let op = format!("review.{}.{}.{}", e.slot, e.role, e.action);
            chain.record(&plan, &policy, &state, &next, &op, "verified", "none")?;
            state = next;
            emit(&e);
            samples.push(e);
        }
        write
            .join()
            .map_err(|_| "Review input unavailable.")?
            .map_err(|_| "Could not transfer project.")?;
        if steps != [2, 1, 2] || stop.load(Ordering::SeqCst) {
            return Err("Incomplete review.".into());
        }
        if let Some(edit) = edited {
            let mail = edit.encode()?;
            let next = hash(&mail);
            chain.record(
                &plan,
                &policy,
                &state,
                &next,
                "review.keep_edits",
                "prepared",
                "none",
            )?;
            let file = dir.join("Draft.eml");
            directory(&dir)?;
            create(&file, &mail)?;
            if path_read(&file, 128 * 1024)? != mail {
                return Err("Could not verify draft.".into());
            }
            chain.record(
                &plan,
                &policy,
                &next,
                &next,
                "review.draft_readback",
                "verified",
                "none",
            )?;
            state = next;
            changed = true;
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    let complete = result.is_ok();
    chain.record(
        &plan,
        &policy,
        &state,
        &state,
        if complete {
            "review.complete"
        } else {
            "review.stop"
        },
        if complete { "verified" } else { "failed" },
        "none",
    )?;
    verify(
        &path_read(&dir.join("receipts.jsonl"), 256 * 1024)?,
        &chain.anchor,
    )?;
    create(&dir.join("anchor.json"), &bytes(&chain.anchor)?)?;
    create(
        &dir.join("review.json"),
        &bytes(
            &serde_json::json!({"display":screen,"events":samples,"version":1,"mode":"studio"}),
        )?,
    )?;
    result?;
    Ok((
        Completed {
            review_anchor: None,
            anchor: chain.anchor,
            folder: format!("review-{run}"),
            message: if changed {
                "Edited Draft.eml verified · Original preserved · Nothing sent"
            } else {
                "Model rotated · Draft staged · Source inspected · Nothing sent"
            }
            .into(),
        },
        dir,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn operator_order_and_document_digest_are_bound() {
        let display:Display=serde_json::from_str(r#"{"id":"\\\\.\\DISPLAY1","x":0,"y":0,"width":1920,"height":1040,"primary":true,"dpi":96}"#).unwrap();
        let inputs = [hash("mesh"), hash("mail"), hash("source")];
        let mut pos = [0usize; 3];
        for wrong in ["0|rotate|3|4", "1|draft|5|6", "8|mesh|5|6", "0|mesh|-1|6"] {
            assert!(operation(
                &format!("{wrong}|{}", inputs[0]),
                &display,
                &mut pos,
                &inputs,
                100
            )
            .is_err());
        }
        for (i, op) in [
            (0, "mesh"),
            (2, "source"),
            (0, "rotate"),
            (2, "highlight"),
            (1, "draft"),
        ] {
            let line = format!("{i}|{op}|120|245|{}", inputs[i]);
            operation(&line, &display, &mut pos, &inputs, 150).unwrap();
            assert!(operation(&line, &display, &mut pos, &inputs, 200).is_err());
        }
        assert_eq!(pos, [2, 1, 2])
    }
}
