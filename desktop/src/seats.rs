// SPDX-License-Identifier: MIT
use crate::{
    audit::{directory, token, Preview},
    proof::*,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::Path,
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Frame {
    op: String,
    keys: String,
    us: u64,
    x: u32,
    y: u32,
    surface: u64,
    digest: String,
    png: String,
    result: Option<String>,
}
#[derive(Clone, Serialize)]
pub struct Event {
    role: String,
    seq: usize,
    frame: Frame,
}
#[derive(Serialize)]
pub struct Report {
    pub role: String,
    pub count: usize,
    pub text: String,
    pub anchor: Anchor,
    pub file: String,
}
const GUEST: &str = include_str!("../guest/seat.py");
const BUBBLE: &str = include_str!("../guest/boundary.txt");
#[derive(Serialize, Deserialize)]
pub struct Guest {
    pub distro: String,
    pub user: String,
}
impl Guest {
    fn validate(&self) -> Result<()> {
        for name in [&self.distro, &self.user] {
            if name.is_empty()
                || name.len() > 64
                || name.starts_with(['-', '.'])
                || !name
                    .bytes()
                    .all(|c| c.is_ascii_alphanumeric() || b"_.-".contains(&c))
            {
                return Err("Use a trusted named WSL distribution and non-root user.".into());
            }
        }
        if self.user == "root" || self.user.bytes().all(|b| b.is_ascii_digit()) {
            return Err("A non-root WSL user is required.".into());
        }
        Ok(())
    }
}
const COLUMNS: &str = include_str!("../guest/columns.py");
const WRITER: &str = include_str!("../guest/writer.py");
fn editor(role: &str) -> bool {
    matches!(
        role,
        "writer" | "reviewer" | "agent1" | "agent2" | "agent3" | "agent4"
    )
}
fn boundary(role: &str) -> String {
    if editor(role) {
        BUBBLE.replace(
            "--remount-ro /",
            "--ro-bind /usr/lib/libBLT.2.5.so.8.6 /usr/lib/libBLT.2.5.so.8.6 --ro-bind /usr/share/tcltk /usr/share/tcltk --remount-ro /",
        )
    } else {
        BUBBLE.to_string()
    }
}
fn spawn(guest: &Guest, role: &str, rows: &str) -> Result<std::process::Child> {
    let wsl = std::path::PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows required")?)
        .join("System32/wsl.exe");
    let mut cmd = Command::new(wsl);
    cmd.args([
        "-d",
        &guest.distro,
        "-u",
        &guest.user,
        "--cd",
        "/tmp",
        "--exec",
    ])
    .args(boundary(role).split_ascii_whitespace())
    .args(["/usr/bin/python3", "-I", "-B"]);
    let input = if role == "columns" {
        cmd.args(["-c", COLUMNS]);
        rows
    } else if editor(role) {
        cmd.args(["-c", WRITER, role]);
        rows
    } else {
        cmd.args(["-", role, rows]);
        GUEST
    };
    let mut proc = cmd
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(0x08000000)
        .spawn()
        .map_err(|e| e.to_string())?;
    if proc
        .stdin
        .take()
        .unwrap()
        .write_all(input.as_bytes())
        .is_err()
    {
        let _ = proc.kill();
        let _ = proc.wait();
        return Err("Guest input unavailable".into());
    }
    Ok(proc)
}
fn run(
    guest: &Guest,
    role: &str,
    rows: &str,
    root: &Path,
    plan: &str,
    key: ed25519_dalek::SigningKey,
    stop: &AtomicBool,
    emit: &impl Fn(Event),
) -> Result<Report> {
    let path = root.join(role);
    fs::create_dir(&path).map_err(|e| e.to_string())?;
    let mut chain = Chain::new(
        &path.join("receipts.jsonl"),
        &token(),
        &hash(rand::random::<[u8; 32]>()),
        key,
    )?;
    let policy = hash(bytes(&(
        role,
        hash(if editor(role) { WRITER } else { GUEST }),
        hash(rows),
        hash(boundary(role)),
        "no-network",
    ))?);
    let mut child = spawn(guest, role, rows)?;
    let input = child.stdout.take().unwrap();
    let (tx, rx) = mpsc::sync_channel(2);
    thread::spawn(move || {
        for line in BufReader::new(input.take(8 * 1024 * 1024)).lines() {
            if tx.send(line).is_err() {
                break;
            }
        }
    });
    let start = Instant::now();
    let mut prev = hash(rows);
    let mut n = 0;
    let result = (|| -> Result<Report> {
        let mut typed = String::new();
        let mut last = 0;
        let mut surface = 0;
        let mut wrote = false;
        loop {
            if stop.load(Ordering::SeqCst) || start.elapsed() > Duration::from_secs(35) {
                return Err("Seat stopped.".into());
            }
            let line = match rx.recv_timeout(Duration::from_millis(80)) {
                Ok(v) => v.map_err(|e| e.to_string())?,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                Err(_) => return Err(
                    "Seat unavailable. Check the trusted Ubuntu 24.04 distribution, Linux user, Xvfb, Bubblewrap, Xlib, Tk, xterm and nano."
                        .into(),
                ),
            };
            let frame: Frame = serde_json::from_str(&line).map_err(|_| "Invalid seat response")?;
            if n == 0 {
                surface = frame.surface
            }
            let frame_bytes = STANDARD.decode(&frame.png).map_err(|_| "Invalid frame")?;
            if frame.us <= last
                || frame.x >= 648
                || frame.y >= 360
                || frame.digest != hash(frame_bytes)
                || surface == 0
                || frame.surface != surface
                || n > 48
            {
                return Err("Frame rejected".into());
            }
            last = frame.us;
            match (n, frame.op.as_str()) {
                (0, "focus") | (1, "click") => {}
                (2.., "type") if !wrote => typed.push_str(&frame.keys),
                (3.., "write") if !wrote => wrote = true,
                (4.., "verified")
                    if wrote
                        && (!editor(role) || typed == rows)
                        && frame.result.as_deref() == Some(&(typed.clone() + "\n")) => {}
                _ => return Err("Seat sequence rejected.".into()),
            }
            let next = hash(bytes(&frame)?);
            chain.record(
                plan,
                &policy,
                &prev,
                &next,
                &format!("x11.{}.{}", role, frame.op),
                "observed",
                "none",
            )?;
            prev = next;
            emit(Event {
                role: role.into(),
                seq: n,
                frame: frame.clone(),
            });
            n += 1;
            if frame.op == "verified" {
                let text = frame.result.unwrap();
                let file = path.join("report.txt");
                let digest = hash(text.as_bytes());
                chain.record(
                    plan,
                    &policy,
                    &prev,
                    &prev,
                    "report.copy",
                    "prepared",
                    "none",
                )?;
                create(&file, text.as_bytes())?;
                if hash(fs::read(&file).map_err(|e| e.to_string())?) != digest {
                    return Err("Report mismatch".into());
                }
                chain.record(
                    plan,
                    &policy,
                    &prev,
                    &digest,
                    "report.readback",
                    "verified",
                    "none",
                )?;
                verify(
                    &fs::read(path.join("receipts.jsonl")).map_err(|e| e.to_string())?,
                    &chain.anchor,
                )?;
                create(&path.join("anchor.json"), &bytes(&chain.anchor)?)?;
                return Ok(Report {
                    role: role.into(),
                    count: n,
                    text,
                    anchor: chain.anchor,
                    file: file.display().to_string(),
                });
            }
        }
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}
pub fn drafts(
    guest: &Guest,
    turn: &crate::chat::Turn,
    base: &Path,
    stop: &AtomicBool,
    emit: impl Fn(Event) + Sync,
) -> Result<Vec<Report>> {
    guest.validate()?;
    if turn.agents.is_empty() {
        return Err("Select a completed swarm response.".into());
    }
    directory(base)?;
    let key = identity(base)?;
    let root = base.join(format!("desks-{}", token()));
    fs::create_dir(&root).map_err(|e| e.to_string())?;
    let plan = bytes(&(
        "edit-drafts",
        guest,
        &turn.anchor.final_hash,
        hash(bytes(&turn.agents)?),
        hash(WRITER),
    ))?;
    create(&root.join("request.json"), &plan)?;
    let digest = hash(plan);
    let mut results = vec![];
    for (batch, chunk) in turn.agents.chunks(2).enumerate() {
        thread::scope(|s| -> Result<()> {
            let mut handles = vec![];
            for (i, a) in chunk.iter().enumerate() {
                let role = format!("agent{}", 1 + i + batch * 2);
                let (root, digest, key, emit) = (&root, &digest, key.clone(), &emit);
                handles.push(
                    s.spawn(move || run(guest, &role, &a.output, root, digest, key, stop, emit)),
                );
            }
            for h in handles {
                results.push(h.join().map_err(|_| "Editor stopped")??);
            }
            Ok(())
        })?
    }
    Ok(results)
}
pub fn pair(
    guest: &Guest,
    preview: &Preview,
    base: &Path,
    stop: &AtomicBool,
    emit: impl Fn(Event) + Sync,
) -> Result<Vec<Report>> {
    guest.validate()?;
    directory(base)?;
    let key = identity(base)?;
    let root = base.join(format!("reports-{}", token()));
    fs::create_dir(&root).map_err(|e| e.to_string())?;
    let mut digests = vec![];
    let rows: Vec<_> = preview
        .items
        .iter()
        .filter(|f| f.included)
        .map(|f| {
            let id = digests
                .iter()
                .position(|d| *d == &f.digest)
                .unwrap_or_else(|| {
                    digests.push(&f.digest);
                    digests.len() - 1
                });
            (&f.category, f.size, id)
        })
        .collect();
    let payload = serde_json::to_string(&rows).map_err(|e| e.to_string())?;
    let plan = bytes(&(
        "two-seat-reports",
        guest,
        &preview.plan_hash,
        hash(&payload),
        ["inventory", "duplicates"],
        hash(GUEST),
    ))?;
    create(&root.join("request.json"), &plan)?;
    let digest = hash(plan);
    thread::scope(|s| {
        let a = s.spawn(|| {
            run(
                guest,
                "inventory",
                &payload,
                &root,
                &digest,
                key.clone(),
                stop,
                &emit,
            )
        });
        let b = s.spawn(|| {
            run(
                guest,
                "duplicates",
                &payload,
                &root,
                &digest,
                key.clone(),
                stop,
                &emit,
            )
        });
        let first = a.join().map_err(|_| "Inventory seat ended early")?;
        let second = b.join().map_err(|_| "Duplicate seat ended early")?;
        Ok(vec![first?, second?])
    })
}
#[test]
fn invalid_guest_selection() {
    for (distro, user) in [
        ("", "someone"),
        ("--help", "safe"),
        ("distro", "root"),
        ("distro", "000"),
        ("distro", "user;id"),
    ] {
        assert!(Guest {
            distro: distro.into(),
            user: user.into()
        }
        .validate()
        .is_err())
    }
}
#[test]
#[ignore = "requires the dedicated WSL2 distribution"]
fn real_seats() {
    let dir = std::env::temp_dir().join(token());
    fs::create_dir(&dir).unwrap();
    let stop = AtomicBool::new(false);
    let files = ["note.txt", "copy.md", "table.csv"]
        .iter()
        .map(|name| {
            let p = dir.join(name);
            create(
                &p,
                if name.ends_with(".csv") {
                    b"rows"
                } else {
                    b"same"
                },
            )
            .unwrap();
            p
        })
        .collect();
    let preview = crate::audit::inspect(files, &stop).unwrap().preview;
    let events = std::sync::Mutex::new(Vec::new());
    let result = pair(
        &Guest {
            distro: "SwarmOS-L2".into(),
            user: "swarm".into(),
        },
        &preview,
        &dir,
        &stop,
        |event| events.lock().unwrap().push(event),
    )
    .unwrap();
    assert_eq!(result.len(), 2);
    let events = events.into_inner().unwrap();
    let span = |role: &str| {
        let times: Vec<_> = events
            .iter()
            .filter(|e| e.role == role)
            .map(|e| e.frame.us)
            .collect();
        (*times.first().unwrap(), *times.last().unwrap())
    };
    let (a, b) = span("inventory");
    let (c, d) = span("duplicates");
    println!(
        "seat overlap {} us, frames {}, output {}",
        b.min(d) as i64 - a.max(c) as i64,
        events.len(),
        dir.display()
    );
    assert!(a.max(c) < b.min(d));
    assert!(result[0].text.contains("files  3") && result[1].text.contains("repeat copies  1"));
}
#[test]
#[ignore = "requires the dedicated WSL2 distribution and python3-tk"]
fn editor_text_is_data() {
    let base = std::env::temp_dir().join(token());
    fs::create_dir(&base).unwrap();
    let input = "Local note — café\n$HOME [exit] {abc} $(date)\nhello 世界";
    let res = run(
        &Guest {
            distro: "SwarmOS-L2".into(),
            user: "swarm".into(),
        },
        "writer",
        input,
        &base,
        &hash(input),
        identity(&base).unwrap(),
        &AtomicBool::new(false),
        &|_| {},
    )
    .unwrap();
    assert_eq!(res.text, format!("{input}\n"));
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Column {
    blank: u32,
    numeric: u32,
    total: Option<String>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Table {
    rows: u32,
    columns: Vec<Column>,
}
#[derive(Serialize, Clone)]
pub struct Analysis {
    #[serde(skip)]
    pub columns: Vec<[String; 4]>,
    pub summary: String,
    pub anchor: Anchor,
}
fn describe(table: Table) -> Result<String> {
    let n = table.rows;
    if !(1..=10000).contains(&n) || !(1..=12).contains(&table.columns.len()) {
        return Err("Invalid CSV dimensions".into());
    }
    let mut text = format!("CSV with header · {n} data rows\n");
    for (i, col) in table.columns.into_iter().enumerate() {
        if col.numeric > n || col.blank > n - col.numeric {
            return Err("Invalid counts".into());
        }
        let total = match col.total {
            Some(v)
                if col.numeric > 0
                    && col.numeric + col.blank == n
                    && v.len() <= 28
                    && v.bytes().all(|c| c.is_ascii_digit() || b"-.".contains(&c))
                    && v.parse::<f64>().is_ok() =>
            {
                format!(", sum {v}")
            }
            None if col.numeric == 0 || col.numeric + col.blank < n => String::new(),
            _ => return Err("Invalid total".into()),
        };
        text.push_str(&format!(
            "Column {} · {} blank, {} numeric{total}\n",
            i + 1,
            col.blank,
            col.numeric
        ))
    }
    Ok(text)
}
pub fn analyze(guest: &Guest, base: &Path, data: &str, stop: &AtomicBool) -> Result<Analysis> {
    guest.validate()?;
    if data.is_empty() || data.len() > 262144 || data.contains('\0') {
        return Err("Choose a UTF-8 CSV up to 256 KiB.".into());
    }
    let id = token();
    let dir = base.join(format!("table-{id}"));
    fs::create_dir(&dir).map_err(|e| e.to_string())?;
    let mut chain = Chain::new(
        &dir.join("receipts.jsonl"),
        &id,
        &hash(rand::random::<[u8; 32]>()),
        identity(base)?,
    )?;
    let input = hash(data);
    let policy = hash(bytes(&(
        "aggregate-only",
        hash(COLUMNS),
        hash(BUBBLE),
        guest,
    ))?);
    let plan = hash(bytes(&(&input, &policy))?);
    chain.record(
        &plan,
        &policy,
        &input,
        &input,
        "csv.profile",
        "prepared",
        "none",
    )?;
    let mut child = spawn(guest, "columns", data)?;
    let start = Instant::now();
    let output = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut bytes = vec![];
        output.take(4097).read_to_end(&mut bytes).map(|_| bytes)
    });
    loop {
        if stop.load(Ordering::SeqCst) || start.elapsed() > Duration::from_secs(20) {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Reader stopped".into());
        }
        if let Some(status) = child.try_wait().map_err(|e| e.to_string())? {
            if !status.success() {
                return Err("Check WSL settings and CSV format. Use one header, 1–12 columns and 1–10,000 data rows.".into());
            }
            break;
        }
        thread::sleep(Duration::from_millis(25))
    }
    let raw = reader
        .join()
        .map_err(|_| "Reader failed")?
        .map_err(|e| e.to_string())?;
    let data: Table = serde_json::from_slice(&raw).map_err(|_| "Invalid table reply")?;
    let columns = data
        .columns
        .iter()
        .enumerate()
        .map(|(i, col)| {
            [
                (i + 1).to_string(),
                col.blank.to_string(),
                col.numeric.to_string(),
                col.total.clone().unwrap_or_default(),
            ]
        })
        .collect();
    let summary = describe(data)?;
    let digest = hash(&summary);
    chain.record(
        &plan,
        &policy,
        &input,
        &digest,
        "csv.aggregate",
        "observed",
        "none",
    )?;
    verify(
        &fs::read(dir.join("receipts.jsonl")).map_err(|e| e.to_string())?,
        &chain.anchor,
    )?;
    create(&dir.join("anchor.json"), &bytes(&chain.anchor)?)?;
    Ok(Analysis {
        columns,
        summary,
        anchor: chain.anchor,
    })
}
#[test]
#[ignore = "requires the dedicated WSL2 distribution"]
fn isolated_table() {
    let root = std::env::temp_dir().join(token());
    fs::create_dir(&root).unwrap();
    let read = |csv: &str| {
        analyze(
            &Guest {
                distro: "SwarmOS-L2".into(),
                user: "swarm".into(),
            },
            &root,
            csv,
            &AtomicBool::new(false),
        )
    };
    let r = read("name,amount\n\"private,a\",0.10\n=IGNORE(),0.20\nhidden,").unwrap();
    assert!(r.summary.contains("1 blank, 2 numeric, sum 0.30"));
    assert!(
        !r.summary.contains("private")
            && !r.summary.contains("IGNORE")
            && !r.summary.contains("amount")
    );
    assert!(read("a,b\n1").is_err());
    assert!(read("amount\n12\n-0.70\nbad")
        .unwrap()
        .summary
        .find("sum")
        .is_none());
}
