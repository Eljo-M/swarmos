// SPDX-License-Identifier: MIT
//! One operator-selected Windows operation. No shell, synthetic keys or global mouse injection.
use crate::{
    audit::{directory, token},
    chat::Turn,
    proof::*,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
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
pub fn run(
    base: &Path,
    turn: Option<&Turn>,
    expr: &str,
    stop: &AtomicBool,
    emit: impl Fn(&str),
) -> Result<(Completed, PathBuf)> {
    let exe = executable()?;
    let mut targets = vec![];
    let mut checks = vec![];
    let (mode, input, message) = if let Some(t) = turn {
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
        (
            "notes",
            payload,
            format!("{} Windows notes saved and verified.", targets.len()),
        )
    } else {
        let (result, steps) = calculation(expr)?;
        checks = steps;
        (
            "calculator",
            format!("{}\n", expr.trim()),
            format!("{expr} = {result} · Calculator display verified"),
        )
    };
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
    let mut child = Command::new(exe)
        .arg(mode)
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
            if fields.len() != 5
                || fields[2].parse::<i32>().is_err()
                || fields[3].parse::<i32>().is_err()
            {
                return Err("Invalid host event".into());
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
                    (1 | 2, "insert") => states[n] = 2,
                    (2, "save") if digest == hash(text) => {
                        let p = path.join(format!("Agent-{}.txt", n + 1));
                        if hash(fs::read(p).map_err(|_| "File unavailable")?) != digest {
                            return Err("Note readback mismatch".into());
                        }
                        states[n] = 3
                    }
                    _ => return Err("Unexpected editor action".into()),
                }
                *role
            };
            let next = hash(&event);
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
            emit(&format!("{label} · {op}  ({}, {})", fields[2], fields[3]));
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
    Ok((
        Completed {
            anchor: chain.anchor,
            message,
            folder: format!("notes-{id}"),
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
