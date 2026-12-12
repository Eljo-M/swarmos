// SPDX-License-Identifier: MIT
//! One operator-selected Windows operation. No shell, synthetic keys or global mouse injection.
mod display;
pub mod replay;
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
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};

#[derive(Serialize)]
pub struct Completed {
    pub anchor: Anchor,
    pub message: String,
    pub folder: String,
}
fn calculation(input: &str) -> Result<(String, Vec<(String, String)>)> {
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
fn executable() -> Result<PathBuf> {
    let exe = std::env::current_exe().map_err(|e| e.to_string())?;
    let dir = exe.parent().ok_or("No runtime folder")?.join("runtime");
    directory(&dir)?;
    let path = dir.join("SwarmActions.exe");
    let expected =
        option_env!("SWARM_HOST_SHA256").ok_or("This build has no Windows companion.")?;
    if path.is_symlink()
        || hash(fs::read(&path).map_err(|_| "Missing Windows companion")?) != expected
    {
        return Err("Windows companion integrity check failed.".into());
    }
    Ok(path)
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
pub fn run(
    base: &Path,
    turn: Option<&Turn>,
    expr: &str,
    project: bool,
    approved: &[Display],
    requested: Option<&Display>,
    stop: &AtomicBool,
    emit: impl Fn(&replay::Sample),
) -> Result<(Completed, PathBuf)> {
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
    if project && turn.is_none() {
        return Err("Choose a completed CSV turn.".into());
    }
    let mut checks = vec![];
    let (mode, mut input, message) = if let Some(t) = turn {
        if !expr.is_empty() {
            return Err("Choose one workflow.".into());
        }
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
        if targets.len() > 4 {
            return Err("Too many windows".into());
        }
        let mut payload = format!("{}\n", targets.len());
        for (name, body) in &targets {
            payload.push_str(&format!("{name}\n{}\n", STANDARD.encode(body)))
        }
        if project {
            if targets.len() < 2 {
                return Err("Use at least two specialists.".into());
            }
            let a = t
                .analysis
                .as_ref()
                .ok_or("Only a reviewed WSL analysis can be used.")?;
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
    let plan = hash(bytes(&(
        &policy,
        hash(&input),
        turn.map(|v| &v.anchor.final_hash),
    ))?);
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
    let mut child = cmd
        .current_dir(&path)
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .map_err(|e| e.to_string())?;
    let result = (|| -> Result<()> {
        child
            .stdin
            .take()
            .unwrap()
            .write_all(input.as_bytes())
            .map_err(|_| "Input refused")?;
        let output = child.stdout.take().unwrap();
        let (tx, rx) = mpsc::sync_channel(8);
        thread::spawn(move || {
            for line in BufReader::new(output.take(32768)).lines() {
                if tx.send(line).is_err() {
                    break;
                }
            }
        });
        let mut index = 0;
        let mut states = [0; 4];
        let mut counts = [0usize; 2];
        let mut progress: [NoteProgress; 4] = Default::default();
        let timer = Instant::now();
        loop {
            if stop.load(Ordering::SeqCst) || timer.elapsed() > Duration::from_secs(45) {
                return Err("Windows action stopped. Inspect any work already completed.".into());
            }
            let event = match rx.recv_timeout(Duration::from_millis(50)) {
                Ok(v) => v.map_err(|_| "Could not read Windows event")?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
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
            let fields: Vec<_> = event.split('|').collect();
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
                        if hash(fs::read(p).map_err(|_| "File unavailable")?) != digest {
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
        if index != checks.len() || states[..targets.len()].iter().any(|v| *v != 3) {
            return Err("Incomplete Windows action".into());
        }
        Ok(())
    })();
    if result.is_err() {
        let _ = child.kill();
        let _ = chain.record(&plan, &policy, &last, &last, "host.stop", "failed", "none");
    }
    let _ = child.wait();
    verify(
        &fs::read(path.join("receipts.jsonl")).map_err(|e| e.to_string())?,
        &chain.anchor,
    )?;
    create(&path.join("anchor.json"), &bytes(&chain.anchor)?)?;
    result?;
    create(&path.join("desktop.json"), &bytes(&history)?)?;
    replay::load(&path, &chain.anchor)?;
    Ok((
        Completed {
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
