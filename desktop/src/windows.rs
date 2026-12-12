// SPDX-License-Identifier: MIT
//! One operator-selected Windows operation. No shell, synthetic keys or global mouse injection.
pub(crate) mod access;
pub(crate) mod capture;
pub(crate) mod display;
pub(crate) mod focus;
pub(crate) mod job;
pub(crate) mod notepad;
pub(crate) mod office;
pub(crate) mod powerpoint;
pub mod replay;
mod revisions;
pub(crate) mod worker;
use crate::{
    audit::{directory, token},
    chat::Turn,
    proof::*,
};
use base64::{engine::general_purpose::STANDARD, Engine};
pub use display::{inventory as displays, Display};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs,
    io::{BufRead, BufReader, Read},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Serialize)]
pub struct Completed {
    #[serde(skip_serializing_if = "Option::is_none")]
    pub review_anchor: Option<Anchor>,
    pub anchor: Anchor,
    pub message: String,
    pub folder: String,
}
pub(crate) fn calculation(input: &str) -> Result<(String, Vec<(String, String)>)> {
    let s = input.trim();
    let pos = s
        .find(['+', '-', '*'])
        .ok_or("Use +, - or * between two whole numbers.")?;
    let (left, right) = s.split_at(pos);
    let number = |x: &str| -> Result<i64> {
        if x.is_empty()
            || x.len() > 6
            || !x.bytes().all(|b| b.is_ascii_digit())
            || (x.len() > 1 && x.starts_with('0'))
        {
            return Err("Use two numbers between 0 and 999999 without leading zeros.".into());
        }
        x.parse().map_err(|_| "Invalid number".into())
    };
    let a = number(left)?;
    let b = number(&right[1..])?;
    let result = match right.as_bytes()[0] {
        b'+' => a + b,
        b'-' => a - b,
        _ => a * b,
    }
    .to_string();
    let mut checks = vec![("open".into(), hash("0"))];
    let mut value = String::new();
    for ch in s.chars() {
        if ch.is_ascii_digit() {
            value.push(ch);
            checks.push((format!("num{ch}Button"), hash(&value)))
        } else {
            checks.push((
                match ch {
                    '+' => "plusButton",
                    '-' => "minusButton",
                    _ => "multiplyButton",
                }
                .into(),
                hash(&value),
            ));
            value.clear()
        }
    }
    checks.push(("equalButton".into(), hash(&result)));
    Ok((result, checks))
}
pub(crate) fn executable() -> Result<PathBuf> {
    pinned_companion().map(|(path, _)| path)
}
fn pinned_companion() -> Result<(PathBuf, fs::File)> {
    use windows_sys::Win32::Storage::FileSystem::*;
    const UNSAFE_ATTRIBUTES: u32 = FILE_ATTRIBUTE_OFFLINE
        | FILE_ATTRIBUTE_RECALL_ON_DATA_ACCESS
        | FILE_ATTRIBUTE_RECALL_ON_OPEN
        | FILE_ATTRIBUTE_REPARSE_POINT
        | FILE_ATTRIBUTE_UNPINNED;
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("No runtime folder")?.join("runtime");
    directory(&dir)?;
    let path = dir.join("SwarmActions.exe");
    let expected =
        option_env!("SWARM_HOST_SHA256").ok_or("This build has no Windows companion.")?;
    // Hold the exact checked file, denying writes and deletion until exit.
    // Open reparse points themselves and reject offline or recalled data.
    let mut pin = fs::OpenOptions::new()
        .read(true)
        .share_mode(FILE_SHARE_READ)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL)
        .open(&path)
        .map_err(|_| "Missing or busy Windows companion.")?;
    let meta = pin
        .metadata()
        .map_err(|_| "Cannot inspect the Windows companion.")?;
    let mut data = Vec::new();
    if !meta.is_file()
        || meta.file_attributes() & UNSAFE_ATTRIBUTES != 0
        || meta.len() > 16 * 1024 * 1024
        || pin.read_to_end(&mut data).is_err()
        || hash(data) != expected
    {
        return Err("Windows companion integrity check failed.".into());
    }
    Ok((path, pin))
}

fn project_files(rows: &[[String; 4]]) -> Result<(String, String, String)> {
    if rows.is_empty() || rows.len() > 12 {
        return Err("Select a reviewed CSV analysis.".into());
    }
    let mut data = vec![[
        "column".into(),
        "blank".into(),
        "numeric".into(),
        "sum".into(),
    ]];
    let mut checks = vec![];
    for (i, row) in rows.iter().enumerate() {
        if row[0] != (i + 1).to_string()
            || row[1].parse::<u32>().is_err()
            || row[2].parse::<u32>().is_err()
            || !row[3]
                .bytes()
                .all(|b| b.is_ascii_digit() || b".-".contains(&b))
        {
            return Err("Invalid table fields".into());
        }
        let status = if row[1] == "0" {
            "complete".to_string()
        } else {
            format!("{} blank", row[1])
        };
        checks.push(format!("Column {}: {status}", row[0]));
        data.push(row.clone())
    }
    let encoded = STANDARD.encode(bytes(&data)?);
    data[1..].reverse();
    Ok((
        encoded,
        data.iter()
            .map(|r| r.join("\t"))
            .collect::<Vec<_>>()
            .join("\n"),
        checks.join("\n"),
    ))
}
#[test]
fn mixed_project_outputs() {
    let rows = [
        ["1", "0", "2", "0.30"].map(String::from),
        ["2", "1", "0", ""].map(String::from),
    ];
    let (_, tsv, checks) = project_files(&rows).unwrap();
    assert_eq!(tsv, "column\tblank\tnumeric\tsum\n2\t1\t0\t\n1\t0\t2\t0.30");
    assert_eq!(checks, "Column 1: complete\nColumn 2: 1 blank");
    assert!(project_files(&[]).is_err())
}
/// Validate every observed note against a strictly longer UTF-8 prefix.
/// The UI groups writes on word boundaries; requests never supply the digests.
#[derive(Default)]
struct NoteProgress {
    bytes: usize,
    prefix: Sha256,
}
impl NoteProgress {
    fn advance(&mut self, text: &str, digest: &str) -> Result<()> {
        let mut encoded = [0u8; 4];
        for ch in text[self.bytes..].chars() {
            self.prefix.update(ch.encode_utf8(&mut encoded).as_bytes());
            self.bytes += ch.len_utf8();
            if hex::encode(self.prefix.clone().finalize()) == digest {
                return Ok(());
            }
        }
        Err("Unexpected text in the Windows editor.".into())
    }
}

fn project_steps(tsv: &str, review: &str) -> [Vec<String>; 2] {
    let mut lines = tsv.split('\n');
    let mut current = lines.next().unwrap_or_default().to_owned();
    let mut grid = Vec::new();
    for line in lines.rev() {
        current.push('\n');
        current.push_str(line);
        grid.push(hash(&current));
    }
    let mut checks = Vec::new();
    current.clear();
    for line in review.split('\n') {
        if !current.is_empty() {
            current.push('\n');
        }
        current.push_str(line);
        checks.push(hash(&current));
    }
    [grid, checks]
}
#[test]
fn verified_transitions_require_real_progress() {
    let mut progress = NoteProgress::default();
    let note = "A🐝\nDone";
    progress.advance(note, &hash("A🐝")).unwrap();
    progress.advance(note, &hash(note)).unwrap();
    assert_eq!(progress.bytes, note.len());
    assert!(progress.advance(note, &hash(note)).is_err());
    assert!(NoteProgress::default()
        .advance(note, &hash("wrong"))
        .is_err());
    let [rows, checks] = project_steps("header\n2\tB\n1\tA", "A\nB");
    assert_eq!(rows, [hash("header\n1\tA"), hash("header\n1\tA\n2\tB")]);
    assert_eq!(checks, [hash("A"), hash("A\nB")]);
}
pub enum Input<'a> {
    Chat(&'a Turn, bool),
    Calculator(&'a str),
    Outputs(&'a [crate::dispatch::Product], &'a Anchor),
}
pub fn run(
    base: &Path,
    input_source: Input<'_>,
    approved: &[Display],
    requested: Option<&Display>,
    stop: &AtomicBool,
    emit: impl Fn(&replay::Sample),
) -> Result<(Completed, PathBuf)> {
    let _focus = focus::acquire(stop)?;
    let exe = executable()?;
    let current = displays()?;
    if approved != current {
        return Err("Display configuration changed. Refresh and approve again.".into());
    }
    let target = display::select(&current, requested)?;
    if stop.load(Ordering::SeqCst) {
        return Err("Windows action cancelled before launch.".into());
    }
    let mut targets = vec![];
    let mut steps: [Vec<String>; 2] = Default::default();
    let mut checks = vec![];
    let mut project = false;
    let mut analysis = None;
    let mut bound = None;
    let mut products = None;
    match input_source {
        Input::Chat(t, table) => {
            project = table;
            analysis = t.analysis.as_ref();
            bound = Some(&t.anchor.final_hash);
            for a in &t.agents {
                targets.push((
                    a.role.as_str(),
                    a.output.replace("\r\n", "\n").replace('\r', "\n"),
                ))
            }
            if targets.is_empty() {
                targets.push((
                    "Assistant",
                    t.answer.replace("\r\n", "\n").replace('\r', "\n"),
                ))
            }
        }
        Input::Outputs(outputs, anchor) => {
            bound = Some(&anchor.final_hash);
            products = Some(outputs);
            for (slot, product) in outputs.iter().enumerate() {
                if product.slot != slot
                    || !matches!(
                        product.tool.as_str(),
                        "report"
                            | "mail"
                            | "edit"
                            | "page"
                            | "inspect"
                            | "checklist"
                            | "table"
                            | "mcp"
                    )
                {
                    return Err("Unapproved work panel.".into());
                }
                let body = product.text.replace("\r\n", "\n").replace('\r', "\n");
                if !revisions::plain(&body) {
                    return Err("Invalid preview text.".into());
                }
                targets.push((product.role.as_str(), body));
            }
        }
        Input::Calculator(_) => {}
    }
    let (mode, mut input, mut message) = if !targets.is_empty() {
        if targets.len() > 4
            || targets.iter().any(|(role, text)| {
                role.len() > 24
                    || role.is_empty()
                    || !role.bytes().all(|b| b.is_ascii_alphabetic())
                    || text.is_empty()
                    || text.contains('\0')
                    || text.encode_utf16().count() > 16000
            })
        {
            return Err("Use one to four text outputs of up to 16,000 characters each.".into());
        }
        let mut payload = format!("{}\n", targets.len());
        for (i, (name, body)) in targets.iter().enumerate() {
            payload.push_str(&format!("{name}\n"));
            if let Some(items) = products {
                payload.push_str(&format!("{}\n", items[i].tool))
            }
            payload.push_str(&format!("{}\n", STANDARD.encode(body)))
        }
        if products.is_some() {
            (
                "work",
                payload,
                format!("{} SwarmOS panel copies saved and verified.", targets.len()),
            )
        } else if project {
            if targets.len() < 2 {
                return Err("Use at least two specialists.".into());
            }
            let a = analysis.ok_or("Only a reviewed WSL analysis can be used.")?;
            let (data, tsv, review) = project_files(&a.columns)?;
            steps = project_steps(&tsv, &review);
            payload.push_str(&data);
            payload.push('\n');
            targets[0].1 = tsv;
            targets[1].1 = review;
            (
                "project",
                payload,
                format!(
                    "Table.tsv and Checks.txt verified · {} additional notes",
                    targets.len() - 2
                ),
            )
        } else {
            (
                "notes",
                payload,
                format!("{} Windows notes saved and verified.", targets.len()),
            )
        }
    } else {
        let Input::Calculator(expr) = input_source else {
            return Err("Select one or more completed outputs.".into());
        };
        let (result, steps) = calculation(expr)?;
        checks = steps;
        (
            "calculator",
            format!("{}\n", expr.trim()),
            format!("{expr} = {result} · Calculator display verified"),
        )
    };
    if requested.is_some() {
        input.push_str(&target.id);
        input.push('\n');
    }
    let geometry =
        serde_json::to_string(&target).map_err(|_| "Could not bind monitor selection.")?;
    let id = token();
    let path = base.join(format!("windows-{id}"));
    fs::create_dir(&path).map_err(|e| e.to_string())?;
    directory(&path)?;
    let mut chain = Chain::new(
        &path.join("receipts.jsonl"),
        &id,
        &hash(rand::random::<[u8; 32]>()),
        identity(base)?,
    )?;
    let policy = hash(bytes(&(
        mode,
        option_env!("SWARM_HOST_SHA256"),
        "approved-once",
        &target,
    ))?);
    let plan = hash(bytes(&(&policy, hash(&input), bound))?);
    let mut last = plan.clone();
    chain.record(
        &plan,
        &policy,
        &last,
        &last,
        "host.start",
        "prepared",
        "none",
    )?;
    let mut cmd = Command::new(exe);
    cmd.arg(mode).env("SWARM_APPROVED_DISPLAY", geometry);
    if requested.is_some() {
        cmd.arg("--display");
    }
    if stop.load(Ordering::SeqCst) {
        return Err("Windows action cancelled before launch.".into());
    }
    let mut history = replay::Replay {
        version: 1,
        mode: mode.to_owned(),
        display: target.clone(),
        events: Vec::new(),
    };
    let (mut child, writer, output) = worker::Worker::spawn(cmd.current_dir(&path), 1)?;
    let mut changes: Vec<(usize, String)> = Vec::new();
    let result = (|| -> Result<()> {
        let transfer = worker::Transfer::begin(writer, input)?;
        let (tx, rx) = mpsc::sync_channel(8);
        thread::spawn(move || {
            for line in BufReader::new(output.take(409601)).lines() {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        child.resume(stop)?;
        let mut index = 0;
        let mut states = [0; 4];
        let mut counts = [0usize; 2];
        let mut progress: [NoteProgress; 4] = Default::default();
        let timer = Instant::now();
        let mut exited = None;
        let mut received = 0;
        loop {
            let reviewing = products.is_some() && states[..targets.len()].iter().all(|s| *s == 3);
            if stop.load(Ordering::SeqCst)
                || (!reviewing && timer.elapsed() > Duration::from_secs(45))
            {
                return Err("Windows action stopped. Inspect any work already completed.".into());
            }
            let event = match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(v) => v.map_err(|_| "Could not read Windows event")?,
                Err(mpsc::RecvTimeoutError::Timeout) => {
                    if child
                        .try_wait()
                        .map_err(|_| "Lost Windows worker.")?
                        .is_some()
                    {
                        // A retained descendant could still hold the pipe open.
                        // Closing the job bounds the wait without killing the target app.
                        if exited.get_or_insert_with(Instant::now).elapsed()
                            > Duration::from_millis(500)
                        {
                            return Err("Windows review output was interrupted.".into());
                        }
                    }
                    continue;
                }
                Err(_) => {
                    if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
                        if status.success() {
                            break;
                        }
                        return Err(match status.code(){
 Some(11)=>"Display unavailable or changed. Check the display and the position of your target window.",
 Some(10)=>"Target covered. Uncover the app and review saved files before retrying.",
 Some(5)=>"Stopped by Escape. Check any changes already applied.",
 Some(8)|Some(9)=>"Use a blank Standard Calculator window at zero. Clear it yourself before continuing.",
 Some(2)=>"Run the app without administrator privileges.",
 _=>"Windows control changed or was unavailable. Check the open windows before trying again."
 }.into());
                    }
                    thread::sleep(Duration::from_millis(12));
                    continue;
                }
            };
            received += event.len() + 1;
            if received > 409600 {
                return Err("Excessive Windows output.".into());
            }
            let fields: Vec<_> = event.split('|').collect();
            if fields.first() == Some(&"review64") {
                if !reviewing || fields.len() != 3 {
                    return Err("Unexpected review event.".into());
                }
                let slot = fields[1].parse::<usize>().map_err(|_| "Bad review slot.")?;
                if slot.to_string() != fields[1]
                    || slot >= targets.len()
                    || changes.last().is_some_and(|(last, _)| *last >= slot)
                {
                    return Err("Out-of-order review event.".into());
                }
                let text = revisions::parse(
                    fields[2],
                    &targets[slot].1,
                    &products.ok_or("No work review.")?[slot].tool,
                )?;
                changes.push((slot, text));
                continue;
            }
            if fields.len() != 5 {
                return Err("Invalid host event".into());
            }
            let x = fields[2]
                .parse::<i32>()
                .map_err(|_| "Invalid screen coordinate")?;
            let y = fields[3]
                .parse::<i32>()
                .map_err(|_| "Invalid screen coordinate")?;
            if !target.contains(x, y) {
                return Err("Action outside the approved display.".into());
            }
            let n = fields[0].parse::<usize>().map_err(|_| "Bad agent")?;
            let op = fields[1];
            let digest = fields[4];
            let label = if mode == "calculator" {
                let (expected, display) =
                    checks.get(index).ok_or("Unexpected Calculator action")?;
                if n != 0 || op != expected || digest != display {
                    return Err("Calculator readback mismatch".into());
                }
                index += 1;
                "Calculator"
            } else {
                let (role, text) = targets.get(n).ok_or("Window mismatch")?;
                match (states[n], op) {
                    (0, "open") if digest == hash("") => states[n] = 1,
                    (1, "row")
                        if project
                            && n == 0
                            && steps[0].get(counts[0]).map(String::as_str) == Some(digest) =>
                    {
                        counts[0] += 1
                    }
                    (1, "sort")
                        if project
                            && n == 0
                            && counts[0] == steps[0].len()
                            && digest == hash(text) =>
                    {
                        states[n] = 2
                    }
                    (1, "check")
                        if project
                            && n == 1
                            && steps[1].get(counts[1]).map(String::as_str) == Some(digest) =>
                    {
                        counts[1] += 1;
                        if counts[1] == steps[1].len() {
                            states[n] = 2
                        }
                    }
                    (1, "insert") if !project || n >= 2 => {
                        progress[n].advance(text, digest)?;
                        if progress[n].bytes == text.len() {
                            states[n] = 2;
                        }
                    }
                    (2, "save") if digest == hash(text) => {
                        let p = match (project, n) {
                            (true, 0) => path.join("Table.tsv"),
                            (true, 1) => path.join("Checks.txt"),
                            _ => path.join(format!("Agent-{}.txt", n + 1)),
                        };
                        if hash(crate::dispatch::read_output(&p, 256 * 1024)?) != digest {
                            return Err("Note readback mismatch".into());
                        }
                        states[n] = 3
                    }
                    _ => return Err("Unexpected editor action".into()),
                }
                *role
            };
            let sample = replay::Sample {
                slot: n,
                role: label.to_owned(),
                action: op.to_owned(),
                x,
                y,
                elapsed_ms: timer.elapsed().as_millis() as u64,
                readback_hash: digest.to_owned(),
            };
            let next = sample.commitment(mode, &target)?;
            let tool = format!("windows.{n}.{label}.{op}");
            chain.record(
                &plan,
                &policy,
                &last,
                &next,
                &tool,
                if op == "save" || op == "equalButton" {
                    "verified"
                } else {
                    "observed"
                },
                "none",
            )?;
            last = next;
            emit(&sample);
            history.events.push(sample);
        }
        transfer.verify()?;
        if index != checks.len() || states[..targets.len()].iter().any(|v| *v != 3) {
            return Err("Incomplete Windows action".into());
        }
        if products.is_some() {
            for (i, (_, text)) in targets.iter().enumerate() {
                if crate::dispatch::read_output(&path.join(format!("Agent-{}.txt", i + 1)), 48000)?
                    != text.as_bytes()
                {
                    return Err("A panel output changed during review.".into());
                }
            }
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = chain.record(&plan, &policy, &last, &last, "host.stop", "failed", "none");
    }
    drop(child);
    verify(
        &fs::read(path.join("receipts.jsonl")).map_err(|e| e.to_string())?,
        &chain.anchor,
    )?;
    create(&path.join("anchor.json"), &bytes(&chain.anchor)?)?;
    result?;
    create(&path.join("desktop.json"), &bytes(&history)?)?;
    replay::load(&path, &chain.anchor)?;
    let review_anchor = if !changes.is_empty() {
        let edits = revisions::preserve(
            base,
            &path,
            &chain.anchor,
            products.ok_or("No work review.")?,
            &changes,
        )?;
        message.push_str(&format!(
            " Kept {} edited copies separately.",
            changes.len()
        ));
        Some(edits)
    } else {
        None
    };
    Ok((
        Completed {
            review_anchor,
            anchor: chain.anchor,
            message,
            folder: format!("windows-{id}"),
        },
        path,
    ))
}
#[test]
fn bounded_calculator() {
    assert_eq!(calculation("14+27").unwrap().0, "41");
    assert_eq!(calculation("7-12").unwrap().0, "-5");
    assert_eq!(calculation("999999*999999").unwrap().0, "999998000001");
    for s in [
        "14",
        "1+2+3",
        "1;dir",
        "1*4\n23",
        "2/0",
        "01+4",
        "1000000+1",
        "0*1.exe",
    ] {
        assert!(calculation(s).is_err())
    }
}
