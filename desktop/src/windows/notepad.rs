// SPDX-License-Identifier: MIT
//! One reviewed literal, one fresh editor. Only the native adapter can report
//! successful readback. A separate verified copy survives an unsaved tab.
use super::{display, displays, executable, office::supervise, revisions, Display};
use crate::{
    audit::{directory, token},
    dispatch::read_output,
    proof::*,
    queue::handoff::transfer::{self, Ticket},
    root, work, Session, Task,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::Path,
    process::Command,
    ptr::null,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{Emitter, State};
use windows_sys::Win32::{
    Foundation::CloseHandle,
    System::{
        SystemInformation::GetSystemDirectoryW,
        Threading::{CreateProcessW, PROCESS_INFORMATION, STARTF_USESHOWWINDOW, STARTUPINFOW},
    },
    UI::WindowsAndMessaging::SW_SHOWNOACTIVATE,
};

const TTL: u64 = 300_000;
const SNAPSHOT: &str = "Verified.txt";
const CHANGED: &str = "The editor approval or display changed. Preview again.";
const INVALID: &str = "The Notepad operation could not be verified. Check the new window.";
const STOPPED: &str = "Notepad stopped. Any open draft has been left for you.";
const RUNNING: &str = "Notepad is already running. Close it yourself before approving.";
const ABSENT: &str = "The Windows Notepad launcher is unavailable.";

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Status {
    pub notepad: String,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub text: String,
    pub display: Display,
    result: Option<String>,
}
pub struct Plan {
    id: String,
    preview: Preview,
    inventory: Vec<Display>,
    manifest: Vec<u8>,
    ticket: Option<Ticket>,
}
#[derive(Clone, Serialize)]
pub struct Preview {
    pub approval: String,
    pub folder: String,
    pub display: Display,
    pub text: String,
    pub filename: String,
    pub snapshot: String,
    pub expires_utc_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<String>,
}
#[derive(Clone, Serialize)]
struct Step {
    app: &'static str,
    slot: usize,
    stage: &'static str,
    elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    y: Option<i32>,
}
#[derive(Serialize)]
pub struct Completed {
    pub anchor: Anchor,
    pub folder: String,
    pub message: String,
    pub snapshot: String,
    pub saved: bool,
}
fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| CHANGED)?
        .as_millis()
        .try_into()
        .map_err(|_| CHANGED.into())
}
fn failure(code: Option<i32>) -> String {
    match code {
        Some(2)=>"Run SwarmOS without administrator privileges.",
        Some(5)=>STOPPED,Some(11)=>CHANGED,Some(12)=>RUNNING,Some(13)=>ABSENT,
        Some(10)=>"The editor was activated, moved, covered or changed. The window is left for you.",
        Some(14)=>"Notepad must show one new tab with a supported empty editor. Existing tabs are never authorized.",
        Some(15)=>"Notepad took too long. Check the window before retrying.",
        _=>INVALID
    }.into()
}
fn status(stop: &AtomicBool) -> Result<Status> {
    let mut result = None;
    let mut cmd = Command::new(executable()?);
    cmd.arg("notepad-status");
    supervise(
        cmd,
        Vec::new(),
        stop,
        Duration::from_secs(6),
        failure,
        |line, _| {
            let s: Status = serde_json::from_str(line).map_err(|_| INVALID)?;
            if result.is_some() || !matches!(s.notepad.as_str(), "ready" | "running" | "missing") {
                return Err(INVALID.into());
            }
            result = Some(s);
            Ok(None)
        },
    )?;
    result.ok_or_else(|| INVALID.into())
}
fn ready(stop: &AtomicBool) -> Result<()> {
    match status(stop)?.notepad.as_str() {
        "ready" => Ok(()),
        "running" => Err(RUNNING.into()),
        _ => Err(ABSENT.into()),
    }
}
fn build(base: &Path, t: &Task, r: Request, id: String, expires: u64) -> Result<Plan> {
    directory(base)?;
    if r.result.is_some()
        || id.len() != 32
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(CHANGED.into());
    }
    let text = r.text.replace("\r\n", "\n").replace('\r', "\n");
    if !revisions::plain(&text) {
        return Err("Use plain text up to 16,000 UTF-16 units.".into());
    }
    let display = display::select(&t.displays, Some(&r.display))?;
    let filename = format!("Swarm-{id}.txt");
    let dir = base.join(format!("windows-{id}"));
    if dir.try_exists().map_err(|_| CHANGED)?
        || dir
            .join(&filename)
            .to_str()
            .ok_or(CHANGED)?
            .encode_utf16()
            .count()
            > 248
    {
        return Err("Notepad needs a new, short local workspace.".into());
    }
    let folder = dir.to_str().ok_or(CHANGED)?.to_string();
    let manifest = bytes(&serde_json::json!({
        "version":"notepad.draft.v1","run":id,"expires_utc_ms":expires,
        "inventory":t.displays,"display":display,"text":hash(&text),
        "workspace":hash(&folder),"filename":filename,"snapshot":SNAPSHOT,
        "companion":option_env!("SWARM_HOST_SHA256"),
    }))?;
    Ok(Plan {
        id,
        preview: Preview {
            approval: hash(&manifest),
            folder,
            display,
            text,
            filename,
            snapshot: SNAPSHOT.into(),
            expires_utc_ms: expires,
            result: None,
        },
        inventory: t.displays.clone(),
        manifest,
        ticket: None,
    })
}
fn preview(
    base: &Path,
    t: &Task,
    mut request: Request,
    id: String,
    expires: u64,
    ticket: Option<Ticket>,
    stop: &AtomicBool,
) -> Result<Plan> {
    let Some(ticket) = ticket else {
        return build(base, t, request, id, expires);
    };
    if !request.text.is_empty() || request.result.take().as_ref() != Some(&ticket.anchor.run) {
        return Err(CHANGED.into());
    }
    ticket.confirm(base, t, stop, true)?;
    request.text = ticket.text.clone();
    let mut plan = build(base, t, request, id, ticket.expires_utc_ms)?;
    let mut manifest: serde_json::Value =
        serde_json::from_slice(&plan.manifest).map_err(|_| CHANGED)?;
    manifest["result"] = serde_json::json!(ticket.anchor.final_hash);
    plan.manifest = bytes(&manifest)?;
    plan.preview.approval = hash(&plan.manifest);
    plan.preview.result = Some(ticket.anchor.run.clone());
    plan.ticket = Some(ticket);
    Ok(plan)
}
fn check(plan: &Plan, approval: &str, now: u64) -> Result<()> {
    let end = plan.preview.expires_utc_ms;
    if end <= now
        || end > now.saturating_add(TTL)
        || approval != plan.preview.approval
        || hash(&plan.manifest) != approval
    {
        return Err(CHANGED.into());
    }
    Ok(())
}
fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}
// Do not let a verifier's JobObject kill a document once the user owns it.
// This is a fixed OS path and a supervisor-generated filename. No shell,
// editable command, file association, clipboard or input simulation.
fn launch(file: &Path) -> Result<u32> {
    if !read_output(file, 0)?.is_empty() {
        return Err(INVALID.into());
    }
    let mut buf = [0u16; 512];
    // SAFETY: the buffer and length agree. No truncation accepted.
    let n = unsafe { GetSystemDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err(ABSENT.into());
    }
    let system = String::from_utf16(&buf[..n]).map_err(|_| ABSENT)?;
    let exe = format!("{system}\\notepad.exe");
    let path = file.to_str().ok_or(CHANGED)?;
    if !file.is_absolute() || path.contains(['"', '\r', '\n', '\0']) {
        return Err(CHANGED.into());
    }
    let mut cmd = wide(&format!("\"{exe}\" \"{path}\""));
    let startup = STARTUPINFOW {
        cb: std::mem::size_of::<STARTUPINFOW>() as u32,
        dwFlags: STARTF_USESHOWWINDOW,
        wShowWindow: SW_SHOWNOACTIVATE as u16,
        ..Default::default()
    };
    let mut child = PROCESS_INFORMATION::default();
    // SAFETY: live NUL-terminated arguments, writable command buffer, no
    // inherited handles. Closing these handles never stops the new process.
    unsafe {
        if CreateProcessW(
            wide(&exe).as_ptr(),
            cmd.as_mut_ptr(),
            null(),
            null(),
            0,
            0,
            null(),
            buf.as_ptr(),
            &startup,
            &mut child,
        ) == 0
        {
            return Err(ABSENT.into());
        }
        CloseHandle(child.hThread);
        CloseHandle(child.hProcess);
    }
    Ok(child.dwProcessId)
}
#[derive(Default)]
struct Editor {
    phase: u8,
    shown: bool,
}
impl Editor {
    fn parse(&mut self, line: &str, p: &Preview, ms: u64) -> Result<(Step, String)> {
        let mut s = Step {
            app: "Notepad",
            slot: 0,
            stage: "",
            elapsed_ms: ms,
            x: None,
            y: None,
        };
        let digest = match (self.phase, line.split('|').collect::<Vec<_>>().as_slice()) {
            (1, ["notepad", "open", d]) if *d == hash("") => {
                self.phase = 2;
                s.stage = "open";
                d.to_string()
            }
            (2, ["notepad", "populate", d]) if *d == hash(&p.text) => {
                self.phase = 3;
                s.stage = "populate";
                d.to_string()
            }
            (3, ["notepad", "show", x, y]) if !self.shown => {
                let x = x.parse::<i32>().map_err(|_| INVALID)?;
                let y = y.parse::<i32>().map_err(|_| INVALID)?;
                if !p.display.contains(x, y) {
                    return Err(INVALID.into());
                }
                self.shown = true;
                s.stage = "show";
                s.x = Some(x);
                s.y = Some(y);
                hash(bytes(&s)?)
            }
            (3, ["notepad", "draft", d]) if *d == hash(&p.text) => {
                self.phase = 4;
                s.stage = "draft";
                d.to_string()
            }
            _ => return Err(INVALID.into()),
        };
        Ok((s, digest))
    }
}
fn snapshot(dir: &Path, plan: &Plan, editor: &Editor) -> Result<String> {
    let p = &plan.preview;
    if editor.phase != 4
        || !read_output(&dir.join(&p.filename), 0)?.is_empty()
        || read_output(&dir.join("plan.json"), 32768)? != plan.manifest
    {
        return Err(INVALID.into());
    }
    let file = dir.join(SNAPSHOT);
    create(&file, p.text.as_bytes())?;
    let data = read_output(&file, 65536)?;
    if data != p.text.as_bytes() {
        return Err(INVALID.into());
    }
    Ok(hash(data))
}
fn run(
    app: &tauri::AppHandle,
    base: &Path,
    t: &Task,
    plan: Plan,
    approval: &str,
    stop: &AtomicBool,
    emit: impl Fn(Step),
) -> Result<Completed> {
    check(&plan, approval, now()?)?;
    let _focus = super::focus::acquire(stop)?;
    ready(stop)?;
    if t.displays != plan.inventory || displays()? != plan.inventory {
        return Err(CHANGED.into());
    }
    let p = &plan.preview;
    let fresh = preview(
        base,
        t,
        Request {
            text: if plan.ticket.is_some() {
                String::new()
            } else {
                p.text.clone()
            },
            display: p.display.clone(),
            result: p.result.clone(),
        },
        plan.id.clone(),
        p.expires_utc_ms,
        plan.ticket.clone(),
        stop,
    )?;
    check(&fresh, approval, now()?)?;
    if bytes(&fresh.preview)? != bytes(p)? {
        return Err(CHANGED.into());
    }
    if let Some(link) = &plan.ticket {
        let prompt=format!("Use the verified Calculator result from task {} in a new Notepad draft for task {}?\n\nExact text\n{}\n\nDisplay   {}\nNew file   {}\n\nNotepad can take focus or restore tabs. The draft remains unsaved. A separate Verified.txt will contain this number in the new workspace. No clipboard access or additional task is authorized.",
            link.source+1,link.slot+1,p.text,p.display.id,p.filename);
        crate::permissions::approve_leased(
            &_focus,
            app,
            "Open Notepad with this number?",
            &prompt,
            stop,
        )?;
        link.confirm(base, t, stop, true)?;
        ready(stop)?;
        check(&plan, approval, now()?)?;
        if displays()? != plan.inventory {
            return Err(CHANGED.into());
        }
    }
    if stop.load(Ordering::SeqCst) {
        return Err(STOPPED.into());
    }
    let folder = format!("windows-{}", plan.id);
    let dir = base.join(&folder);
    let key = identity(base)?;
    fs::create_dir(&dir).map_err(|_| "Cannot create the new editor workspace.")?;
    directory(&dir)?;
    create(&dir.join("plan.json"), &plan.manifest)?;
    let policy = hash(bytes(&(
        "notepad.draft.v1",
        "fresh-only",
        "no-save",
        "no-input",
        &p.display,
        option_env!("SWARM_HOST_SHA256"),
    ))?);
    let mut chain = Chain::new(
        &dir.join("receipts.jsonl"),
        &plan.id,
        &hash(rand::random::<[u8; 32]>()),
        key,
    )?;
    let mut last = approval.to_string();
    chain.record(
        approval,
        &policy,
        &last,
        &last,
        "notepad.approve",
        "prepared",
        "none",
    )?;
    let mut editor = Editor::default();
    let result = (|| -> Result<()> {
        let mut cmd = Command::new(executable()?);
        cmd.current_dir(&dir).args(["notepad", "--display"]).env(
            "SWARM_APPROVED_DISPLAY",
            serde_json::to_string(&p.display).map_err(|_| INVALID)?,
        );
        let file = dir.join(&p.filename);
        create(&file, b"")?;
        let input = format!("{}\n{}\n", STANDARD.encode(&p.text), p.display.id);
        let started = Instant::now();
        supervise(
            cmd,
            input.into_bytes(),
            stop,
            Duration::from_secs(22),
            failure,
            |line, time| {
                if stop.load(Ordering::SeqCst) {
                    return Err(STOPPED.into());
                }
                if line == "notepad|launch" && editor.phase == 0 {
                    check(&plan, approval, now()?)?;
                    if let Some(link) = &plan.ticket {
                        link.confirm(base, t, stop, true)?;
                    }
                    editor.phase = 1;
                    return launch(&file).map(Some);
                }
                let (event, digest) = editor.parse(line, p, time)?;
                chain.record(
                    approval,
                    &policy,
                    &last,
                    &digest,
                    &format!("notepad.{}", event.stage),
                    "observed",
                    "none",
                )?;
                last = digest;
                emit(event);
                Ok(None)
            },
        )?;
        if stop.load(Ordering::SeqCst) {
            return Err(STOPPED.into());
        }
        let verified = snapshot(&dir, &plan, &editor)?;
        chain.record(
            approval,
            &policy,
            &last,
            &verified,
            "notepad.snapshot",
            "verified",
            "none",
        )?;
        emit(Step {
            app: "Notepad",
            slot: 0,
            stage: "snapshot",
            elapsed_ms: started.elapsed().as_millis() as u64,
            x: None,
            y: None,
        });
        Ok(())
    })();
    if result.is_err() {
        chain.record(
            approval,
            &policy,
            &last,
            &last,
            "notepad.stop",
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
    let location = if editor.shown {
        "The editor exposed a verified text location."
    } else {
        "No visible text coordinates were confirmed."
    };
    Ok(Completed{anchor,folder,message:format!("Verified the unsaved Notepad draft and wrote a separate Verified.txt. Save the open draft yourself to update its empty file. {location}"),snapshot:SNAPSHOT.into(),saved:false})
}
#[tauri::command]
pub async fn notepad_status(state: State<'_, Session>) -> Result<Status> {
    work(state, |_, stop| status(stop)).await
}
#[tauri::command]
pub async fn notepad_preview(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    request: Request,
) -> Result<Preview> {
    work(state, move |t, stop| {
        t.notepad_pending = None;
        let ticket = transfer::take(t, request.result.as_deref())?;
        let plan = preview(
            &root(&app)?,
            t,
            request,
            token(),
            now()? + TTL,
            ticket,
            stop,
        )?;
        ready(stop)?;
        if displays()? != plan.inventory {
            return Err(CHANGED.into());
        }
        if stop.load(Ordering::SeqCst) {
            return Err(STOPPED.into());
        }
        let preview = plan.preview.clone();
        t.notepad_pending = Some(plan);
        Ok(preview)
    })
    .await
}
#[tauri::command]
pub async fn notepad_run(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    approval: String,
) -> Result<Completed> {
    work(state, move |t, stop| {
        let plan = t.notepad_pending.take().ok_or(CHANGED)?;
        let text = plan.preview.text.clone();
        let ticket = plan.ticket.clone();
        let base = root(&app)?;
        let done = run(&app, &base, t, plan, &approval, stop, |step| {
            let _ = app.emit("notepad-step", step);
        })?;
        t.chat
            .exports
            .insert(done.folder.clone(), base.join(&done.folder));
        if !stop.load(Ordering::SeqCst) {
            if let Some(ticket) = ticket {
                t.handoffs.linked_notepad(ticket, &done.anchor);
            } else {
                t.handoffs.notepad(&text, &done.anchor);
            }
        }
        Ok(done)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    const TEXT: &str = "Quarterly briefing · 2026\n\nRange 12–17\t分析\n";
    fn display() -> Display {
        serde_json::from_str(r#"{"id":"\\\\.\\DISPLAY1","x":-1440,"y":-180,"width":1440,"height":900,"primary":true,"dpi":120}"#).unwrap()
    }
    fn request(text: &str) -> Request {
        Request {
            result: None,
            text: text.into(),
            display: display(),
        }
    }
    fn fixture() -> (std::path::PathBuf, Task) {
        let root = std::env::temp_dir().join(format!("np-{}", &token()[..12]));
        fs::create_dir(&root).unwrap();
        let mut t = Task::default();
        t.displays.push(display());
        (root, t)
    }
    #[test]
    fn exact_pending_request() -> Result<()> {
        let (base, t) = fixture();
        let p = build(
            &base,
            &t,
            request(&TEXT.replace('\n', "\r\n")),
            token(),
            TTL + 1,
        )?;
        assert_eq!(p.preview.text, TEXT);
        assert_eq!(p.preview.filename, format!("Swarm-{}.txt", p.id));
        let approval = &p.preview.approval;
        check(&p, approval, 1)?;
        assert!(check(&p, approval, 0).is_err());
        assert!(check(&p, approval, TTL + 1).is_err());
        assert!(check(&p, "unbound", 1).is_err());
        let changed = build(&base, &t, request("different"), p.id.clone(), TTL + 1)?;
        assert!(check(&changed, approval, 1).is_err());
        let mut moved = request(TEXT);
        moved.display.id.push('2');
        assert!(build(&base, &t, moved, token(), TTL + 1).is_err());
        assert!(build(&base, &t, request(TEXT), "../".repeat(11), TTL + 1).is_err());
        for bad in ["", "a\0b", "\t", "a\u{202e}b", &"😀".repeat(8001)] {
            assert!(build(&base, &t, request(bad), token(), TTL + 1).is_err());
        }
        let mut params = serde_json::json!({"text":TEXT,"display":display()});
        for key in ["command", "path", "filename", "pid"] {
            params[key] = "unauthorized".into();
            assert!(serde_json::from_value::<Request>(params.clone()).is_err());
            params.as_object_mut().unwrap().remove(key);
        }
        fs::remove_dir(base).unwrap();
        Ok(())
    }
    fn populated(p: &Preview) -> Result<Editor> {
        let mut e = Editor::default();
        let open = format!("notepad|open|{}", hash(""));
        assert!(e.parse(&open, p, 0).is_err());
        e.phase = 1;
        e.parse(&open, p, 1)?;
        assert!(e.parse(&open, p, 2).is_err());
        assert!(e.parse("notepad|show|-128|0", p, 3).is_err());
        assert!(e.parse("notepad|populate|bad", p, 4).is_err());
        e.parse(&format!("notepad|populate|{}", hash(&p.text)), p, 5)?;
        Ok(e)
    }
    #[test]
    fn exact_readback_and_visible_bounds() -> Result<()> {
        let (base, t) = fixture();
        let p = build(&base, &t, request(TEXT), token(), TTL + 1)?.preview;
        let draft = format!("notepad|draft|{}", hash(TEXT));
        let mut e = populated(&p)?;
        e.parse(&draft, &p, 6)?;
        assert_eq!(e.phase, 4);
        let mut e = populated(&p)?;
        for invalid in [
            "notepad|show|0|0",
            "notepad|show|-1441|3",
            "notepad|show|-12|-181",
            "notepad|show|-12|720",
            "notepad|draft|bad",
            "notepad|save|bad",
        ] {
            assert!(e.parse(invalid, &p, 6).is_err());
        }
        let show = "notepad|show|-1390|380";
        let (s, _) = e.parse(show, &p, 7)?;
        assert_eq!(
            (s.slot, s.stage, s.x, s.y),
            (0, "show", Some(-1390), Some(380))
        );
        assert!(e.parse(show, &p, 8).is_err());
        e.parse(&draft, &p, 9)?;
        assert!(e.parse(&draft, &p, 10).is_err());
        fs::remove_dir(base).unwrap();
        Ok(())
    }
    #[test]
    fn original_remains_empty_snapshot_no_overwrite() -> Result<()> {
        let (base, t) = fixture();
        let p = build(&base, &t, request(TEXT), token(), TTL + 1)?;
        let dir = Path::new(&p.preview.folder);
        fs::create_dir(dir).unwrap();
        assert!(build(&base, &t, request(TEXT), p.id.clone(), TTL + 1).is_err());
        let doc = dir.join(&p.preview.filename);
        let manifest = dir.join("plan.json");
        create(&doc, &[])?;
        create(&manifest, &p.manifest)?;
        let mut e = populated(&p.preview)?;
        assert!(snapshot(dir, &p, &e).is_err());
        e.parse(&format!("notepad|draft|{}", hash(TEXT)), &p.preview, 8)?;
        fs::write(&doc, b"changed").unwrap();
        assert!(snapshot(dir, &p, &e).is_err());
        assert_eq!(read_output(&doc, 32)?, b"changed");
        fs::write(&doc, []).unwrap();
        fs::write(&manifest, b"stale").unwrap();
        assert!(snapshot(dir, &p, &e).is_err());
        fs::write(&manifest, &p.manifest).unwrap();
        assert_eq!(snapshot(dir, &p, &e)?, hash(TEXT));
        assert_eq!(read_output(&dir.join(SNAPSHOT), 65536)?, TEXT.as_bytes());
        assert!(snapshot(dir, &p, &e).is_err());
        assert!(read_output(&doc, 0)?.is_empty());
        for f in [doc, manifest, dir.join(SNAPSHOT)] {
            fs::remove_file(f).unwrap();
        }
        fs::remove_dir(dir).unwrap();
        fs::remove_dir(base).unwrap();
        Ok(())
    }
}

// Build a real preview in queue integration tests without a Windows launch.
#[cfg(test)]
pub(crate) fn preview_fixture(
    base: &Path,
    t: &Task,
    id: &str,
    ticket: Ticket,
    text: &str,
) -> Result<Vec<u8>> {
    let request = Request {
        text: text.into(),
        display: t.displays[0].clone(),
        result: Some(ticket.anchor.run.clone()),
    };
    let plan = preview(
        base,
        t,
        request,
        id.into(),
        now()? + TTL,
        Some(ticket),
        &AtomicBool::new(false),
    )?;
    check(&plan, &plan.preview.approval, now()?)?;
    Ok(plan.manifest)
}
