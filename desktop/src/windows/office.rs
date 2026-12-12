// SPDX-License-Identifier: MIT
//! Fixed, one-use COM operations. The browser selects existing signed sources
//! or supplies a plain brief. No executable, filename or formula comes from it.
use super::{display, displays, executable, revisions, worker::Worker, Completed, Display};
use crate::{
    audit::{directory, token},
    dispatch::read_output,
    proof::*,
    seats::Analysis,
    Task,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{BufRead, BufReader, Read, Write},
    path::{Path, PathBuf},
    process::{ChildStdin, Command},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};

const TTL: u64 = 300_000;
const APPS: [&str; 2] = ["Excel", "Word"];
const FILES: [&str; 2] = ["Table.xlsx", "Brief.docx"];
const HEADER: &str = "column\tblank\tnumeric\tsum";
const CHANGED: &str = "Office approval expired or the source changed. Preview again.";
const INVALID: &str = "Office did not return the approved sequence.";
const STOPPED: &str = "Office stopped. Check the workspace for any completed files.";
const TABLE: &str = "Choose a verified aggregate table with 1–12 columns and Excel-safe numbers.";
mod reconciled;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub excel: String,
    pub word: String,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub excel: bool,
    pub word: bool,
    pub live: bool,
    pub chat: Option<String>,
    pub run: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub reconcile: Option<String>,
    pub slot: Option<usize>,
    pub brief: String,
    pub display: Display,
}
pub struct Plan {
    pub preview: Preview,
    request: Request,
    id: String,
    inventory: Vec<Display>,
    manifest: Vec<u8>,
}
#[derive(Clone, Serialize)]
pub struct Preview {
    pub approval: String,
    pub folder: String,
    pub display: Display,
    pub live: bool,
    pub table: Option<String>,
    pub brief: Option<String>,
    pub files: Vec<String>,
    pub expires_utc_ms: u64,
}
#[derive(Clone, Serialize)]
pub struct Step {
    pub slot: usize,
    pub app: &'static str,
    pub stage: &'static str,
    pub elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub y: Option<i32>,
}

fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| CHANGED)?
        .as_millis()
        .try_into()
        .map_err(|_| CHANGED.into())
}
fn decimal(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    let unsigned = s.strip_prefix('-').unwrap_or(s);
    let (whole, frac) = match unsigned.split_once('.') {
        Some((a, b)) if (1..=6).contains(&b.len()) => (a, b),
        Some(_) => return false,
        None => (unsigned, ""),
    };
    s.len() <= 28
        && !whole.is_empty()
        && whole
            .bytes()
            .chain(frac.bytes())
            .all(|c| c.is_ascii_digit())
        && format!("{whole}{frac}")
            .trim_start_matches('0')
            .trim_end_matches('0')
            .len()
            <= 15
}
fn validate_table(text: &str) -> Result<()> {
    if text.len() > 2048 || !revisions::plain(text) {
        return Err(TABLE.into());
    }
    let mut lines = text.strip_suffix('\n').unwrap_or(text).split('\n');
    if lines.next() != Some(HEADER) {
        return Err(TABLE.into());
    }
    let count = |x: &str| -> Result<u32> {
        if x.is_empty() || x.len() > 5 || !x.bytes().all(|b| b.is_ascii_digit()) {
            return Err(TABLE.into());
        }
        let n = x.parse::<u32>().map_err(|_| TABLE)?;
        if n > 10000 || x != n.to_string() {
            return Err(TABLE.into());
        }
        Ok(n)
    };
    let mut n = 0;
    for line in lines {
        n += 1;
        let parts: Vec<_> = line.split('\t').collect();
        let [col, blank, numeric, sum] = parts.as_slice() else {
            return Err(TABLE.into());
        };
        if n > 12
            || *col != n.to_string()
            || count(blank)? + count(numeric)? > 10000
            || !decimal(sum)
            || (!sum.is_empty() && *numeric == "0")
        {
            return Err(TABLE.into());
        }
    }
    if n == 0 {
        return Err(TABLE.into());
    }
    Ok(())
}

fn signed_source(
    base: &Path,
    kind: &str,
    anchor: &Anchor,
    body: &str,
    tools: &[&str],
) -> Result<()> {
    if anchor.run.len() != 32 || !anchor.run.bytes().all(|c| c.is_ascii_hexdigit()) {
        return Err(CHANGED.into());
    }
    let path = base.join(format!("{kind}-{}", anchor.run));
    if read_output(&path.join("anchor.json"), 4096)? != bytes(anchor)? {
        return Err(CHANGED.into());
    }
    let chain = verify(
        &read_output(&path.join("receipts.jsonl"), 4 * 1024 * 1024)?,
        anchor,
    )?;
    if chain.last().is_some_and(|r| {
        r.post_state_hash == hash(body)
            && r.tool_invocations.len() == 1
            && tools.contains(&r.tool_invocations[0].as_str())
            && matches!(r.status.as_str(), "observed" | "verified")
    }) {
        Ok(())
    } else {
        Err(CHANGED.into())
    }
}

fn analysis_text(base: &Path, a: &Analysis) -> Result<String> {
    signed_source(base, "table", &a.anchor, &a.summary, &["csv.aggregate"])?;
    let mut lines = a.summary.lines();
    let n = lines
        .next()
        .and_then(|s| s.strip_prefix("CSV with header · "))
        .and_then(|s| s.strip_suffix(" data rows"))
        .and_then(|s| s.parse::<u32>().ok())
        .filter(|v| (1..=10000).contains(v))
        .ok_or(TABLE)?;
    let mut text = format!("{HEADER}\n");
    for [col, blank, num, sum] in &a.columns {
        let total = if sum.is_empty() {
            String::new()
        } else {
            format!(", sum {sum}")
        };
        let fields = blank
            .parse::<u32>()
            .ok()
            .zip(num.parse::<u32>().ok())
            .and_then(|(x, y)| x.checked_add(y))
            .ok_or(TABLE)?;
        if fields > n
            || (!sum.is_empty() && fields != n)
            || lines.next()
                != Some(format!("Column {col} · {blank} blank, {num} numeric{total}").as_str())
        {
            return Err(CHANGED.into());
        }
        text.push_str(&format!("{col}\t{blank}\t{num}\t{sum}\n"));
    }
    if lines.next().is_some() {
        return Err(CHANGED.into());
    }
    Ok(text)
}

fn build(base: &Path, t: &Task, r: Request, id: String, expires: u64) -> Result<Plan> {
    directory(base)?;
    if !r.excel && !r.word
        || r.run.is_some() && r.chat.is_some()
        || r.reconcile.is_some()
            && (r.chat.is_some() || r.run.is_some() || r.slot.is_some() || !r.brief.is_empty())
        || r.slot.is_some() != (r.run.is_some() && r.word)
        || (!r.word || r.chat.is_some() || r.run.is_some()) && !r.brief.is_empty()
    {
        return Err("Choose one Office source and at least one app.".into());
    }
    let selected = display::select(&t.displays, Some(&r.display))?;
    let mut source = Vec::new();
    let (table, brief) = if let Some(run) = &r.reconcile {
        let done = t
            .reconciled
            .as_ref()
            .filter(|d| &d.anchor.run == run)
            .ok_or(CHANGED)?;
        let (table, brief) = crate::reconcile::completed(base, done)?;
        reconciled::check(&table)?;
        if brief.contains('\r') || !revisions::plain(&brief) {
            return Err(CHANGED.into());
        }
        source.push(done.anchor.final_hash.clone());
        (r.excel.then_some(table), r.word.then_some(brief))
    } else if let Some(run) = &r.run {
        let done = t
            .desk
            .finished
            .get(run)
            .filter(|d| &d.anchor.run == run)
            .ok_or(CHANGED)?;
        let products = done.validated_outputs(base)?;
        source.push(done.anchor.final_hash.clone());
        let table = if r.excel {
            let mut tables = products.iter().filter(|p| p.tool == "table");
            let p = tables.next().ok_or(TABLE)?;
            if tables.next().is_some() || p.hash != hash(&p.text) {
                return Err(TABLE.into());
            }
            Some(p.text.clone())
        } else {
            None
        };
        let brief = r
            .slot
            .map(|i| products.get(i).map(|p| p.text.clone()).ok_or(CHANGED))
            .transpose()?;
        (table, brief)
    } else {
        let (analysis, body) = if let Some(chat) = &r.chat {
            let turn = t
                .chat
                .turns
                .iter()
                .find(|v| &v.id == chat && v.anchor.run == v.id)
                .ok_or(CHANGED)?;
            signed_source(
                base,
                "chat",
                &turn.anchor,
                &turn.answer,
                &[
                    "answer.complete",
                    "answer.retry.result",
                    "answer.csv",
                    "answer.arithmetic",
                ],
            )?;
            source.push(turn.anchor.final_hash.clone());
            (turn.analysis.as_ref(), &turn.answer)
        } else {
            (t.chat.analysis.as_ref(), &r.brief)
        };
        let table = if r.excel {
            let a = analysis.ok_or(TABLE)?;
            source.push(a.anchor.final_hash.clone());
            Some(analysis_text(base, a)?)
        } else {
            None
        };
        (table, r.word.then(|| body.clone()))
    };
    if let Some(text) = table.as_deref().filter(|_| r.reconcile.is_none()) {
        validate_table(text)?;
    }
    let brief = brief.map(|s| s.replace("\r\n", "\n").replace('\r', "\n"));
    if brief.as_ref().is_some_and(|s| !revisions::plain(s)) {
        return Err("Use plain text up to 16,000 UTF-16 units for the Word brief.".into());
    }
    let folder = base.join(format!("windows-{id}"));
    if folder.try_exists().map_err(|_| CHANGED)?
        || folder.to_str().ok_or(CHANGED)?.encode_utf16().count() > 180
    {
        return Err("Office requires a new workspace with a shorter local path.".into());
    }
    let folder = folder.to_str().ok_or(CHANGED)?.to_string();
    let files: Vec<String> = [r.excel, r.word]
        .into_iter()
        .zip(FILES)
        .filter(|(enabled, _)| *enabled)
        .map(|(_, file)| file.to_owned())
        .collect();
    let manifest = bytes(&serde_json::json!({
        "version":"office.v1","run":id,"source":source,"request_hash":hash(bytes(&r)?),
        "live":r.live,"display":selected,"inventory":t.displays,"expires_utc_ms":expires,
        "table":table.as_ref().map(hash),"brief":brief.as_ref().map(hash),
        "workspace":hash(&folder),"files":files,"companion":option_env!("SWARM_HOST_SHA256")
    }))?;
    Ok(Plan {
        preview: Preview {
            approval: hash(&manifest),
            folder,
            display: selected,
            live: r.live,
            table,
            brief,
            files,
            expires_utc_ms: expires,
        },
        request: r,
        id,
        inventory: t.displays.clone(),
        manifest,
    })
}
fn ready(request: &Request) -> Result<()> {
    let apps = status()?;
    for (wanted, state, name) in [
        (request.excel, apps.excel, "Excel"),
        (request.word, apps.word, "Word"),
    ] {
        if wanted && state != "ready" {
            return Err(if state == "running" {
                format!("{name} is already running. Close it yourself before approving.")
            } else {
                format!("The desktop edition of {name} is unavailable.")
            });
        }
    }
    Ok(())
}
pub fn prepare(base: &Path, t: &Task, request: Request) -> Result<Plan> {
    let plan = build(base, t, request, token(), now()? + TTL)?;
    ready(&plan.request)?;
    if displays()? != plan.inventory {
        return Err(CHANGED.into());
    }
    Ok(plan)
}

#[derive(Default)]
struct State {
    stage: [u8; 2],
    saved: [Option<String>; 2],
    shown: [usize; 2],
    waited: [bool; 2],
}
impl State {
    fn message(&self, p: &Preview) -> String {
        let mut result = format!(
            "Saved and verified {} in Microsoft Office.",
            p.files.join(" and ")
        );
        if p.live {
            let missing: Vec<_> = (0..2)
                .filter(|&i| self.stage[i] == 3 && self.shown[i] == 0)
                .map(|i| APPS[i])
                .collect();
            if !missing.is_empty() {
                result.push_str(&format!(
                    " No visible range was confirmed in {}.",
                    missing.join(" or ")
                ));
            }
        }
        result
    }
    fn parse(&mut self, line: &str, p: &Preview, time: u64) -> Result<(Step, String)> {
        let fields: Vec<_> = line.split('|').collect();
        if fields.len() < 4 || fields[0] != "office" {
            return Err(INVALID.into());
        }
        let slot = match fields[1] {
            "0" => 0,
            "1" => 1,
            _ => return Err(INVALID.into()),
        };
        let text = [&p.table, &p.brief][slot].as_ref().ok_or(INVALID)?;
        let mut step = Step {
            slot,
            app: APPS[slot],
            stage: "open",
            elapsed_ms: time,
            x: None,
            y: None,
        };
        let digest = match (self.stage[slot], fields[2], fields.len()) {
            (0, "open", 4) if fields[3] == hash("") => {
                self.stage[slot] = 1;
                hash("")
            }
            (1, "uncover", 4)
                if p.live && !self.waited[slot] && matches!(fields[3], "covered" | "disabled") =>
            {
                self.waited[slot] = true;
                step.stage = "uncover";
                hash(bytes(&(&step, fields[3]))?)
            }
            (1, "show", 5) if p.live && self.shown[slot] < 16 => {
                let x = fields[3].parse::<i32>().map_err(|_| INVALID)?;
                let y = fields[4].parse::<i32>().map_err(|_| INVALID)?;
                if !p.display.contains(x, y) {
                    return Err(INVALID.into());
                }
                self.shown[slot] += 1;
                step.stage = "show";
                step.x = Some(x);
                step.y = Some(y);
                hash(bytes(&step)?)
            }
            (1, "populate", 4) if fields[3] == hash(text) => {
                self.stage[slot] = 2;
                step.stage = "populate";
                hash(text)
            }
            (2, "save", 4)
                if fields[3].len() == 64
                    && fields[3]
                        .bytes()
                        .all(|c| c.is_ascii_hexdigit() && !c.is_ascii_uppercase()) =>
            {
                self.stage[slot] = 3;
                step.stage = "save";
                self.saved[slot] = Some(fields[3].to_string());
                fields[3].to_string()
            }
            _ => return Err(INVALID.into()),
        };
        Ok((step, digest))
    }
    fn complete(&self, p: &Preview) -> bool {
        self.stage
            == [
                if p.table.is_some() { 3 } else { 0 },
                if p.brief.is_some() { 3 } else { 0 },
            ]
    }
}

fn failure(code: Option<i32>) -> String {
    match code{
        Some(2)=>"Run SwarmOS without administrator privileges.",
        Some(5)=>STOPPED,
        Some(6)=>"Office refused the brief, numeric precision or destination.",
        Some(10)=>"Office changed visibility or focus, or a dialog appeared. Review the app and any new files before continuing.",
        Some(11)=>"The approved display changed. Preview again.",
        Some(12)=>"An Office app is already running. No existing documents are authorized.",
        Some(13)=>"Could not verify the Microsoft signature or machine registration for Office 16.",
        Some(14)=>"Office automation or document verification failed. Inspect the workspace.",
        Some(15)=>"Office timed out. Check for any unfinished documents.",
        _=>"Office did not complete. Check the workspace before retrying.",
    }.into()
}

enum Pipe {
    Sent(ChildStdin),
    Line(String),
    Eof,
    Failed,
}
// Keep writes and reads off the supervisor. Even a stalled COM call or pipe
// cannot prevent an operator stop or the final job lifetime bound.
fn bridge(
    operation: Option<(&Path, &Preview)>,
    stop: &AtomicBool,
    mut observe: impl FnMut(&str, u64) -> Result<()>,
) -> Result<()> {
    let mut cmd = Command::new(executable()?);
    let mut input = Vec::new();
    if let Some((dir, p)) = operation {
        cmd.current_dir(dir)
            .args([if p.live { "office-live" } else { "office" }, "--display"])
            .env(
                "SWARM_APPROVED_DISPLAY",
                serde_json::to_string(&p.display).map_err(|_| INVALID)?,
            );
        for item in [&p.table, &p.brief] {
            let data = item
                .as_ref()
                .map(|text| STANDARD.encode(text))
                .unwrap_or_else(|| "-".into());
            input.extend(data.as_bytes());
            input.push(b'\n');
        }
        input.extend(p.display.id.as_bytes());
        input.push(b'\n');
    } else {
        cmd.arg("office-status");
    }
    let limit = Duration::from_secs(if operation.is_some() { 81 } else { 6 });
    supervise(cmd, input, stop, limit, failure, |line, time| {
        observe(line, time)?;
        Ok(None)
    })
}

// A helper can request the PID of one explicitly approved application. It is
// launched by the supervisor, outside this kill-on-close job, so stopping a
// verifier never terminates a retained user document. Office needs no reply.
pub(super) fn supervise(
    mut cmd: Command,
    input: Vec<u8>,
    stop: &AtomicBool,
    limit: Duration,
    failure: fn(Option<i32>) -> String,
    mut observe: impl FnMut(&str, u64) -> Result<Option<u32>>,
) -> Result<()> {
    let broken = "Invalid Windows companion response.";
    let started = Instant::now();
    if stop.load(Ordering::SeqCst) {
        return Err(failure(Some(5)));
    }
    let (mut child, mut writer, reader) = Worker::spawn(&mut cmd, 1)?;
    let mut reader = BufReader::new(reader);
    let (send, recv) = mpsc::sync_channel(8);
    let tx = send.clone();
    let (ready, wait) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let msg = if writer.write_all(&input).is_ok() {
            Pipe::Sent(writer)
        } else {
            Pipe::Failed
        };
        let _ = tx.send(msg);
        let _ = ready.send(());
    });
    thread::spawn(move || {
        // Both protocols consume the entire frame before their first reply.
        if wait.recv().is_err() {
            return;
        }
        for _ in 0..=40 {
            let mut line = String::new();
            match (&mut reader).take(257).read_line(&mut line) {
                Ok(0) => {
                    let _ = send.send(Pipe::Eof);
                    return;
                }
                Ok(n) if n <= 256 && line.ends_with('\n') => {
                    line.pop();
                    if line.ends_with('\r') {
                        line.pop();
                    }
                    if send.send(Pipe::Line(line)).is_err() {
                        return;
                    }
                }
                _ => break,
            }
        }
        let _ = send.send(Pipe::Failed);
    });
    let mut channel: Option<ChildStdin> = None;
    let result = (|| -> Result<()> {
        if stop.load(Ordering::SeqCst) {
            return Err(failure(Some(5)));
        }
        child.resume(stop)?;
        let mut eof = false;
        let mut replied = false;
        loop {
            if stop.load(Ordering::SeqCst) {
                return Err(failure(Some(5)));
            }
            if started.elapsed() > limit {
                return Err(failure(Some(15)));
            }
            if eof && channel.is_some() {
                if let Some(status) = child.try_wait().map_err(|_| broken)? {
                    return if status.success() {
                        Ok(())
                    } else {
                        Err(failure(status.code()))
                    };
                }
                thread::sleep(Duration::from_millis(10));
                continue;
            }
            match recv.recv_timeout(Duration::from_millis(25)) {
                Ok(Pipe::Line(line)) => {
                    if let Some(pid) = observe(&line, started.elapsed().as_millis() as u64)? {
                        if replied || pid == 0 {
                            return Err(broken.into());
                        }
                        // Only an eleven-byte decimal PID after a fully consumed request.
                        writeln!(channel.as_mut().ok_or(broken)?, "{pid}").map_err(|_| broken)?;
                        replied = true;
                    }
                }
                Ok(Pipe::Sent(stdin)) => channel = Some(stdin),
                Ok(Pipe::Eof) => eof = true,
                Err(mpsc::RecvTimeoutError::Timeout) => continue,
                _ => return Err(broken.into()),
            }
        }
    })();
    if result.is_err() {
        if let Some(mut stdin) = channel {
            // The small stop marker follows the flushed, fully read request.
            // A pipe may have stalled before consuming it, so never block here.
            thread::spawn(move || {
                let _ = stdin.write_all(b"STOP\n");
            });
            let until = Instant::now() + Duration::from_secs(4);
            while Instant::now() < until && matches!(child.try_wait(), Ok(None)) {
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
    drop(child);
    result
}

pub fn status() -> Result<Status> {
    let mut found = None;
    bridge(None, &AtomicBool::new(false), |line, _| {
        let status: Status = serde_json::from_str(line).map_err(|_| INVALID)?;
        if found.is_some()
            || [status.excel.as_str(), status.word.as_str()]
                .iter()
                .any(|s| !matches!(*s, "ready" | "missing" | "running"))
        {
            return Err(INVALID.into());
        }
        found = Some(status);
        Ok(())
    })?;
    found.ok_or_else(|| INVALID.into())
}

fn output(dir: &Path, slot: usize, expected: &str) -> Result<()> {
    let data = read_output(&dir.join(FILES[slot]), 8 * 1024 * 1024)?;
    if !data.starts_with(b"PK\x03\x04") || hash(&data) != expected {
        return Err("The saved Office file does not match its verified readback.".into());
    }
    Ok(())
}

fn authorized(plan: &Plan, approval: &str, now: u64) -> bool {
    let end = plan.preview.expires_utc_ms;
    approval == plan.preview.approval
        && hash(&plan.manifest) == approval
        && end > now
        && end <= now.saturating_add(TTL)
}
pub fn run(
    base: &Path,
    t: &Task,
    plan: Plan,
    approval: &str,
    stop: &AtomicBool,
    emit: impl Fn(Step),
) -> Result<(Completed, PathBuf)> {
    if stop.load(Ordering::SeqCst) {
        return Err(STOPPED.into());
    }
    if !authorized(&plan, approval, now()?) || t.displays != plan.inventory {
        return Err(CHANGED.into());
    }
    // Even hidden Office writes can surface a first-run or provider dialog.
    let _focus = super::focus::acquire(stop)?;
    ready(&plan.request)?;
    if displays()? != plan.inventory {
        return Err(CHANGED.into());
    }
    let fresh = build(
        base,
        t,
        plan.request.clone(),
        plan.id.clone(),
        plan.preview.expires_utc_ms,
    )?;
    if !authorized(&fresh, approval, now()?) || bytes(&fresh.preview)? != bytes(&plan.preview)? {
        return Err(CHANGED.into());
    }
    if stop.load(Ordering::SeqCst) {
        return Err(STOPPED.into());
    }
    let folder = format!("windows-{}", fresh.id);
    let dir = base.join(&folder);
    let key = identity(base)?;
    fs::create_dir(&dir).map_err(|_| "Cannot create the fresh Office folder.")?;
    directory(&dir)?;
    create(&dir.join("plan.json"), &fresh.manifest)?;
    let policy = hash(bytes(&(
        "office.com.v1",
        "new-only",
        "no-formulas",
        "no-send",
        &fresh.preview.display,
        &fresh.preview.files,
        fresh.preview.live,
        option_env!("SWARM_HOST_SHA256"),
    ))?);
    let mut chain = Chain::new(
        &dir.join("receipts.jsonl"),
        &fresh.id,
        &hash(rand::random::<[u8; 32]>()),
        key,
    )?;
    let mut last = approval.to_string();
    chain.record(
        approval,
        &policy,
        &last,
        &last,
        "office.approve",
        "prepared",
        "none",
    )?;
    let mut state = State::default();
    let result = (|| -> Result<()> {
        if !authorized(&fresh, approval, now()?) {
            return Err(CHANGED.into());
        }
        bridge(Some((&dir, &fresh.preview)), stop, |line, time| {
            let (s, digest) = state.parse(line, &fresh.preview, time)?;
            let saved = s.stage == "save";
            if saved {
                output(&dir, s.slot, &digest)?;
            }
            let tool = format!("office.{}.{}", s.app, s.stage);
            chain.record(
                approval,
                &policy,
                &last,
                &digest,
                &tool,
                if saved { "verified" } else { "observed" },
                "none",
            )?;
            last = digest;
            emit(s);
            Ok(())
        })?;
        if !state.complete(&fresh.preview)
            || read_output(&dir.join("plan.json"), 32768)? != fresh.manifest
        {
            return Err(INVALID.into());
        }
        for (slot, saved) in state.saved.iter().enumerate() {
            if let Some(expected) = saved {
                output(&dir, slot, expected)?;
            }
        }
        let complete = hash(bytes(&state.saved)?);
        chain.record(
            approval,
            &policy,
            &last,
            &complete,
            "office.complete",
            "verified",
            "none",
        )?;
        Ok(())
    })();
    if result.is_err() {
        chain.record(
            approval,
            &policy,
            &last,
            &last,
            "office.stop",
            "failed",
            "none",
        )?;
    }
    let anchor = chain.anchor.clone();
    drop(chain);
    verify(
        &read_output(&dir.join("receipts.jsonl"), 256 * 1024)?,
        &anchor,
    )?;
    create(&dir.join("anchor.json"), &bytes(&anchor)?)?;
    result?;
    let message = state.message(&fresh.preview);
    Ok((
        Completed {
            anchor,
            review_anchor: None,
            message,
            folder,
        },
        dir,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    const DATA:&str="column\tblank\tnumeric\tsum\n1\t0\t4\t15.75\n2\t1\t3\t-0.25\n3\t0\t0\t\n4\t0\t4\t177.125\n";
    const TEXT:&str="Quarterly operations review\n\nThe first group totals 15.75, and the second totals -0.25.\nThe last group totals 177.125.\n\nReview exceptions with the team · café Ω 東京";
    fn sample() -> Display {
        serde_json::from_str(r#"{"id":"\\\\.\\DISPLAY1","x":0,"y":0,"width":1440,"height":900,"primary":true,"dpi":120}"#).unwrap()
    }
    fn input(d: Display) -> Request {
        Request {
            excel: true,
            word: true,
            live: false,
            chat: None,
            run: None,
            reconcile: None,
            slot: None,
            brief: TEXT.into(),
            display: d,
        }
    }
    fn synthetic(base: &Path) -> Result<Analysis> {
        let id = token();
        let dir = base.join(format!("table-{id}"));
        fs::create_dir(&dir).unwrap();
        let summary="CSV with header · 4 data rows\nColumn 1 · 0 blank, 4 numeric, sum 15.75\nColumn 2 · 1 blank, 3 numeric, sum -0.25\nColumn 3 · 0 blank, 0 numeric\nColumn 4 · 0 blank, 4 numeric, sum 177.125\n";
        let columns = DATA
            .lines()
            .skip(1)
            .map(|l| {
                l.split('\t')
                    .map(str::to_string)
                    .collect::<Vec<_>>()
                    .try_into()
                    .unwrap()
            })
            .collect();
        let key = ed25519_dalek::SigningKey::generate(&mut rand::rngs::OsRng);
        let mut chain = Chain::new(&dir.join("receipts.jsonl"), &id, &hash("fixture"), key)?;
        chain.record(
            &hash("synthetic"),
            &hash("local"),
            &hash("input"),
            &hash(summary),
            "csv.aggregate",
            "observed",
            "none",
        )?;
        create(&dir.join("anchor.json"), &bytes(&chain.anchor)?)?;
        Ok(Analysis {
            columns,
            summary: summary.into(),
            anchor: chain.anchor,
        })
    }
    fn scratch() -> PathBuf {
        let p = std::env::temp_dir().join(format!("ot-{}", &token()[..10]));
        fs::create_dir(&p).unwrap();
        p
    }
    #[test]
    fn safe_aggregate_only() {
        validate_table(DATA).unwrap();
        validate_table(DATA.trim_end()).unwrap();
        for bad in [
            "=SUM(1)",
            "@A1",
            "++3",
            "1e2",
            "-.",
            "3.",
            "1.1234567",
            "-1,1",
            "12345678901234567",
        ] {
            assert!(validate_table(&DATA.replace("15.75", bad)).is_err());
        }
        for bad in [
            DATA.replace("1\t0\t4", "1\t9999\t4"),
            DATA.replace("1\t0\t4", "7\t0\t4"),
            DATA.replace("0\t0\t\n", "0\t0\t3\n"),
            DATA.replace("sum", "=SUM"),
        ] {
            assert!(validate_table(&bad).is_err());
        }
    }
    #[test]
    fn sources_and_approval_are_exact() -> Result<()> {
        let base = scratch();
        let mut t = Task::default();
        t.displays.push(sample());
        t.chat.analysis = Some(synthetic(&base)?);
        let r = input(sample());
        let plan = build(&base, &t, r.clone(), token(), TTL + 1)?;
        assert_eq!(plan.preview.brief.as_deref(), Some(TEXT));
        assert_eq!(plan.preview.table.as_deref(), Some(DATA));
        assert_eq!(plan.preview.files, FILES);
        assert!(authorized(&plan, &plan.preview.approval, 1));
        assert!(!authorized(&plan, &plan.preview.approval, 0));
        assert!(!authorized(&plan, &plan.preview.approval, TTL + 1));
        assert!(!authorized(&plan, "different", 1));
        let mut changed = r.clone();
        changed.live = true;
        let another = build(&base, &t, changed, plan.id.clone(), TTL + 1)?;
        assert_ne!(plan.preview.approval, another.preview.approval);
        let mut bad = r.clone();
        bad.slot = Some(0);
        assert!(build(&base, &t, bad, token(), TTL + 1).is_err());
        let mut bad = r.clone();
        bad.chat = Some(token());
        bad.run = Some(token());
        assert!(build(&base, &t, bad, token(), TTL + 1).is_err());
        let mut separate = r.clone();
        separate.reconcile = Some(token());
        assert!(build(&base, &t, separate.clone(), token(), TTL + 1).is_err());
        separate.brief.clear();
        // No completed reconciliation. Never silently substitute the selected
        // CSV or accept a caller-supplied run, manual brief or chat.
        assert!(build(&base, &t, separate.clone(), token(), TTL + 1).is_err());
        separate.chat = Some(token());
        assert!(build(&base, &t, separate, token(), TTL + 1).is_err());
        assert!(!serde_json::to_value(&r)
            .unwrap()
            .as_object()
            .unwrap()
            .contains_key("reconcile"));
        let mut bad = r.clone();
        bad.brief = "a\u{202e}b".into();
        assert!(build(&base, &t, bad, token(), TTL + 1).is_err());
        let mut word = r.clone();
        word.excel = false;
        assert_eq!(
            build(&base, &t, word, token(), TTL + 1)?.preview.files,
            ["Brief.docx"]
        );
        let mut excel = r.clone();
        excel.word = false;
        excel.brief.clear();
        assert_eq!(
            build(&base, &t, excel, token(), TTL + 1)?.preview.files,
            ["Table.xlsx"]
        );
        t.chat.analysis.as_mut().unwrap().columns[1][3] = "31".into();
        assert!(build(&base, &t, r, token(), TTL + 1).is_err());
        fs::remove_dir_all(&base).unwrap();
        Ok(())
    }
    #[test]
    fn strict_events_and_slots() {
        let mut p = Preview {
            approval: hash("test"),
            display: sample(),
            live: false,
            table: Some(DATA.into()),
            brief: Some(TEXT.into()),
            files: FILES.map(String::from).to_vec(),
            folder: String::new(),
            expires_utc_ms: TTL,
        };
        let mut state = State::default();
        let open = |i| format!("office|{i}|open|{}", hash(""));
        assert!(state.parse(&open(2), &p, 0).is_err());
        state.parse(&open(1), &p, 0).unwrap();
        state.parse(&open(0), &p, 1).unwrap();
        assert!(state.parse(&open(1), &p, 2).is_err());
        assert!(state.parse("office|1|show|40|40", &p, 3).is_err());
        p.live = true;
        assert!(state.parse("office|1|uncover|arbitrary", &p, 3).is_err());
        state.parse("office|1|uncover|covered", &p, 3).unwrap();
        assert!(state.parse("office|1|uncover|covered", &p, 3).is_err());
        state.parse("office|1|show|40|40", &p, 4).unwrap();
        assert!(state.parse("office|1|show|1440|0", &p, 5).is_err());
        assert!(state
            .parse(&format!("office|1|populate|{}", hash(DATA)), &p, 6)
            .is_err());
        for (i, text) in [DATA, TEXT].iter().enumerate() {
            assert!(!state.complete(&p));
            state
                .parse(&format!("office|{i}|populate|{}", hash(text)), &p, 7)
                .unwrap();
            let save = format!("office|{i}|save|{}", hash("file"));
            state.parse(&save, &p, 8).unwrap();
            assert!(state.parse(&save, &p, 9).is_err());
        }
        assert!(state.complete(&p));
        assert!(state
            .message(&p)
            .ends_with("No visible range was confirmed in Excel."));
        p.live = false;
        assert!(!state.message(&p).contains("visible range"));
    }
    #[test]
    #[ignore = "requires both installed apps closed and the pinned companion beside the test binary"]
    fn real_background() -> Result<()> {
        let base = scratch();
        let mut t = Task::default();
        t.displays = displays()?;
        t.chat.analysis = Some(synthetic(&base)?);
        let plan = prepare(&base, &t, input(t.displays[0].clone()))?;
        let approval = plan.preview.approval.clone();
        let events = std::cell::RefCell::new(Vec::new());
        let (completed, path) = run(&base, &t, plan, &approval, &AtomicBool::new(false), |ev| {
            events.borrow_mut().push(ev)
        })?;
        let rows = verify(
            &read_output(&path.join("receipts.jsonl"), 256 * 1024)?,
            &completed.anchor,
        )?;
        assert_eq!(rows.len(), 8);
        assert_eq!(events.borrow().len(), 6);
        assert!(rows.iter().all(|r| r.plan_hash == approval));
        for i in 0..2 {
            let digest = hash(read_output(&path.join(FILES[i]), 8 * 1024 * 1024)?);
            assert!(rows.iter().any(|r| r.tool_invocations
                == [format!("office.{}.save", APPS[i])]
                && r.post_state_hash == digest
                && r.status == "verified"));
        }
        println!("Verified Office workspace {}", path.display());
        Ok(())
    }
}
