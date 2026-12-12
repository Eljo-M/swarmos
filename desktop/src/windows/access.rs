// SPDX-License-Identifier: MIT
//! One expressly approved UI Automation operation. Only the pinned companion
//! sees process handles. The webview gets short-lived random references.
use super::{display, displays, executable, worker::Worker, Display};
use crate::{
    audit::{directory, token},
    dispatch::read_output,
    permissions,
    proof::*,
    root, work, Session,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{de::DeserializeOwned, Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::{Read, Write},
    path::{Path, PathBuf},
    process::Command,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use zeroize::Zeroizing;

const INVALID: &str = "Windows returned an unsupported or incomplete response.";
const STALE: &str = "Selection changed or expired. Refresh the windows and inspect again.";
const NOT_SENT: &str = "No action was sent. Inspect the control again. After approval, switch to the chosen app within ten seconds and keep the control visible.";
const STOP: &str = "Windows access stopped.";
const LIMIT: usize = 128 * 1024;
const READ_TTL: u64 = 180_000;
const ACTION_TTL: u64 = 90_000;

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Target {
    id: String,
    app: String,
    image: String,
    pid: u32,
    hwnd: String,
    started: String,
    title: String,
}

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Item {
    id: String,
    label: String,
    role: String,
    action: String,
    state: String,
    x: i32,
    y: i32,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    id: String,
    action: String,
    observed: String,
    x: i32,
    y: i32,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    marker: Option<Marker>,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Marker {
    state: String,
    elapsed_ms: u64,
    #[serde(skip_serializing_if = "Option::is_none")]
    x: Option<i32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    y: Option<i32>,
}
impl Marker {
    fn valid(&self, c: &Item) -> bool {
        match self.state.as_str() {
            "painted" | "interrupted" => {
                self.elapsed_ms <= 24500
                    && (self.state != "painted" || self.elapsed_ms >= 380)
                    && (self.x, self.y) == (Some(c.x), Some(c.y))
            }
            "moved" | "covered" | "unconfirmed" | "unavailable" => {
                self.elapsed_ms == 0 && self.x.is_none() && self.y.is_none()
            }
            _ => false,
        }
    }
}

#[derive(Serialize)]
struct Window {
    id: String,
    app: String,
    title: String,
}
#[derive(Serialize)]
struct Control {
    id: String,
    label: String,
    role: String,
    state: String,
    actions: Vec<String>,
    x: i32,
    y: i32,
}
#[derive(Serialize)]
pub struct Listing {
    windows: Vec<Window>,
    anchor: Anchor,
}
#[derive(Serialize)]
pub struct Inspection {
    window: Window,
    controls: Vec<Control>,
    anchor: Anchor,
}
mod candidate;
pub mod grid;
pub mod layout;
pub mod parallel;
pub mod selection;
#[derive(Serialize)]
pub struct Proposal {
    window: Window,
    control: Option<Control>,
    anchor: Anchor,
}
#[derive(Serialize)]
pub struct Preview {
    marker: bool,
    approval: String,
    window: Window,
    control: Control,
    action: String,
    text: String,
    expires_utc_ms: u64,
}
#[derive(Serialize)]
pub struct Outcome {
    #[serde(skip_serializing_if = "Option::is_none")]
    marker: Option<Marker>,
    anchor: Anchor,
    status: &'static str,
    message: String,
}

fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| STALE)?
        .as_millis()
        .try_into()
        .map_err(|_| STALE.into())
}
#[derive(Clone)]
struct Lifetime {
    start: Instant,
    expires: u64,
    ttl: u64,
}
impl Lifetime {
    fn new(ttl: u64) -> Result<Self> {
        Ok(Self {
            start: Instant::now(),
            expires: now()?.checked_add(ttl).ok_or(STALE)?,
            ttl,
        })
    }
    fn check(&self) -> Result<()> {
        if self.start.elapsed().as_millis() >= self.ttl as u128
            || !(self.expires - self.ttl..self.expires).contains(&now()?)
        {
            return Err(STALE.into());
        }
        Ok(())
    }
}
struct Catalog {
    listing: String,
    lifetime: Lifetime,
    inventory: Vec<Display>,
    display: Display,
    targets: Vec<(String, Target)>,
}
struct Snapshot {
    lifetime: Lifetime,
    window_id: String,
    controls: Vec<(String, Item)>,
    pin: String,
}
struct Plan {
    marker: bool,
    lifetime: Lifetime,
    run: String,
    control_id: String,
    text: Zeroizing<String>,
    approval: String,
}
#[derive(Default)]
pub struct State {
    grid: Option<grid::Pending>,
    catalog: Option<Catalog>,
    snapshot: Option<Snapshot>,
    pending: Option<Plan>,
    readers: Option<parallel::Pending>,
}

fn digest(s: &str) -> bool {
    s.len() == 64
        && s.bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
}
fn number(s: &str) -> bool {
    s.parse::<u64>().is_ok_and(|n| n > 0 && n.to_string() == s)
}
fn sensitive(s: &str) -> bool {
    let folded = s.to_lowercase();
    let compact: String = folded.chars().filter(|c| c.is_alphanumeric()).collect();
    [
        "apikey",
        "passkey",
        "security",
        "privacy",
        "incognito",
        "private",
        "wallet",
        "bank",
        "authenticat",
        "twofactor",
        "verification",
        "pincode",
        "signin",
        "login",
        "payment",
        "checkout",
        "creditcard",
        "account",
        "administrator",
        "transfer",
        "delete",
        "send",
        "publish",
        "install",
        "approval",
        "medical",
        "health",
        "confidential",
        "encrypt",
        "password",
        "passphrase",
        "passcode",
        "secret",
        "token",
        "bearer",
        "authorization",
        "credential",
        "recoverycode",
        "accesskey",
        "githubpat",
        "keyvault",
        "sessionid",
        "authcode",
        "powershell",
        "javascript",
        "vbscript",
        "cmdexe",
        "scriptblock",
        "mshta",
        "rundll32",
    ]
    .iter()
    .any(|k| compact.contains(*k))
        || [
            "sk-", "ghp", "akia", "eyj", "xoxb", "xoxp", "http", "www.", "ssh-",
        ]
        .iter()
        .any(|k| folded.contains(*k))
        || folded.split(|c: char| !c.is_alphanumeric()).any(|p| {
            matches!(
                p,
                "pin" | "otp" | "totp" | "pwd" | "mfa" | "2fa" | "cookie" | "script"
            ) || p.len() >= 24 && p.bytes().all(|b| b.is_ascii_alphanumeric())
        })
        || folded
            .chars()
            .try_fold(0, |n, c| {
                if c.is_numeric() {
                    (n < 5).then_some(n + 1)
                } else {
                    Some(0)
                }
            })
            .is_none()
}
fn clean(s: &str) -> bool {
    !s.chars().any(|c| c.is_control() || matches!(c,'\u{00ad}'|'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))
}
fn allowed_text(s: &str) -> bool {
    if s.is_empty()
        || s.len() > 512
        || s.starts_with(['.', '-'])
        || s.trim() != s
        || !clean(s)
        || sensitive(s)
        || !s.chars().any(char::is_alphanumeric)
    {
        return false;
    }
    let mut chars = s.chars().peekable();
    let mut prev_numeric = false;
    while let Some(c) = chars.next() {
        if c == '.'
            && chars
                .peek()
                .is_some_and(|&n| n != ' ' && !(prev_numeric && n.is_numeric()))
        {
            return false;
        }
        if !(c.is_alphanumeric() || matches!(c, ' ' | ',' | '.' | '-' | '\u{0300}'..='\u{036f}')) {
            return false;
        }
        prev_numeric = c.is_numeric();
    }
    true
}
impl Target {
    fn runtime_host(&self) -> bool {
        // A trusted interpreter signature says nothing about its loaded program.
        // The companion also checks the original executable name before mutation.
        let stem = self
            .app
            .trim_end_matches(|c: char| c.is_ascii_digit() || "._-".contains(c));
        matches!(
            stem.to_ascii_lowercase().as_str(),
            "dotnet"
                | "python"
                | "pythonw"
                | "py"
                | "pyw"
                | "pypy"
                | "pypyw"
                | "node"
                | "nodejs"
                | "java"
                | "javaw"
                | "javaws"
                | "ruby"
                | "rubyw"
                | "perl"
                | "php"
                | "php-cgi"
                | "lua"
                | "luajit"
                | "wscript"
                | "cscript"
                | "powershell"
                | "powershell_ise"
                | "pwsh"
                | "deno"
                | "bun"
                | "mshta"
                | "rundll"
                | "autohotkey"
                | "autohotkeyu"
                | "autohotkeya"
                | "autoit"
                | "msbuild"
                | "mono"
                | "mono-sgen"
                | "julia"
                | "cmd"
                | "conhost"
                | "electron"
                | "csi"
                | "fsi"
                | "tclsh"
                | "wish"
                | "rscript"
        )
    }
    fn valid(&self) -> bool {
        digest(&self.id)
            && self.pid > 0
            && number(&self.hwnd)
            && number(&self.started)
            && !self.app.is_empty()
            && self.image.len() <= 72
            && self.app.trim() == self.app
            && (self.app.eq_ignore_ascii_case("notepad++")
                || self
                    .app
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b" ._()-".contains(&b)))
            && self
                .image
                .eq_ignore_ascii_case(&format!("{}.exe", self.app))
            && self.title.encode_utf16().count() <= 96
    }
    fn public(&self, id: &str) -> Window {
        let private = sensitive(&self.title)
            || !clean(&self.title)
            || self
                .title
                .contains(['@', '/', '\\', '=', ':', '<', '>', '"', '&']);
        Window {
            id: id.into(),
            app: self.app.clone(),
            title: if private {
                String::new()
            } else {
                self.title.clone()
            },
        }
    }
}
impl Item {
    fn valid(&self, d: &Display) -> bool {
        if !digest(&self.id)
            || !d.contains(self.x, self.y)
            || !clean(&self.label)
            || self.label.is_empty()
            || self.label.encode_utf16().count() > 48
            || sensitive(&self.label)
        {
            return false;
        }
        let name = self.label.to_ascii_lowercase();
        let name = name.as_str();
        match (
            self.action.as_str(),
            self.role.as_str(),
            self.state.as_str(),
        ) {
            ("invoke", "Button", "ready") => matches!(
                name,
                "zoom in"
                    | "zoom out"
                    | "actual size"
                    | "fit to window"
                    | "fit to page"
                    | "show details"
                    | "hide details"
                    | "show preview"
                    | "hide preview"
            ),
            ("write", "Edit", "empty") => matches!(
                name,
                "note"
                    | "notes"
                    | "draft"
                    | "description"
                    | "caption"
                    | "plain text"
                    | "scratchpad"
                    | "annotation"
                    | "summary"
            ),
            ("select", "TabItem" | "RadioButton", "unselected")
            | ("observe", "TabItem" | "RadioButton", "selected") => matches!(
                name,
                "home"
                    | "view"
                    | "overview"
                    | "details"
                    | "preview"
                    | "layout"
                    | "summary"
                    | "general"
                    | "design"
                    | "review"
                    | "properties"
                    | "grid"
                    | "list"
                    | "outline"
                    | "statistics"
                    | "table"
                    | "chart"
                    | "page layout"
                    | "normal"
                    | "reading view"
                    | "data"
                    | "format"
                    | "insert"
                    | "draw"
                    | "help"
            ),
            ("expand", "TreeItem" | "Group", "collapsed")
            | ("collapse", "TreeItem" | "Group", "expanded") => {
                matches!(
                    name,
                    "details"
                        | "preview"
                        | "properties"
                        | "outline"
                        | "view"
                        | "layout"
                        | "summary"
                        | "layers"
                        | "navigation"
                        | "statistics"
                        | "tools"
                        | "formatting"
                )
            }
            ("toggle", "CheckBox", "on" | "off") => matches!(
                name,
                "show details"
                    | "show preview"
                    | "show grid"
                    | "grid"
                    | "gridlines"
                    | "show gridlines"
                    | "show ruler"
                    | "ruler"
                    | "show status bar"
                    | "status bar"
                    | "word wrap"
                    | "wrap text"
                    | "show line numbers"
                    | "line numbers"
                    | "show whitespace"
                    | "show guides"
                    | "show outline"
                    | "show legend"
            ),
            _ => false,
        }
    }
    fn public(&self, id: &str) -> Control {
        Control {
            id: id.into(),
            label: self.label.clone(),
            role: self.role.clone(),
            state: self.state.clone(),
            actions: if self.action == "observe" {
                Vec::new()
            } else {
                vec![self.action.clone()]
            },
            x: self.x,
            y: self.y,
        }
    }
    fn accepts(&self, r: &Observation, text: &str, w: &Target) -> bool {
        if r.action != self.action || r.id != self.id || (r.x, r.y) != (self.x, self.y) {
            return false;
        }
        match self.action.as_str() {
            "write" => r.observed == hash(text),
            "invoke" => r.observed == "changed",
            "toggle" => matches!(
                (self.state.as_str(), r.observed.as_str()),
                ("on", "off") | ("off", "on")
            ),
            "select" if self.role == "TabItem" && w.image.eq_ignore_ascii_case("notepad++.exe") => {
                r.observed == "native-selected"
            }
            "select" => r.observed == "selected",
            "expand" => r.observed == "expanded",
            "collapse" => r.observed == "collapsed",
            _ => false,
        }
    }
}

fn decode<T: DeserializeOwned>(out: &[u8]) -> Result<T> {
    if out.len() > LIMIT {
        return Err(INVALID.into());
    }
    let line = out
        .strip_suffix(b"\r\n")
        .or_else(|| out.strip_suffix(b"\n"))
        .unwrap_or(out);
    if line.contains(&b'\n') || line.contains(&b'\r') {
        return Err(INVALID.into());
    }
    serde_json::from_slice(line).map_err(|_| INVALID.into())
}
fn exchange<T: DeserializeOwned>(
    verb: &str,
    d: &Display,
    input: String,
    stop: &AtomicBool,
) -> Result<T> {
    exchange_scoped(verb, d, input, stop, 1)
}
fn exchange_scoped<T: DeserializeOwned>(
    verb: &str,
    d: &Display,
    input: String,
    stop: &AtomicBool,
    workers: usize,
) -> Result<T> {
    let input = Zeroizing::new(input);
    if stop.load(Ordering::SeqCst) {
        return Err(STOP.into());
    }
    display::validate_one(d)?;
    let valid_count = if verb == "access-observe" {
        (2..=4).contains(&workers)
    } else if matches!(verb,"access-grid-probe"|"access-grid-read"){
        workers==2
    } else {
        workers == 1
    };
    if input.len() > 1024
        || !input.is_ascii()
        || !valid_count
        || !matches!(
            verb,
            "access-list"
                | "access-grid-probe"
                | "access-grid-read"
                | "access-layout-probe"
                | "access-layout-apply"
                | "access-inspect"
                | "access-run"
                | "access-run-mark"
                | "access-selection"
                | "access-capture-check"
                | "access-propose"
                | "access-observe"
        )
    {
        return Err(INVALID.into());
    }
    let path = executable()?;
    let mut cmd = Command::new(&path);
    cmd.current_dir(path.parent().ok_or(INVALID)?).env_clear();
    for name in ["SystemRoot", "WINDIR", "TMP", "TEMP"] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    cmd.args([verb, "--display"]).env(
        "SWARM_APPROVED_DISPLAY",
        serde_json::to_string(d).map_err(|_| INVALID)?,
    );
    let (mut child, mut writer, reader) = Worker::spawn(&mut cmd, workers)?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        let mut output = Vec::new();
        let result = reader
            .take((LIMIT + 1) as u64)
            .read_to_end(&mut output)
            .map(|_| output);
        let _ = tx.send(result);
    });
    // A single bounded write to an empty local pipe. Keep stdin open for STOP.
    let started = Instant::now();
    // The approved user has ten seconds to activate the selected app after
    // preflight. The native watchdog ends an action after 24.5 seconds.
    let interactive = matches!(verb, "access-run" | "access-run-mark" | "access-selection");
    let limit = Duration::from_secs(if interactive { 26 } else { 15 });
    let outcome = (|| {
        if stop.load(Ordering::SeqCst) {
            return Err(STOP.into());
        }
        child.resume(stop)?;
        writer.write_all(input.as_bytes()).map_err(|_| INVALID)?;
        loop {
            if stop.load(Ordering::SeqCst) || started.elapsed() > limit {
                let _ = writer.write_all(b"STOP\n");
                thread::sleep(Duration::from_millis(70));
                return Err(if stop.load(Ordering::SeqCst) {
                    STOP
                } else {
                    "Windows access timed out."
                }
                .into());
            }
            if let Some(status) = child.try_wait().map_err(|_| INVALID)? {
                if !status.success() {
                    return Err(match status.code() {
                        Some(5) => STOP,
                        Some(10) => "Window unavailable, obscured or focus changed. Check the app.",
                        Some(11 | 12) => STALE,
                        Some(13) => {
                            "Windows could not verify the app signature or access this control."
                        }
                        Some(14) => "Windows did not verify the change.",
                        Some(15) => "Windows access timed out.",
                        Some(16) if matches!(verb,"access-run"|"access-run-mark") => NOT_SENT,
                        Some(17) => "Choose different, resizable windows fully inside the display. Leave them unmaximized and release the mouse. The layout may already match.",
                        Some(18) if matches!(verb,"access-grid-probe"|"access-grid-read") => "Cannot verify this grid. Check its exact accessible label, exposure, read-only values and row numbers.",
                        _ => INVALID,
                    }
                    .into());
                }
                let output = rx
                    .recv_timeout(Duration::from_millis(500))
                    .map_err(|_| INVALID)?
                    .map_err(|_| INVALID)?;
                return decode(&output);
            }
            thread::sleep(Duration::from_millis(12));
        }
    })();
    drop(child);
    outcome
}
fn checked_targets(targets: Vec<Target>) -> Result<Vec<Target>> {
    let mut ids = HashSet::new();
    let mut handles = HashSet::new();
    if targets.len() > 48
        || targets
            .iter()
            .any(|w| !w.valid() || !ids.insert(&w.id) || !handles.insert(&w.hwnd))
    {
        return Err(INVALID.into());
    }
    // Processes, HWNDs and private titles never go to the picker. Withhold
    // indistinguishable choices, including two redacted windows in one app.
    let names: Vec<_> = targets
        .iter()
        .map(|w| {
            (
                w.app.to_ascii_lowercase(),
                w.public("").title.to_lowercase(),
            )
        })
        .collect();
    Ok(targets
        .into_iter()
        .enumerate()
        .filter_map(|(i, w)| {
            let unique = names.iter().filter(|n| **n == names[i]).count() == 1;
            (unique && !sensitive(&w.app)).then_some(w)
        })
        .collect())
}
fn list(d: &Display, stop: &AtomicBool) -> Result<Vec<Target>> {
    checked_targets(exchange("access-list", d, format!("{}\n", d.id), stop)?)
}
fn checked_controls(mut controls: Vec<Item>, d: &Display) -> Result<Vec<Item>> {
    let mut ids = HashSet::new();
    if controls.len() > 64 || controls.iter().any(|c| !c.valid(d) || !ids.insert(&c.id)) {
        return Err(INVALID.into());
    }
    controls.sort_by(|a, b| (a.y, a.x, &a.id).cmp(&(b.y, b.x, &b.id)));
    Ok(controls)
}
fn inspect(d: &Display, w: &Target, stop: &AtomicBool) -> Result<Vec<Item>> {
    checked_controls(
        exchange("access-inspect", d, format!("{}\n{}\n", w.id, d.id), stop)?,
        d,
    )
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct CapturePin {
    id: String,
}

pub(super) fn capture_check(d: &Display, id: &str, stop: &AtomicBool) -> Result<()> {
    if !digest(id) {
        return Err(STALE.into());
    }
    let pin: CapturePin = exchange("access-capture-check", d, format!("{id}\n{}\n", d.id), stop)?;
    if pin.id != id {
        return Err(STALE.into());
    }
    Ok(())
}

struct Audit {
    dir: PathBuf,
    plan: String,
    policy: String,
    chain: Chain,
    previous: String,
}
impl Audit {
    fn new(base: &Path, run: &str, manifest: &[u8]) -> Result<Self> {
        directory(base)?;
        let key = identity(base)?;
        let dir = base.join(format!("access-{run}"));
        fs::create_dir(&dir).map_err(|_| "Cannot create local Windows receipt folder.")?;
        directory(&dir)?;
        create(&dir.join("plan.json"), manifest)?;
        let chain = Chain::new(
            &dir.join("receipts.jsonl"),
            run,
            &hash(rand::random::<[u8; 32]>()),
            key,
        )?;
        let policy = hash(bytes(&(
            "windows.uia.v1",
            option_env!("SWARM_HOST_SHA256"),
            "one-display",
            "no-input-injection",
            "no-retry",
        ))?);
        Ok(Self {
            dir,
            policy,
            chain,
            plan: hash(manifest),
            previous: hash("windows.uia.initial"),
        })
    }
    fn step(&mut self, tool: &str, status: &str, next: String) -> Result<()> {
        self.chain.record(
            &self.plan,
            &self.policy,
            &self.previous,
            &next,
            tool,
            status,
            "none",
        )?;
        self.previous = next;
        Ok(())
    }
    fn finish(self) -> Result<Anchor> {
        let anchor = self.chain.anchor.clone();
        drop(self.chain);
        directory(&self.dir)?;
        if hash(read_output(&self.dir.join("plan.json"), 65536)?) != self.plan {
            return Err(INVALID.into());
        }
        verify(
            &read_output(&self.dir.join("receipts.jsonl"), 65536)?,
            &anchor,
        )?;
        create(&self.dir.join("anchor.json"), &bytes(&anchor)?)?;
        Ok(anchor)
    }
}
fn read_receipt<T: Serialize>(
    app: &tauri::AppHandle,
    op: &str,
    d: &Display,
    target: &str,
    read: impl FnOnce() -> Result<T>,
) -> Result<(T, Anchor)> {
    let run = token();
    let manifest = bytes(&("windows.uia.read.v1", &run, op, d, target))?;
    let mut audit = Audit::new(&root(app)?, &run, &manifest)?;
    audit.step(op, "prepared", hash(&manifest))?;
    let result = read();
    match &result {
        Ok(data) => audit.step(op, "observed", hash(bytes(data)?))?,
        Err(_) => audit.step(op, "failed", hash("observation unavailable"))?,
    };
    let anchor = audit.finish()?;
    Ok((result?, anchor))
}

impl Catalog {
    fn target(&self, id: &str) -> Result<&Target> {
        self.lifetime.check()?;
        self.targets
            .iter()
            .find(|(v, _)| v == id)
            .map(|(_, w)| w)
            .ok_or(STALE.into())
    }
    fn current(&self, inventory: &[Display]) -> Result<()> {
        self.lifetime.check()?;
        if self.inventory != inventory || self.inventory != displays()? {
            return Err(STALE.into());
        }
        Ok(())
    }
}
impl Snapshot {
    fn find(&self, id: &str) -> Result<&Item> {
        self.lifetime.check()?;
        self.controls
            .iter()
            .find(|(v, _)| v == id)
            .map(|(_, c)| c)
            .ok_or(STALE.into())
    }
}
impl Plan {
    fn expires(&self, cat: &Catalog, s: &Snapshot) -> u64 {
        self.lifetime
            .expires
            .min(s.lifetime.expires)
            .min(cat.lifetime.expires)
    }
    fn manifest(&self, cat: &Catalog, s: &Snapshot) -> Result<Vec<u8>> {
        self.lifetime.check()?;
        let w = cat.target(&s.window_id)?;
        let c = s.find(&self.control_id)?;
        if c.action == "observe" {
            return Err("The selected control is read only.".into());
        }
        if w.runtime_host() {
            return Err("Hosted programs support read-only inspection.".into());
        }
        if !w.valid() || !c.valid(&cat.display) {
            return Err(STALE.into());
        }
        // No cleartext titles, process metadata, note text or labels on disk.
        bytes(&serde_json::json!({
         "schema":"windows.uia.action.v1","run":self.run,"expires_utc_ms":self.expires(cat,s),
         "inventory":hash(bytes(&cat.inventory)?),"display":cat.display,
         "target":hash(bytes(w)?),"control":hash(bytes(c)?),"snapshot":s.pin,
         "action":c.action,"text":hash(self.text.as_str()),"companion":option_env!("SWARM_HOST_SHA256"),
         "marker":self.marker
        }))
    }
    fn confirm(&self, cat: &Catalog, s: &Snapshot, approval: &str) -> Result<Vec<u8>> {
        let manifest = self.manifest(cat, s)?;
        if self.approval != approval || hash(&manifest) != approval {
            return Err(STALE.into());
        }
        Ok(manifest)
    }
}
impl State {
    // Internal selection only. The caller owns capture approval and must
    // recheck this native pin before reading any pixels.
    pub(super) fn capture_selection(
        &self,
        displays: &[Display],
        target: &str,
    ) -> Result<(Display, String, String, u32, isize)> {
        let cat = self.catalog.as_ref().ok_or(STALE)?;
        let window = cat.target(target)?;
        if cat.inventory != displays || !window.valid() {
            return Err(STALE.into());
        }
        let d = display::select(displays, Some(&cat.display))?;
        let hwnd = window.hwnd.parse::<isize>().map_err(|_| STALE)?;
        Ok((d, window.id.clone(), window.app.clone(), window.pid, hwnd))
    }
    fn preview(
        &mut self,
        control: String,
        action: String,
        text: String,
        marker: bool,
    ) -> Result<Preview> {
        self.readers = None;
        self.pending = None;
        let cat = self.catalog.as_ref().ok_or(STALE)?;
        let s = self.snapshot.as_ref().ok_or(STALE)?;
        let w = cat.target(&s.window_id)?;
        let c = s.find(&control)?;
        if c.action == "observe" || c.action != action {
            return Err(STALE.into());
        }
        if action == "write" {
            if !allowed_text(&text) {
                return Err("Use one short, non-sensitive line of plain text. Omit links, credentials and long numbers.".into());
            }
        } else if !text.is_empty() {
            return Err("Only write operations accept text.".into());
        }
        let mut plan = Plan {
            marker,
            run: token(),
            control_id: control.clone(),
            text: Zeroizing::new(text.clone()),
            lifetime: Lifetime::new(ACTION_TTL)?,
            approval: String::new(),
        };
        plan.approval = hash(plan.manifest(cat, s)?);
        let preview = Preview {
            marker,
            window: w.public(&s.window_id),
            control: c.public(&control),
            action,
            text,
            approval: plan.approval.clone(),
            expires_utc_ms: plan.expires(cat, s),
        };
        self.pending = Some(plan);
        Ok(preview)
    }
    fn consume(&mut self, approval: &str) -> Result<(Catalog, Snapshot, Plan)> {
        let old = std::mem::take(self);
        let (cat, s, p) = (
            old.catalog.ok_or(STALE)?,
            old.snapshot.ok_or(STALE)?,
            old.pending.ok_or(STALE)?,
        );
        p.confirm(&cat, &s, approval)?;
        Ok((cat, s, p))
    }
}

#[tauri::command]
pub async fn access_list(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    display: Display,
) -> Result<Listing> {
    work(state, move |t, stop| {
        t.access = State::default();
        let d = display::select(&t.displays, Some(&display))?;
        if t.displays != displays()? {
            return Err(STALE.into());
        }
        let (items, anchor) = read_receipt(&app, "access.list", &d, "", || list(&d, stop))?;
        let targets: Vec<_> = items.into_iter().map(|w| (token(), w)).collect();
        let windows = targets.iter().map(|(id, w)| w.public(id)).collect();
        t.access.catalog = Some(Catalog {
            listing: hash(bytes(&anchor)?),
            display: d,
            lifetime: Lifetime::new(READ_TTL)?,
            inventory: t.displays.clone(),
            targets,
        });
        Ok(Listing { windows, anchor })
    })
    .await
}

#[tauri::command]
pub async fn access_inspect(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    target: String,
) -> Result<Inspection> {
    work(state, move |t, stop| {
        t.access.snapshot = None;
        t.access.pending = None;
        t.access.readers = None;
        let cat = t.access.catalog.as_ref().ok_or(STALE)?;
        let w = cat.target(&target)?;
        cat.current(&t.displays)?;
        let (items, anchor) = read_receipt(
            &app,
            "access.inspect",
            &cat.display,
            &hash(bytes(w)?),
            || inspect(&cat.display, w, stop),
        )?;
        let pin = hash(bytes(&items)?);
        let window = w.public(&target);
        let entries: Vec<_> = items.into_iter().map(|c| (token(), c)).collect();
        let controls = entries.iter().map(|(id, c)| c.public(id)).collect();
        t.access.snapshot = Some(Snapshot {
            lifetime: Lifetime::new(READ_TTL)?,
            window_id: target,
            controls: entries,
            pin,
        });
        Ok(Inspection {
            window,
            controls,
            anchor,
        })
    })
    .await
}

#[tauri::command]
pub async fn access_propose(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    target: String,
    label: String,
) -> Result<Proposal> {
    work(state, move |t, stop| {
        t.access.pending = None;
        t.access.readers = None;
        let result = candidate::propose(&app, &t.access, &t.displays, &target, &label, stop);
        if result.is_err() {
            t.access.snapshot = None;
        }
        result
    })
    .await
}

#[tauri::command]
pub async fn access_preview(
    state: tauri::State<'_, Session>,
    control: String,
    action: String,
    text: String,
    marker: Option<bool>,
) -> Result<Preview> {
    work(state, move |t, _| {
        t.access
            .preview(control, action, text, marker.unwrap_or(false))
    })
    .await
}

fn prompt(d: &Display, w: &Target, c: &Item, text: &str, marker: bool) -> String {
    let window = w.public("");
    let name = if window.title.is_empty() {
        "Title withheld"
    } else {
        &window.title
    };
    let mut extra = if c.action == "write" {
        format!("\nExact text\n“{text}”\n")
    } else {
        String::new()
    };
    if marker {
        extra.push_str("\nBriefly mark the verified control if visible. Record the marker result and any painted coordinates locally.\n");
    }
    format!(
        "Allow one UI Automation action on {}?\n\nApp  {}\nWindow  {}\n\
         Control  {} · {}\nCurrent state  {}\nAction  {}\nScreen position  {}, {}\n{}\n\
         After Yes, switch to this window within 10 seconds using Alt+Tab or its title bar.\n\
         If already active, the action can start immediately. Keep the window active until done.\n\
         Press Esc to stop. No automatic undo or retry.",
        d.id, w.image, name, c.label, c.role, c.state, c.action, c.x, c.y, extra
    )
}
fn input(d: &Display, w: &Target, c: &Item, text: &str) -> String {
    let data = if c.action == "write" {
        STANDARD.encode(text)
    } else {
        "-".into()
    };
    format!("{}\n{}\n{}\n{}\n{}\n", w.id, c.id, c.action, data, d.id)
}
fn checked_pin(expected: &str, current: &[Item], selected: &Item) -> Result<()> {
    if !current.contains(selected) || hash(bytes(&current)?) != expected {
        return Err(STALE.into());
    }
    Ok(())
}
fn complete(
    mut audit: Audit,
    c: &Item,
    text: &str,
    result: Result<Observation>,
    w: &Target,
    requested: bool,
) -> Result<Outcome> {
    let mut marker = None;
    let (status, message) = match result {
        Ok(mut obs)
            if c.accepts(&obs, text, w)
                && obs.marker.is_some() == requested
                && obs.marker.as_ref().is_none_or(|m| m.valid(c)) =>
        {
            marker = obs.marker.take();
            if let Some(m) = &marker {
                let data = bytes(m)?;
                let path = audit.dir.join("marker.json");
                directory(&audit.dir)?;
                create(&path, &data)?;
                if read_output(&path, 1024)? != data {
                    return Err(INVALID.into());
                }
                audit.step(
                    &format!("access.marker.{}", m.state),
                    "observed",
                    hash(data),
                )?;
            }
            audit.step("access.readback", "verified", hash(bytes(&obs)?))?;
            let note = if c.action == "invoke" {
                "Windows reported a change in the selected view."
            } else if c.action == "write" {
                "The selected field returned the exact text."
            } else if obs.observed == "native-selected" {
                "Notepad++ and Windows both confirmed the selected tab."
            } else if c.action == "select" {
                "Windows confirmed the requested selection."
            } else {
                "Windows returned the requested control state."
            };
            ("verified", note)
        }
        Err(ref msg) if msg == NOT_SENT => {
            audit.step("access.blocked", "blocked", hash(NOT_SENT))?;
            ("failed", NOT_SENT)
        }
        _ => {
            audit.step(
                "access.unknown",
                "failed",
                hash("unverified after dispatch"),
            )?;
            (
                "unknown",
                "The action may have taken effect. Check the app before trying again.",
            )
        }
    };
    Ok(Outcome {
        marker,
        anchor: audit.finish()?,
        status,
        message: message.into(),
    })
}
#[tauri::command]
pub async fn access_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    approval: String,
) -> Result<Outcome> {
    work(state, move |t, stop| perform(&app, t, stop, &approval)).await
}
fn perform(
    app: &tauri::AppHandle,
    t: &mut crate::Task,
    stop: &AtomicBool,
    approval: &str,
) -> Result<Outcome> {
    let (cat, s, p) = t.access.consume(approval)?;
    let w = cat.target(&s.window_id)?;
    let c = s.find(&p.control_id)?;
    let d = &cat.display;
    let mut audit = Audit::new(&root(app)?, &p.run, &p.confirm(&cat, &s, approval)?)?;
    audit.step("access.review", "prepared", approval.into())?;
    let focus = super::focus::acquire(stop);
    let preflight = (|| -> Result<()> {
        permissions::approve_leased(
            focus.as_ref().map_err(Clone::clone)?,
            app,
            "Allow one Windows action?",
            &prompt(d, w, c, &p.text, p.marker),
            stop,
        )?;
        p.confirm(&cat, &s, approval)?;
        cat.current(&t.displays)?;
        if !list(d, stop)?.contains(w) {
            return Err(STALE.into());
        }
        let current = inspect(d, w, stop)?;
        checked_pin(&s.pin, &current, c)?;
        audit.step("access.preflight", "verified", s.pin.clone())?;
        audit.step(&format!("access.{}", c.action), "prepared", hash(bytes(c)?))?;
        p.confirm(&cat, &s, approval)?;
        if stop.load(Ordering::SeqCst) {
            return Err(STOP.into());
        }
        Ok(())
    })();
    if let Err(message) = preflight {
        let status = if stop.load(Ordering::SeqCst) || message == STOP {
            "stopped"
        } else {
            "failed"
        };
        audit.step("access.blocked", "blocked", hash(&message))?;
        return Ok(Outcome {
            marker: None,
            anchor: audit.finish()?,
            status,
            message,
        });
    }
    let verb = if p.marker {
        "access-run-mark"
    } else {
        "access-run"
    };
    let result = exchange(verb, d, input(d, w, c, &p.text), stop);
    const UNVERIFIED:&str="The action may have completed, but the receipt could not be verified. Check the app before trying again.";
    let outcome = complete(audit, c, &p.text, result, w, p.marker).map_err(|_| UNVERIFIED)?;
    if outcome.status == "verified" && !stop.load(Ordering::SeqCst) {
        t.handoffs
            .control(&w.app, &c.role, &c.label, &c.action, &outcome.anchor);
    }
    Ok(outcome)
}

#[cfg(test)]
mod tests {
    use super::*;
    fn display() -> Display {
        serde_json::from_str(r#"{"id":"\\\\.\\DISPLAY1","x":-1440,"y":-180,"width":1440,"height":900,"primary":true,"dpi":120}"#).unwrap()
    }
    fn target() -> Target {
        Target {
            id: hash("app"),
            app: "Charts".into(),
            image: "Charts.exe".into(),
            pid: 24,
            hwnd: "315".into(),
            started: "123456".into(),
            title: "Samples".into(),
        }
    }
    #[test]
    fn plus_signs_are_limited_to_the_exact_editor_image() {
        let mut t = target();
        t.app = "Notepad++".into();
        t.image = "notepad++.EXE".into();
        assert!(t.valid());
        t.image = "other.exe".into();
        assert!(!t.valid());
        for name in [
            "notepad+",
            "notepad+++",
            "notepad++.exe",
            "notePAD ++",
            "notepad＋＋",
            "node++",
            "other++",
        ] {
            t.app = name.into();
            t.image = format!("{name}.exe");
            assert!(!t.valid());
        }
    }
    fn item(action: &str, role: &str, state: &str, label: &str) -> Item {
        Item {
            id: hash(label),
            role: role.into(),
            label: label.into(),
            state: state.into(),
            action: action.into(),
            x: -1000,
            y: 225,
        }
    }
    fn note() -> Item {
        item("write", "Edit", "empty", "Note")
    }
    fn observed(c: &Item, observed: &str) -> Observation {
        Observation {
            marker: None,
            id: c.id.clone(),
            action: c.action.clone(),
            observed: observed.into(),
            x: c.x,
            y: c.y,
        }
    }
    fn fixture() -> State {
        State {
            catalog: Some(Catalog {
                listing: hash("listing"),
                display: display(),
                inventory: vec![display()],
                lifetime: Lifetime::new(READ_TTL).unwrap(),
                targets: vec![("window".into(), target())],
            }),
            snapshot: Some(Snapshot {
                lifetime: Lifetime::new(READ_TTL).unwrap(),
                window_id: "window".into(),
                controls: vec![("control".into(), note())],
                pin: hash(bytes(&vec![note()]).unwrap()),
            }),
            pending: None,
            readers: None,
            grid: None,
        }
    }
    fn draft(s: &mut State) -> Preview {
        s.preview(
            "control".into(),
            "write".into(),
            "Three small notes".into(),
            false,
        )
        .unwrap()
    }
    #[test]
    fn interpreter_signature_cannot_authorize_a_write() {
        for app in [
            "Dotnet",
            "pythonw3.11",
            "nodejs",
            "AutoHotkeyU64",
            "rundll32",
            "javaws",
            "php-cgi",
            "mono-sgen",
        ] {
            let mut s = fixture();
            let w = &mut s.catalog.as_mut().unwrap().targets[0].1;
            w.app = app.into();
            w.image = format!("{app}.exe");
            assert!(w.valid() && w.runtime_host());
            assert!(s
                .preview("control".into(), "write".into(), "Draft".into(), false)
                .is_err());
            assert!(s.pending.is_none());
        }
    }
    #[test]
    fn strict_single_message_and_opaque_ids() {
        let w = target();
        let mut wire = bytes(&w).unwrap();
        wire.extend(b"\r\n");
        assert!(decode::<Target>(&wire).unwrap() == w);
        wire.extend(b"{}\n");
        assert!(decode::<Target>(&wire).is_err());
        assert!(decode::<Target>(&vec![0; LIMIT + 1]).is_err());
        let mut value = serde_json::to_value(&w).unwrap();
        value["extra"] = true.into();
        assert!(decode::<Target>(&bytes(&value).unwrap()).is_err());
        assert!(decode::<Observation>(
            br#"{"id":"duplicate","id":"two","action":"write","x":3,"y":1,"observed":"fake"}"#
        )
        .is_err());
        let public = serde_json::to_value(w.public("ref")).unwrap();
        assert_eq!(
            public,
            serde_json::json!({"id":"ref","app":"Charts","title":"Samples"})
        );
        let mut w = w;
        for private in [
            "Login required",
            "C:\\personal.txt",
            "me@example.com",
            "Bearer example",
            "hello\u{202e}",
            "my API key",
            "123456",
        ] {
            w.title = private.into();
            assert!(w.public("ref").title.is_empty());
        }
    }
    #[test]
    fn capture_pin_is_private_bounded_and_session_scoped() {
        let mut s = fixture();
        let displays = [display()];
        let result = s.capture_selection(&displays, "window").unwrap();
        assert_eq!(result, (display(), target().id, "Charts".into(), 24, 315));
        assert!(s.capture_selection(&[], "window").is_err());
        assert!(s.capture_selection(&displays, &target().id).is_err());
        s.catalog.as_mut().unwrap().targets[0].1.hwnd = u64::MAX.to_string();
        assert!(s.capture_selection(&displays, "window").is_err());
        let mut s = fixture();
        s.catalog.as_mut().unwrap().lifetime.start = Instant::now() - Duration::from_secs(600);
        assert!(s.capture_selection(&displays, "window").is_err());
        assert!(decode::<CapturePin>(br#"{"id":"abc","extra":1}"#).is_err());
        assert!(capture_check(&display(), "invalid\n", &AtomicBool::new(false)).is_err());
        assert!(capture_check(&display(), &target().id, &AtomicBool::new(true)).is_err());
    }
    #[test]
    fn ambiguous_private_windows_are_withheld() {
        let mut a = target();
        a.title = "private document".into();
        let mut b = target();
        b.id = hash("second");
        b.hwnd = "739".into();
        b.title = "Account settings".into();
        assert!(checked_targets(vec![a.clone(), b.clone()])
            .unwrap()
            .is_empty());
        b.title = "Project".into();
        assert_eq!(checked_targets(vec![a, b]).unwrap().len(), 2);
    }
    #[test]
    fn invalid_identity_or_duplicate_handles_block_catalog() {
        assert!(checked_targets(vec![target()]).is_ok());
        let mut other = target();
        other.id = hash("other");
        assert!(checked_targets(vec![target(), other.clone()]).is_err());
        other.hwnd = "444".into();
        other.id = target().id;
        assert!(checked_targets(vec![target(), other.clone()]).is_err());
        other.image = "fake.exe".into();
        assert!(!other.valid());
        for bad in ["001", "0", "-9", "1\n", "+2", "18446744073709551616"] {
            assert!(!number(bad));
        }
        assert!(!digest(&target().id.to_uppercase()));
    }
    #[test]
    fn affirmative_patterns_and_observed_transitions() {
        for (c, after) in [
            (item("invoke", "Button", "ready", "Zoom in"), "changed"),
            (
                item("select", "TabItem", "unselected", "Properties"),
                "selected",
            ),
            (
                item("select", "RadioButton", "unselected", "DATA"),
                "selected",
            ),
            (
                item("collapse", "TreeItem", "expanded", "Layers"),
                "collapsed",
            ),
            (
                item("expand", "Group", "collapsed", "Navigation"),
                "expanded",
            ),
            (item("toggle", "CheckBox", "off", "Show Gridlines"), "on"),
            (item("toggle", "CheckBox", "on", "Show ruler"), "off"),
        ] {
            assert!(c.valid(&display()));
            assert!(c.accepts(&observed(&c, after), "", &target()));
            assert!(!c.accepts(&observed(&c, &c.state), "", &target()));
            assert!(input(&display(), &target(), &c, "").contains("\n-\n"));
        }
        for c in [
            item("invoke", "Button", "ready", "Send"),
            item("invoke", "Button", "ready", "Zoom in\n"),
            item("invoke", "Button", "ready", "Delete"),
            item("write", "Edit", "empty", "Password"),
            item("write", "Edit", "filled", "Note"),
            item("select", "TabItem", "unselected", "Layers"),
            item("select", "Button", "unselected", "Details"),
            item("toggle", "CheckBox", "unknown", "Grid"),
        ] {
            assert!(!c.valid(&display()));
        }
    }
    #[test]
    fn detect_other_window_control_or_coordinate() {
        let c = note();
        let exact = hash("Testing");
        let mut r = observed(&c, &exact);
        assert!(c.accepts(&r, "Testing", &target()));
        assert!(!c.accepts(&r, "testing", &target()));
        r.id = hash("another control");
        assert!(!c.accepts(&r, "Testing", &target()));
        r.id = c.id.clone();
        r.x += 1;
        assert!(!c.accepts(&r, "Testing", &target()));
        r.x = c.x;
        r.action = "invoke".into();
        assert!(!c.accepts(&r, "Testing", &target()));
    }
    #[test]
    fn native_wire_is_single_line_base64_and_no_hidden_instruction() {
        let s = "Résumé 2.5, draft text.";
        let lines = input(&display(), &target(), &note(), s);
        let parts: Vec<_> = lines.lines().collect();
        assert_eq!(parts.len(), 5);
        assert_eq!(parts[0], target().id);
        assert_eq!(parts[1], note().id);
        assert_eq!(parts[2], "write");
        assert_eq!(STANDARD.decode(parts[3]).unwrap(), s.as_bytes());
        assert_eq!(parts[4], display().id);
        let dialog = prompt(&display(), &target(), &note(), s, false);
        for field in [
            "Charts.exe",
            "Note",
            "Samples",
            "empty",
            "write",
            s,
            "-1000, 225",
            "10 seconds",
            "Alt+Tab",
            "Esc",
        ] {
            assert!(dialog.contains(field))
        }
    }
    #[test]
    fn validate_plain_notes_before_preview() {
        for good in [
            "Résumé 2.5, draft text.",
            "测试",
            "Room 425",
            "Two more lines - later.",
        ] {
            assert!(allowed_text(good))
        }
        for bad in [
            "",
            "  no",
            "no ",
            "-option",
            ".exe",
            "123456",
            "１２３４５６",
            "safe\nSTOP",
            "safe\0",
            "a\u{202e}b",
            "script",
            "sk-example",
            "PIN 555",
            "Bearer test",
            "x.example",
            "https://example",
            "a@b.c",
            "api key",
            "send a letter",
            "publish",
            "cmd.exe",
            "select * from",
            "<b>",
            "🔐",
        ] {
            assert!(!allowed_text(bad), "accepted {bad}");
        }
        let max = "x ".repeat(255) + "ab";
        assert!(allowed_text(&max));
        assert!(!allowed_text(&(max + "c")));
    }
    #[test]
    fn full_snapshot_and_display_match() {
        let second = item("toggle", "CheckBox", "on", "Show ruler");
        let approved = checked_controls(vec![note(), second.clone()], &display()).unwrap();
        let pin = hash(bytes(&approved).unwrap());
        checked_pin(
            &pin,
            &checked_controls(vec![second.clone(), note()], &display()).unwrap(),
            &note(),
        )
        .unwrap();
        assert!(checked_pin(&pin, &[note()], &note()).is_err());
        let mut moved = second;
        moved.x += 1;
        assert!(checked_pin(&pin, &[note(), moved], &note()).is_err());
        assert!(checked_controls(vec![note(), note()], &display()).is_err());
        let mut outside = note();
        outside.x = 0;
        assert!(checked_controls(vec![outside], &display()).is_err());
    }
    #[test]
    fn preview_scope_one_use_and_no_text_retained_in_manifest() {
        let mut s = fixture();
        let preview = draft(&mut s);
        let (cat, snapshot, p) = s.consume(&preview.approval).unwrap();
        let manifest = p.confirm(&cat, &snapshot, &preview.approval).unwrap();
        let plain = String::from_utf8(manifest).unwrap();
        for token in ["Samples", "Charts", "Note", "Three small notes"] {
            assert!(!plain.contains(token))
        }
        assert!(s.consume(&preview.approval).is_err());
        let mut s = fixture();
        let a = draft(&mut s);
        let b = draft(&mut s);
        assert_ne!(a.approval, b.approval);
        assert!(s.consume(&a.approval).is_err());
        assert!(s.consume(&b.approval).is_err());
    }
    #[test]
    fn signed_expiry_matches_the_shortest_selection_deadline() {
        let mut s = fixture();
        s.catalog.as_mut().unwrap().lifetime = Lifetime::new(20_000).unwrap();
        let preview = draft(&mut s);
        let (cat, snapshot, p) = s.consume(&preview.approval).unwrap();
        let manifest = p.confirm(&cat, &snapshot, &preview.approval).unwrap();
        let json: serde_json::Value = serde_json::from_slice(&manifest).unwrap();
        assert_eq!(preview.expires_utc_ms, cat.lifetime.expires);
        assert_eq!(json["expires_utc_ms"], preview.expires_utc_ms);
    }
    #[test]
    fn expired_or_modified_permissions_refused() {
        for mutate in 0..7 {
            let mut s = fixture();
            let a = draft(&mut s);
            let old = Instant::now() - Duration::from_secs(600);
            match mutate {
                0 => s.pending.as_mut().unwrap().lifetime.start = old,
                1 => s.catalog.as_mut().unwrap().lifetime.start = old,
                2 => s.snapshot.as_mut().unwrap().lifetime.start = old,
                3 => s.pending.as_mut().unwrap().text.push_str(" extra"),
                4 => s.catalog.as_mut().unwrap().targets[0].1.pid += 1,
                5 => s.snapshot.as_mut().unwrap().controls[0].1.x += 1,
                _ => s.snapshot.as_mut().unwrap().pin = hash("another screen"),
            }
            assert!(s.consume(&a.approval).is_err());
        }
    }
    #[test]
    fn bad_scope_invalidates_previous_preview() {
        let mut s = fixture();
        for (id, action, text) in [
            ("control", "invoke", ""),
            ("control", "write", ""),
            ("control", "write", "x\nSTOP"),
            ("other", "write", "Good"),
        ] {
            let _ = draft(&mut s);
            assert!(s
                .preview(id.into(), action.into(), text.into(), false)
                .is_err());
            assert!(s.pending.is_none());
        }
        s.snapshot.as_mut().unwrap().controls[0].1 = item("invoke", "Button", "ready", "Zoom out");
        assert!(s
            .preview("control".into(), "invoke".into(), "text".into(), false)
            .is_err());
    }
    #[test]
    fn active_selection_is_visible_but_never_authorizes_an_action() {
        for role in ["TabItem", "RadioButton"] {
            let mut s = fixture();
            let active = item("observe", role, "selected", "Overview");
            assert!(active.valid(&display()));
            assert!(active.public("control").actions.is_empty());
            assert!(!item("observe", role, "unselected", "Overview").valid(&display()));
            assert!(!item("select", role, "selected", "Overview").valid(&display()));
            assert!(!item("observe", role, "selected", "Publish").valid(&display()));
            s.snapshot.as_mut().unwrap().controls[0].1 = active;
            for verb in ["observe", "select", "invoke"] {
                assert!(s
                    .preview("control".into(), verb.into(), String::new(), false)
                    .is_err());
                assert!(s.pending.is_none());
            }
        }
    }
    #[test]
    fn editor_tab_requires_both_accessibility_and_native_selection() {
        let mut editor = target();
        editor.app = "Notepad++".into();
        editor.image = "notepad++.EXE".into();
        let c = item("select", "TabItem", "unselected", "Overview");
        let native = observed(&c, "native-selected");
        let generic = observed(&c, "selected");
        assert!(c.accepts(&native, "", &editor));
        assert!(!c.accepts(&generic, "", &editor));
        assert!(c.accepts(&generic, "", &target()));
        assert!(!c.accepts(&native, "", &target()));
    }
    #[test]
    fn markers_are_optional_and_bound_to_the_approved_action() {
        let mut s = fixture();
        let off = draft(&mut s);
        assert!(!off.marker);
        s.pending.as_mut().unwrap().marker = true;
        assert!(s.consume(&off.approval).is_err());
        let mut s = fixture();
        let marked = s
            .preview("control".into(), "write".into(), "Draft".into(), true)
            .unwrap();
        let (_, _, plan) = s.consume(&marked.approval).unwrap();
        assert!(marked.marker && plan.marker);
        assert!(
            prompt(&display(), &target(), &note(), "Draft", true).contains("painted coordinates")
        );
        assert!(
            !prompt(&display(), &target(), &note(), "Draft", false).contains("painted coordinates")
        );
        let mut m = Marker {
            state: "painted".into(),
            elapsed_ms: 383,
            x: Some(-1000),
            y: Some(225),
        };
        assert!(m.valid(&note()));
        m.x = Some(-999);
        assert!(!m.valid(&note()));
        m.x = Some(-1000);
        m.elapsed_ms = 13;
        assert!(!m.valid(&note()));
        m.state = "interrupted".into();
        assert!(m.valid(&note()));
        m.elapsed_ms = 24501;
        assert!(!m.valid(&note()));
        m.elapsed_ms = 0;
        m.state = "covered".into();
        assert!(!m.valid(&note()));
        m.x = None;
        m.y = None;
        assert!(m.valid(&note()));
        m.state = "clicked".into();
        assert!(!m.valid(&note()));
    }
    #[test]
    fn marker_evidence_does_not_replace_control_readback() {
        let dir = std::env::temp_dir().join(format!("access-marker-{}", token()));
        fs::create_dir(&dir).unwrap();
        for (requested, reported, expected) in [
            (true, Some("painted"), true),
            (true, Some("covered"), true),
            (true, Some("unknown"), false),
            (false, Some("painted"), false),
            (true, None, false),
        ] {
            let mut audit = Audit::new(&dir, &token(), b"{}").unwrap();
            let folder = audit.dir.clone();
            audit
                .step("test.synthetic", "prepared", hash("test"))
                .unwrap();
            let mut data = observed(&note(), &hash("match"));
            data.marker = reported.map(|state| {
                if state == "painted" {
                    Marker {
                        state: state.into(),
                        elapsed_ms: 381,
                        x: Some(-1000),
                        y: Some(225),
                    }
                } else {
                    Marker {
                        state: state.into(),
                        elapsed_ms: 0,
                        x: None,
                        y: None,
                    }
                }
            });
            let o = complete(audit, &note(), "match", Ok(data), &target(), requested).unwrap();
            let data = fs::read(folder.join("receipts.jsonl")).unwrap();
            let chain = verify(&data, &o.anchor).unwrap();
            assert_eq!(o.status == "verified", expected);
            let record = folder.join("marker.json");
            assert_eq!(record.exists(), expected);
            if expected {
                assert_eq!(chain[1].post_state_hash, hash(fs::read(record).unwrap()));
                assert_eq!(chain.last().unwrap().tool_invocations[0], "access.readback");
                assert_eq!(o.marker.unwrap().state, reported.unwrap());
            }
        }
        fs::remove_dir_all(dir).unwrap();
    }
    #[test]
    fn signed_terminal_status_distinguishes_uncertain_effects() {
        let dir = std::env::temp_dir().join(format!("access-fixture-{}", token()));
        fs::create_dir(&dir).unwrap();
        for (result, status, receipt) in [
            (Err(STOP.into()), "unknown", "failed"),
            (Err(NOT_SENT.into()), "failed", "blocked"),
            (
                Ok(observed(&note(), &hash("different"))),
                "unknown",
                "failed",
            ),
            (
                Ok(observed(&note(), &hash("match"))),
                "verified",
                "verified",
            ),
        ] {
            let run = token();
            let mut audit = Audit::new(&dir, &run, b"{}").unwrap();
            let folder = audit.dir.clone();
            audit
                .step("test.synthetic", "prepared", hash("test"))
                .unwrap();
            let o = complete(audit, &note(), "match", result, &target(), false).unwrap();
            assert_eq!(o.status, status);
            let data = fs::read(folder.join("receipts.jsonl")).unwrap();
            let chain = verify(&data, &o.anchor).unwrap();
            assert_eq!(chain[1].status, receipt);
            assert_eq!(chain[0].post_state_hash, chain[1].pre_state_hash);
            assert!(verify(&data[1..], &o.anchor).is_err());
        }
        fs::remove_dir_all(&dir).unwrap();
    }
}
