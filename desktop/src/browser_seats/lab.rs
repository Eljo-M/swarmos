// SPDX-License-Identifier: MIT
//! Test an operator-reviewed, three-file web project. No desktop process opens
//! the source as a URL or runs a command from the project. A repair can consume
//! a prior failed test only through its session pin and the exact original tests.
use super::*;
use std::{collections::HashMap, path::PathBuf};
mod appearance;
mod bindings;
mod generate;
mod journal;
#[cfg(test)]
mod tests;
mod wire;
use wire::View;

const VERSION: &str = "swarmos.lab.test.v1";
const INVALID:&str="Review the three source files and browser checks. Include at least one exact text or value check.";
const CHANGED: &str = "The tested draft or its signed evidence changed. Start a new test.";
const FRESH: &str = "Choose a completed browser test from this chat.";
const SAME:&str="A repair needs new source, the original goal and exactly the same checks. Edit as a new project to change the tests.";
const FILES: [&str; 3] = ["index.html", "style.css", "app.js"];

fn check(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(BAD.into())
    }
}
fn hex_id(id: &str, n: usize) -> bool {
    id.len() == n
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
}
fn safe_text(s: &str) -> bool {
    !s.chars().any(|c| {
        matches!(c,'\0'..='\u{8}'|'\u{b}'..='\u{1f}'|'\u{7f}'|'\u{61c}'|
    '\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')
    })
}
fn valid_goal(s: &str) -> bool {
    s.trim().chars().count() >= 3
        && s.chars().count() <= 1200
        && safe_text(s)
        && !crate::online::sensitive(s)
}
fn target(s: &str) -> bool {
    (1..=64).contains(&s.len())
        && s.as_bytes()[0].is_ascii_alphabetic()
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-'))
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Step {
    op: String,
    id: String,
    text: String,
}

fn steps(list: &[Step]) -> bool {
    (1..=10).contains(&list.len())
        && list
            .iter()
            .any(|s| matches!(s.op.as_str(), "text" | "value"))
        && list.iter().all(|s| {
            matches!(s.op.as_str(), "click" | "text" | "fill" | "value")
                && target(&s.id)
                && s.text.chars().count() <= 256
                && safe_text(&s.text)
                && !crate::online::sensitive(&s.text)
                && (s.op != "click" || s.text.is_empty())
        })
}

#[derive(Clone, Debug, Serialize, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Draft {
    goal: String,
    html: String,
    css: String,
    js: String,
    steps: Vec<Step>,
}
impl Draft {
    fn sources(&self) -> [&str; 3] {
        [&self.html, &self.css, &self.js]
    }
    fn hashes(&self) -> [String; 3] {
        self.sources().map(hash)
    }
    fn validate(&self) -> Result<()> {
        if !valid_goal(&self.goal)
            || !steps(&self.steps)
            || self
                .sources()
                .iter()
                .any(|s| s.trim().is_empty() || s.len() > 49152 || !safe_text(s))
        {
            return Err(INVALID.into());
        }
        if self.sources().iter().any(|s| crate::online::sensitive(s)) {
            return Err("Remove possible credentials from the project.".into());
        }
        Ok(())
    }
    fn payload(&self) -> Result<Vec<u8>> {
        self.validate()?;
        // Never send the project goal or past model conversation to the page.
        let data = bytes(&serde_json::json!({
            "assets":self.sources().map(|s|STANDARD.encode(s)),
            "steps":self.steps, "capture":true
        }))?;
        check(data.len() < 262144)?;
        Ok(data)
    }
}

#[derive(Serialize)]
struct Plan<'a> {
    v: &'static str,
    run: &'a str,
    draft_hash: String,
    assets: [String; 3],
    steps_hash: String,
    parent: Option<&'a Anchor>,
    views: [[u32; 2]; 2],
    policy: String,
    capture: bool,
}
impl<'a> Plan<'a> {
    fn new(run: &'a str, draft: &Draft, parent: Option<&'a Anchor>) -> Result<Self> {
        draft.validate()?;
        Ok(Self {
            v: VERSION,
            run,
            draft_hash: hash(bytes(draft)?),
            assets: draft.hashes(),
            steps_hash: hash(bytes(&draft.steps)?),
            parent,
            views: VIEWS,
            policy: guest::project_policy()?,
            capture: true,
        })
    }
    fn review(&self, n: usize) -> String {
        let context = if self.parent.is_some() {
            "Test a revision against the original checks."
        } else {
            "Test a new project."
        };
        format!("{context}\n\nRun the reviewed index.html, style.css and app.js once in each of two isolated Chrome sessions in SwarmOS-L2. Check the same {n} steps on desktop and mobile.\n\nStore the source, checks, screenshots and signed observations locally as plain data. No model call, host app launch or external browsing. Use only code you have reviewed.\n\nDraft SHA-256\n{}\n\nTest plan SHA-256\n{}\n\nAllow these tests once?",self.draft_hash,hash(bytes(self).expect("plain strings serialize")))
    }
}

#[derive(Clone)]
struct Pin {
    anchor: Anchor,
    parent: Option<Anchor>,
    plan_hash: String,
    passed: bool,
    export_run: Option<String>,
    order: [usize; 2],
    sealed: [String; 2],
}
#[derive(Default)]
pub struct State {
    tests: HashMap<String, Pin>,
    pending: Option<Pending>,
}
impl State {
    fn pin(&self, run: &str) -> Result<&Pin> {
        self.tests
            .get(run)
            .filter(|pin| pin.anchor.run == run && hex_id(run, 32))
            .ok_or_else(|| FRESH.into())
    }
    fn remember(&mut self, pin: Pin) -> Result<()> {
        if self.tests.contains_key(&pin.anchor.run) {
            return Err(CHANGED.into());
        }
        self.tests.insert(pin.anchor.run.clone(), pin);
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Report {
    #[serde(skip_serializing_if = "Option::is_none")]
    replay_version: Option<u8>,
    anchor: Anchor,
    parent: Option<String>,
    plan_hash: String,
    draft_hash: String,
    policy: String,
    passed: bool,
    seats: [View; 2],
    export_run: Option<String>,
}
#[derive(Serialize)]
pub struct Created {
    draft: Draft,
    targets: Vec<bindings::Notice>,
    draft_hash: String,
    model: String,
    anchor: Anchor,
    parent: Option<String>,
}
#[derive(Serialize)]
pub struct Saved {
    anchor: Anchor,
    folder: String,
    files: [&'static str; 3],
}

#[derive(Serialize, Clone)]
struct Progress<'a> {
    request_id: &'a str,
    role: &'a str,
    stage: &'a str,
}
fn emit(app: &tauri::AppHandle, id: &str, stop: &AtomicBool, role: &str, stage: &str) {
    if !stop.load(Ordering::SeqCst) {
        let _ = app.emit(
            "lab-progress",
            Progress {
                request_id: id,
                role,
                stage,
            },
        );
    }
}

struct Prior<'a> {
    pin: &'a Pin,
    draft: Draft,
    seats: [View; 2],
}
fn previous<'a>(
    base: &Path,
    state: &'a State,
    parent: Option<&str>,
    goal: &str,
) -> Result<Option<Prior<'a>>> {
    let Some(id) = parent else { return Ok(None) };
    let pin = state.pin(id)?;
    if pin.passed {
        return Err(SAME.into());
    }
    let (draft, seats) = journal::load(base, pin)?;
    if draft.goal != goal {
        return Err(SAME.into());
    }
    Ok(Some(Prior { pin, draft, seats }))
}
fn check_revision(new: &Draft, prev: Option<&Prior<'_>>) -> Result<()> {
    new.validate()?;
    if let Some(p) = prev {
        if new.goal != p.draft.goal
            || new.steps != p.draft.steps
            || new.hashes() == p.draft.hashes()
        {
            return Err(SAME.into());
        }
    }
    Ok(())
}

#[tauri::command]
pub async fn lab_generate(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    model: String,
    goal: String,
    parent: Option<String>,
    request_id: String,
) -> Result<Created> {
    work(state, move |t, stop| {
        if !valid_goal(&goal) || !hex_id(&request_id, 32) {
            return Err(INVALID.into());
        }
        let source = crate::roles::select(&t.chat, &model)?;
        let base = root(&app)?;
        let prev = previous(&base, &t.lab, parent.as_deref(), &goal)?;
        generate::draft(&base, &source, goal, prev.as_ref(), stop, |role, stage| {
            emit(&app, &request_id, stop, role, stage)
        })
    })
    .await
}

#[derive(Clone, Serialize)]
pub struct Preview {
    run: String,
    plan_hash: String,
    draft_hash: String,
    policy: String,
}
struct Pending {
    preview: Preview,
    id: String,
    since: std::time::Instant,
}
impl Pending {
    fn new(draft: &Draft, parent: Option<&Anchor>, id: String) -> Result<Self> {
        check(hex_id(&id, 32))?;
        let run = token();
        let plan = Plan::new(&run, draft, parent)?;
        let preview = Preview {
            plan_hash: hash(bytes(&plan)?),
            draft_hash: plan.draft_hash,
            policy: plan.policy,
            run,
        };
        Ok(Self {
            id,
            preview,
            since: std::time::Instant::now(),
        })
    }
    fn checked<'a>(&'a self, draft: &Draft, parent: Option<&'a Anchor>) -> Result<Plan<'a>> {
        let plan = Plan::new(&self.preview.run, draft, parent)?;
        if hash(bytes(&plan)?) != self.preview.plan_hash {
            return Err("This project changed. Review the files and tests again.".into());
        }
        Ok(plan)
    }
}
impl State {
    pub(crate) fn cancel(&mut self) {
        self.pending = None;
    }
    fn consume(&mut self, id: &str) -> Result<Pending> {
        self.pending
            .take()
            .filter(|p| p.id == id && p.since.elapsed() < std::time::Duration::from_secs(900))
            .ok_or_else(|| {
                "The project review expired. Review the files and tests again.".to_string()
            })
    }
}

#[tauri::command]
pub async fn lab_preview(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    draft: Draft,
    parent: Option<String>,
    request_id: String,
) -> Result<Preview> {
    work(state, move |t, stop| {
        t.lab.pending = None;
        running(stop)?;
        let base = root(&app)?;
        let prev = previous(&base, &t.lab, parent.as_deref(), &draft.goal)?;
        check_revision(&draft, prev.as_ref())?;
        let pending = Pending::new(&draft, prev.as_ref().map(|p| &p.pin.anchor), request_id)?;
        running(stop)?;
        let preview = pending.preview.clone();
        t.lab.pending = Some(pending);
        Ok(preview)
    })
    .await
}

#[tauri::command]
pub async fn lab_test(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    draft: Draft,
    parent: Option<String>,
    request_id: String,
) -> Result<Report> {
    work(state, move |t, stop| {
        let pending = t.lab.consume(&request_id)?;
        draft.validate()?;
        let base = root(&app)?;
        let previous = previous(&base, &t.lab, parent.as_deref(), &draft.goal)?;
        check_revision(&draft, previous.as_ref())?;
        let prior = previous.as_ref().map(|p| &p.pin.anchor);
        let plan = pending.checked(&draft, prior)?;
        permissions::approve(
            &app,
            "Run this project in isolated Chrome?",
            &plan.review(draft.steps.len()),
            stop,
        )?;
        running(stop)?;
        if let Some(p) = &previous {
            journal::load(&base, p.pin)?;
        }
        let (pin, report) = journal::execute(&base, &draft, &plan, stop, |role, stage| {
            emit(&app, &request_id, stop, role, stage)
        })?;
        running(stop)?;
        t.lab.remember(pin)?;
        Ok(report)
    })
    .await
}

#[tauri::command]
pub async fn lab_replay(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    run: String,
) -> Result<wire::Replay> {
    work(state, move |t, stop| {
        running(stop)?;
        let pin = t.lab.pin(&run)?;
        let result = wire::recording(&root(&app)?, pin)?;
        running(stop)?;
        Ok(result)
    })
    .await
}

#[tauri::command]
pub async fn lab_export(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    run: String,
) -> Result<Saved> {
    work(state, move |t, stop| {
        let base = root(&app)?;
        let pin = t.lab.pin(&run)?;
        if !pin.passed {
            return Err("Pass the approved tests on both screen sizes before saving.".into());
        }
        let saved = journal::save(&base, pin, stop, |detail| {
            permissions::approve(&app, "Save tested project files?", detail, stop)
        })?;
        t.chat
            .exports
            .insert(saved.folder.clone(), base.join(&saved.folder));
        Ok(saved)
    })
    .await
}
