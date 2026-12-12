#![windows_subsystem = "windows"]
#[path = "apps.rs"]
mod app_inventory;
mod audit;
mod browser_seats;
mod chat;
mod checked_plan;
mod code_diff;
mod code_review;
mod compute;
mod dispatch;
mod endpoints;
mod fabrication;
mod gallery;
mod grounding;
mod launch;
mod library;
mod local_search;
mod mcp;
mod model_http;
mod online;
mod parallel_read;
mod permissions;
mod planner;
mod proof;
mod queue;
mod reconcile;
mod research;
mod research_export;
mod roles;
mod router;
mod seats;
mod source_tool;
mod sources;
mod studio;
#[cfg(test)]
mod tests;
mod training;
mod web_reader;
mod windows;
mod work_products;
use audit::{Job, Outcome, Plan, Preview};
use proof::Result;
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicU64, Ordering},
        Arc, Mutex,
    },
};
use tauri::{Emitter, Manager, State};

#[derive(Default)]
struct Task {
    preview_epoch: u64,
    chat: chat::Conversation,
    pending: Option<Plan>,
    active: Option<Job>,
    reports: Option<PathBuf>,
    displays: Vec<windows::Display>,
    desk: dispatch::Workspace,
    lab: browser_seats::lab::State,
    code: code_review::Editor,
    handoffs: queue::handoff::Journal,
    connections: mcp::Catalog,
    access: windows::access::State,
    layout: windows::access::layout::State,
    launch_batch: Option<launch::batch::Plan>,
    training: training::State,
    local_search: local_search::State,
    research: research::Cache,
    research_pending: Option<research_export::Pending>,
    powerpoint: Option<research_export::Done>,
    slide_history: windows::powerpoint::History,
    source_revisions: std::collections::HashSet<u64>,
    gallery_links: std::collections::HashMap<(String, usize), String>,
    gallery_replays: std::collections::HashMap<String, gallery::ReplayPin>,
    notepad_pending: Option<windows::notepad::Plan>,
    office_pending: Option<windows::office::Plan>,
    reconciliation: Option<reconcile::Plan>,
    reconciled: Option<reconcile::Done>,
    project_pending: Option<studio::Plan>,
    projects: std::collections::HashMap<String, studio::Project>,
    windows_runs: std::collections::HashMap<String, proof::Anchor>,
}
#[derive(Clone, Default)]
struct Session {
    task: Arc<Mutex<Task>>,
    stop: Arc<AtomicBool>,
    epoch: Arc<AtomicU64>,
    picks: gallery::Picks,
}
impl Task {
    fn clear_conversation(&mut self) {
        self.handoffs = Default::default();
        self.code = Default::default();
        // Keep saved files on disk. A new conversation must not re-open
        // an earlier Work result for critique, inspection or training.
        self.desk = Default::default();
        self.lab = Default::default();
        self.chat
            .exports
            .retain(|k, _| {
                !["work-", "training-", "lab-", "reconcile-", "slides-"]
                    .iter()
                    .any(|prefix| k.starts_with(prefix))
            });
        self.reconciliation = None;
        self.reconciled = None;
        self.office_pending = None;
        self.notepad_pending = None;
        self.access = Default::default();
        self.layout = Default::default();
        self.launch_batch = None;
        self.training = Default::default();
        self.local_search = Default::default();
        self.research = Default::default();
        self.powerpoint = None;
        self.slide_history = Default::default();
        self.research_pending = None;
        self.source_revisions.clear();
        self.gallery_links.clear();
        self.gallery_replays.clear();
        self.chat.turns.clear();
        self.chat.analysis = None;
    }

    fn revoke_previews(&mut self) {
        self.lab.cancel();
        self.handoffs.revoke_result();
        self.reconciliation = None;
        self.access = Default::default();
        self.layout = Default::default();
        self.launch_batch = None;
        self.training.cancel();
        self.research_pending = None;
        self.office_pending = None;
        self.notepad_pending = None;
        self.project_pending = None;
        self.code.pending = None;
        self.desk.pending = None;
        self.displays.clear();
        self.pending = None;
    }
}
impl Session {
    fn halt(&self) {
        self.epoch.fetch_add(1, Ordering::SeqCst);
        self.stop.store(true, Ordering::SeqCst);
        if let Ok(mut task) = self.task.try_lock() {
            task.revoke_previews()
        }
    }
    fn run<T>(&self, epoch: u64, f: impl FnOnce(&mut Task, &AtomicBool) -> Result<T>) -> Result<T> {
        let mut task = self
            .task
            .try_lock()
            .map_err(|_| "Another operation is still running.")?;
        if self.epoch.load(Ordering::SeqCst) != epoch {
            return Err("Operation stopped before it started.".into());
        }
        if task.preview_epoch != epoch {
            task.revoke_previews();
            task.preview_epoch = epoch;
        }
        self.stop.store(false, Ordering::SeqCst);
        // Escape can cross the spawn boundary or race the reset above.
        if self.epoch.load(Ordering::SeqCst) != epoch {
            self.stop.store(true, Ordering::SeqCst);
            task.revoke_previews();
            return Err("Operation stopped before it started.".into());
        }
        let outcome = f(&mut task, &self.stop);
        if self.stop.load(Ordering::SeqCst) || self.epoch.load(Ordering::SeqCst) != epoch {
            task.revoke_previews();
        }
        outcome
    }
}
async fn work<T: Send + 'static>(
    state: State<'_, Session>,
    f: impl FnOnce(&mut Task, &AtomicBool) -> Result<T> + Send + 'static,
) -> Result<T> {
    let s = state.inner().clone();
    let epoch = s.epoch.load(Ordering::SeqCst);
    tauri::async_runtime::spawn_blocking(move || s.run(epoch, f))
        .await
        .map_err(|_| "Operation interrupted.".to_string())?
}
fn root(app: &tauri::AppHandle) -> Result<PathBuf> {
    let path = app
        .path()
        .app_local_data_dir()
        .map_err(|e| e.to_string())?
        .join("Workspaces");
    fs::create_dir_all(&path).map_err(|e| e.to_string())?;
    audit::directory(&path)?;
    Ok(path)
}
#[tauri::command]
fn halt(state: State<Session>) {
    state.halt()
}
#[tauri::command]
async fn choose(state: State<'_, Session>, sample: bool) -> Result<Option<Preview>> {
    work(state, move |t, stop| {
        if t.active.as_ref().is_some_and(|j| j.state == "partial") {
            return Err("Restore the partial run before starting another.".into());
        }
        let paths = if sample {
            let dir = std::env::temp_dir().join(format!("swarm-example-{}", audit::token()));
            fs::create_dir(&dir).map_err(|e| e.to_string())?;
            let mut files = vec![];
            for (name, body) in [
                ("Brief.md", "Review milestones and update the launch brief."),
                (
                    "Brief copy.md",
                    "Review milestones and update the launch brief.",
                ),
                ("Hours.csv", "Task,Hours\nDesign,3\nBuild,5\n"),
                ("Actions.txt", "Review the release notes."),
            ] {
                let p = dir.join(name);
                proof::create(&p, body.as_bytes())?;
                files.push(p)
            }
            files
        } else {
            let Some(files) = windows::focus::pick(stop, || {
                rfd::FileDialog::new()
                    .set_title("Choose local files to audit")
                    .add_filter(
                        "Local files",
                        &[
                            "txt", "md", "csv", "tsv", "pdf", "xlsx", "docx", "rtf", "pptx",
                            "json", "png", "jpeg", "jpg", "webp",
                        ],
                    )
                    .pick_files()
            })?
            else {
                return Ok(None);
            };
            files
        };
        let plan = audit::inspect(paths, stop)?;
        let preview = plan.preview.clone();
        t.pending = Some(plan);
        t.active = None;
        t.reports = None;
        Ok(Some(preview))
    })
    .await
}
#[tauri::command]
async fn edit(state: State<'_, Session>, selected: Vec<bool>) -> Result<Preview> {
    work(state, move |t, _| {
        let p = t.pending.as_mut().ok_or("Review required")?;
        p.revise(selected)?;
        t.reports = None;
        Ok(p.preview.clone())
    })
    .await
}
#[tauri::command]
async fn organize(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    approval: String,
) -> Result<Outcome> {
    work(state, move |t, stop| {
        let p = t.pending.as_ref().ok_or("Select files first.")?;
        if approval != p.preview.plan_hash {
            return Err("Plan changed. Review it again.".into());
        }
        let dir = root(&app)?;
        let job = Job::start(
            &dir,
            t.pending.take().unwrap(),
            &proof::hash(rand::random::<[u8; 32]>()),
        )?;
        let job = t.active.insert(job);
        job.apply(stop)
    })
    .await
}
#[tauri::command]
async fn restore(state: State<'_, Session>, run: String) -> Result<Outcome> {
    work(state, move |t, _| {
        let j = t.active.as_mut().ok_or("No active workspace.")?;
        if j.plan.preview.run != run {
            return Err("Workspace changed.".into());
        }
        j.undo()
    })
    .await
}
#[tauri::command]
async fn inspect_run(state: State<'_, Session>) -> Result<Option<Outcome>> {
    work(state, move |t, _| {
        t.active.as_ref().map(|j| j.outcome()).transpose()
    })
    .await
}
#[tauri::command]
async fn reports(
    guest: seats::Guest,
    app: tauri::AppHandle,
    state: State<'_, Session>,
    approval: String,
) -> Result<Vec<seats::Report>> {
    work(state, move |t, stop| {
        let p = t
            .pending
            .as_ref()
            .or_else(|| t.active.as_ref().map(|j| &j.plan))
            .ok_or("Choose files first.")?;
        if p.preview.plan_hash != approval {
            return Err("Plan changed.".into());
        }
        let result = seats::pair(&guest, &p.preview, &root(&app)?, stop, |e| {
            let _ = app.emit("seat-frame", e);
        })?;
        t.reports = PathBuf::from(&result[0].file)
            .ancestors()
            .nth(2)
            .map(PathBuf::from);
        Ok(result)
    })
    .await
}
#[tauri::command]
async fn reveal(app: tauri::AppHandle, state: State<'_, Session>, kind: String) -> Result<()> {
    work(state, move |t, stop| {
        let base = root(&app)?;
        let path = match kind.as_str() {
            "files" => t
                .active
                .as_ref()
                .ok_or("No open workspace")?
                .base
                .join("Files"),
            "proof" => t.active.as_ref().ok_or("No open workspace")?.base.clone(),
            "reports" => t.reports.clone().ok_or("No reports yet")?,
            key if key.starts_with("notes-")
                || key.starts_with("windows-")
                || key.starts_with("photos-")
                || key.starts_with("reads-")
                || key.starts_with("browser-")
                || key.starts_with("lab-")
                || key.starts_with("reconcile-")
                || key.starts_with("slides-")
                || key.starts_with("research-")
                || key.starts_with("code-")
                || key.starts_with("training-")
                || key.starts_with("work-") =>
            {
                t.chat
                    .exports
                    .get(key)
                    .cloned()
                    .ok_or("Save a response first.")?
            }
            key if key.starts_with("studio-") || key.starts_with("review-") => {
                let folder = base.join(key);
                if key
                    .strip_prefix("studio-")
                    .is_some_and(|id| t.projects.contains_key(id))
                {
                    folder
                } else {
                    t.chat
                        .exports
                        .get(key)
                        .cloned()
                        .ok_or("No completed project or review.")?
                }
            }
            "all" => base.clone(),
            _ => return Err("Unknown view".into()),
        };
        audit::directory(&path)?;
        if !path.starts_with(&base) {
            return Err("Unknown workspace".into());
        }
        let exe = PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows required")?)
            .join("explorer.exe");
        let _focus = windows::focus::acquire(stop)?;
        std::process::Command::new(exe)
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}
#[tauri::command]
async fn models(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    port: u16,
) -> Result<Vec<String>> {
    work(state, move |_, stop| {
        endpoints::approve_legacy(&app, port, None, stop)?;
        planner::catalog(port)
    })
    .await
}
#[tauri::command]
async fn propose(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    request: String,
    port: u16,
    id: String,
    pick: bool,
) -> Result<planner::Proposal> {
    work(state, move |t, stop| {
        let plan = &t
            .pending
            .as_ref()
            .ok_or("Select files before asking the planner.")?
            .preview;
        if port != 0 && pick {
            return Err("Choose one model source for the selection request.".into());
        }
        let file = if pick {
            Some(
                windows::focus::pick(stop, || {
                    rfd::FileDialog::new()
                        .set_title("Open a trusted local chat model")
                        .add_filter("GGUF", &["gguf"])
                        .pick_file()
                })?
                .ok_or("Model selection canceled.")?,
            )
        } else {
            None
        };
        if port != 0 {
            endpoints::approve_legacy(&app, port, Some(&id), stop)?;
        }
        planner::suggest(plan, &root(&app)?, &request, port, &id, file, stop)
    })
    .await
}
#[tauri::command]
async fn inventory(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    mode: String,
    port: u16,
) -> Result<Vec<library::Model>> {
    work(state, move |t, stop| {
        t.desk.pending = None;
        let items = match mode.as_str() {
            "scan" => library::discover(),
            "file" | "folder" => library::browse(mode == "folder", stop)?,
            "ollama" | "server" => {
                let (kind, target) = if mode == "ollama" {
                    ("ollama", 11434)
                } else {
                    ("openai", port)
                };
                return Ok(endpoints::probe(
                    &app,
                    t,
                    kind,
                    target,
                    zeroize::Zeroizing::new(String::new()),
                    stop,
                )?
                .models);
            }
            _ => return Err("Unknown library".into()),
        };
        if mode == "scan" {
            endpoints::clear()?;
            t.chat.library.retain(|m| online::is_online(&m.provider))
        }
        t.chat.pin(items.clone());
        Ok(items)
    })
    .await
}
#[tauri::command]
async fn profile_csv(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    guest: seats::Guest,
    data: String,
) -> Result<seats::Analysis> {
    work(state, move |t, stop| {
        t.desk.pending = None;
        let result = seats::analyze(&guest, &root(&app)?, &data, stop)?;
        t.chat.analysis = Some(result.clone());
        Ok(result)
    })
    .await
}
#[tauri::command]
async fn converse(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    model: String,
    prompt: String,
    mode: String,
    count: usize,
    discuss_only: Option<bool>,
    routes: Option<roles::Routes>,
    request_id: Option<String>,
) -> Result<router::Reply> {
    work(state, move |t, stop| {
        if count>4 || prompt.trim().is_empty() || prompt.chars().count()>2400 || !matches!(mode.as_str(),"auto"|"swarm"|"desks"|"single"){return Err("Check the message and selected team.".into())}
        let consider=mode=="auto"&&!discuss_only.unwrap_or(false)&&router::candidate(&prompt);
        let max=if mode=="single"{2}else{4+if count==0{4}else{count}}+usize::from(consider);
        let purpose=if consider{
            "Send the current message and any included figures to suggest a tool or team, and contributions from this turn to prepare a reply. A suggestion does not authorize any tool."
        }else{
            "Send the current message, any figures included in it and contributions from this turn to prepare a reply."
        };
        if routes.is_none() {
            permissions::selected(&app,t,&model,purpose,max,stop)?;
        }
        chat::ask(
            &app,
            &root(&app)?,
            &mut t.chat,
            &model,
            &prompt,
            &mode,
            count,
            consider,
            routes,
            request_id.as_deref(),
            stop,
        )
    })
    .await
}
#[tauri::command]
async fn new_thread(state: State<'_, Session>) -> Result<()> {
    work(state, move |t, _| {
        t.clear_conversation();
        Ok(())
    })
    .await
}
#[tauri::command]
async fn save_turn(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    id: String,
) -> Result<proof::Anchor> {
    work(state, move |t, _| {
        chat::save(&root(&app)?, &mut t.chat, &id)
    })
    .await
}
#[tauri::command]
async fn write_desks(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    guest: seats::Guest,
    id: String,
) -> Result<Vec<seats::Report>> {
    work(state, move |t, stop| {
        let turn = t
            .chat
            .turns
            .iter()
            .find(|turn| turn.id == id)
            .ok_or("Choose a recent response.")?;
        let result = seats::drafts(&guest, turn, &root(&app)?, stop, |e| {
            let _ = app.emit("seat-frame", e);
        })?;
        t.reports = PathBuf::from(&result[0].file)
            .ancestors()
            .nth(2)
            .map(PathBuf::from);
        Ok(result)
    })
    .await
}
#[tauri::command]
async fn displays(state: State<'_, Session>) -> Result<Vec<windows::Display>> {
    work(state, |t, _| {
        t.displays.clear();
        t.displays = windows::displays()?;
        Ok(t.displays.clone())
    })
    .await
}
#[tauri::command]
async fn host_action(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    id: Option<String>,
    expr: String,
    project: bool,
    display: Option<windows::Display>,
) -> Result<windows::Completed> {
    work(state, move |t, stop| {
        let turn = match id {
            Some(s) => Some(
                t.chat
                    .turns
                    .iter()
                    .find(|turn| turn.id == s)
                    .ok_or("Select a recent reply")?,
            ),
            None => None,
        };
        let preflight = std::mem::take(&mut t.displays);
        let (done, dir) = windows::run(
            &root(&app)?,
            match turn {
                Some(t) if expr.is_empty() => windows::Input::Chat(t, project),
                None if !project => windows::Input::Calculator(&expr),
                _ => return Err("Choose one Windows workflow.".into()),
            },
            &preflight,
            display.as_ref(),
            stop,
            |event| {
                let _ = app.emit("host-step", event);
            },
        )?;
        if turn.is_none() && !stop.load(Ordering::SeqCst) {
            t.handoffs.calculator(&expr, &done.anchor);
        }
        t.windows_runs
            .insert(done.anchor.run.clone(), done.anchor.clone());
        t.chat.exports.insert(done.folder.clone(), dir);
        Ok(done)
    })
    .await
}
#[tauri::command]
async fn windows_replay(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    run: String,
) -> Result<windows::replay::Replay> {
    work(state, move |t, _| {
        let a = t
            .windows_runs
            .get(&run)
            .ok_or("Choose a Windows run completed in this session.")?;
        windows::replay::load(&root(&app)?.join(format!("windows-{}", a.run)), a)
    })
    .await
}
#[tauri::command]
async fn office_status(state: State<'_, Session>) -> Result<windows::office::Status> {
    work(state, |_, _| windows::office::status()).await
}
#[tauri::command]
async fn office_preview(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    request: windows::office::Request,
) -> Result<windows::office::Preview> {
    work(state, move |t, stop| {
        t.office_pending = None;
        let plan = windows::office::prepare(&root(&app)?, t, request)?;
        if stop.load(Ordering::SeqCst) {
            return Err("Office preview stopped.".into());
        }
        let preview = plan.preview.clone();
        t.office_pending = Some(plan);
        Ok(preview)
    })
    .await
}
#[tauri::command]
async fn office_run(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    approval: String,
) -> Result<windows::Completed> {
    work(state, move |t, stop| {
        let plan = t
            .office_pending
            .take()
            .ok_or("Review the Office plan again.")?;
        let apps = plan.preview.files.clone();
        let (done, path) = windows::office::run(&root(&app)?, t, plan, &approval, stop, |event| {
            let _ = app.emit("office-step", event);
        })?;
        if !stop.load(Ordering::SeqCst) {
            t.handoffs.office(&apps, &done.anchor);
        }
        t.chat.exports.insert(done.folder.clone(), path);
        Ok(done)
    })
    .await
}
#[tauri::command]
async fn studio_preview(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    request: studio::Request,
) -> Result<studio::Preview> {
    work(state, move |t, stop| {
        t.project_pending = None;
        let plan = studio::prepare(&root(&app)?, request)?;
        if stop.load(Ordering::SeqCst) {
            return Err("Preview cancelled.".into());
        }
        let preview = plan.preview.clone();
        t.project_pending = Some(plan);
        Ok(preview)
    })
    .await
}
#[tauri::command]
async fn studio_run(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    approval: String,
) -> Result<studio::Done> {
    work(state, move |t, stop| {
        let plan = t
            .project_pending
            .take()
            .ok_or("Preview the project before approving.")?;
        let (done, project) = studio::run(&root(&app)?, plan, &approval, stop, |step| {
            let _ = app.emit("studio-step", step);
        })?;
        t.projects.insert(done.anchor.run.clone(), project);
        Ok(done)
    })
    .await
}
#[tauri::command]
async fn studio_review(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    run: String,
    display: windows::Display,
) -> Result<windows::Completed> {
    work(state, move |t, stop| {
        let preflight = std::mem::take(&mut t.displays);
        let project = t
            .projects
            .get(&run)
            .ok_or("Choose a project completed in this session.")?;
        let (done, dir) =
            studio::inspect(&root(&app)?, project, &preflight, &display, stop, |event| {
                let _ = app.emit("host-step", event);
            })?;
        t.chat.exports.insert(done.folder.clone(), dir);
        Ok(done)
    })
    .await
}
#[tauri::command]
async fn work_plan(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    goal: String,
    model: String,
    count: usize,
    offers: Option<Vec<mcp::Offer>>,
    split: Option<bool>,
) -> Result<dispatch::Proposal> {
    work(state, move |t, stop| {
        t.desk.pending = None;
        let offers=t.connections.offers(offers.unwrap_or_default())?;
        let mut purpose=String::from("Send your project goal, team size and available built-in operations to propose a work plan.");
        if !offers.is_empty(){
            purpose.push_str(&format!(" Include only these aliases and categories for connected tools. No saved connection details, schemas or arguments are attached. No tool will be called.\n{}",offers.hints()?));
        }
        permissions::selected(&app,t,&model,&purpose,2,stop)?;
        dispatch::propose(
            &root(&app)?,
            &t.chat,
            &goal,
            &model,
            count,
            t.desk.source.is_some(),
            &offers,
            split.unwrap_or(false).then_some(&app),
            stop,
        )
    })
    .await
}
#[tauri::command]
async fn work_clear_source(state: State<'_, Session>) -> Result<()> {
    work(state, |t, _| {
        t.code = Default::default();
        t.desk.pending = None;
        t.desk.source = None;
        Ok(())
    })
    .await
}
#[tauri::command]
async fn work_source(state: State<'_, Session>) -> Result<Option<source_tool::Preview>> {
    work(state, move |t, stop| {
        t.code.pending = None;
        t.desk.pending = None;
        let Some(path) = windows::focus::pick(stop, || {
            rfd::FileDialog::new()
                .set_title("Choose a local UTF-8 source or document · up to 256 KiB")
                .pick_file()
        })?
        else {
            return Ok(None);
        };
        if stop.load(Ordering::SeqCst) {
            return Err("Selection cancelled.".into());
        }
        let plan = source_tool::prepare(path, None)?;
        t.code = Default::default();
        let preview = plan.preview.clone();
        t.desk.source = Some(plan);
        Ok(Some(preview))
    })
    .await
}
#[tauri::command]
async fn work_preview(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    goal: String,
    model: String,
    jobs: Vec<dispatch::Lane>,
    bindings: Option<Vec<mcp::Binding>>,
    find: String,
    replace: String,
    split: Option<bool>,
) -> Result<dispatch::Preview> {
    work(state, move |t, stop| {
        t.desk.pending = None;
        let calls = t.connections.bind(&jobs, bindings.unwrap_or_default())?;
        let mut plan = dispatch::prepare(
            &root(&app)?,
            &t.chat,
            t.desk.source.as_ref(),
            goal,
            &model,
            jobs,
            &find,
            &replace,
            calls,
        )?;
        if split.unwrap_or(false) {
            plan.enable_split(&app)?;
        }
        if stop.load(Ordering::SeqCst) {
            return Err("Preview cancelled.".into());
        }
        let preview = plan.preview.clone();
        t.desk.pending = Some(plan);
        Ok(preview)
    })
    .await
}
#[derive(Clone, serde::Serialize)]
struct WorkStep<'a> {
    plan_hash: &'a str,
    #[serde(flatten)]
    step: dispatch::Step,
}
#[tauri::command]
async fn work_run(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    approval: String,
) -> Result<dispatch::Done> {
    work(state, move |t, stop| {
        let plan = t
            .desk
            .pending
            .take()
            .ok_or("Review the new plan before approving.")?;
        if plan.preview.plan_hash!=approval{return Err("Plan changed. Review again.".into())}
        plan.verify_connections()?;
        mcp::commands::confirm(&app,&plan.calls,&t.connections,&plan.preview.jobs,stop)?;
        if let Some((model,limit))=plan.model_use(){
            permissions::confirm_model(&app,model,"Send the approved project goal and model assignments, including any linked draft or aggregate table.",limit,stop)?;
        }
        let scope = plan.handoff_scope();
        let done = dispatch::run(&root(&app)?, plan, &approval, stop, |event| {
            if !stop.load(Ordering::SeqCst) {
                let _ = app.emit("work-step", WorkStep { plan_hash: &approval, step: event });
            }
        })?;
        if !stop.load(Ordering::SeqCst) {
            t.handoffs.work(scope, &done);
        }
        t.chat.exports.insert(
            format!("work-{}", done.anchor.run),
            PathBuf::from(&done.folder),
        );
        t.desk
            .finished
            .insert(done.anchor.run.clone(), done.clone());
        Ok(done)
    })
    .await
}
#[tauri::command]
async fn work_review(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    run: String,
    display: windows::Display,
) -> Result<windows::Completed> {
    work(state, move |t, stop| {
        let base = root(&app)?;
        let preflight = std::mem::take(&mut t.displays);
        let saved = t
            .desk
            .finished
            .get(&run)
            .ok_or("Choose a finished work plan.")?;
        let targets = saved.review_targets(&base)?;
        let (done, dir) = windows::run(
            &base,
            windows::Input::Outputs(&targets, &saved.anchor),
            &preflight,
            Some(&display),
            stop,
            |event| {
                let _ = app.emit("host-step", event);
            },
        )?;
        t.windows_runs
            .insert(done.anchor.run.clone(), done.anchor.clone());
        t.chat.exports.insert(done.folder.clone(), dir);
        Ok(done)
    })
    .await
}
#[tauri::command]
async fn apps() -> Result<Vec<app_inventory::App>> {
    tauri::async_runtime::spawn_blocking(app_inventory::inventory)
        .await
        .map_err(|_| "Unable to check app availability.".to_string())
}
fn main() {
    tauri::Builder::default()
        .manage(Session::default())
        .invoke_handler(tauri::generate_handler![
            apps,
            code_review::code_preview,
            code_review::code_approve,
            code_review::code_collect,
            code_review::code_status,
            compute::compute_info,
            compute::compute_set,
            launch::launch_list,
            launch::launch_app,
            launch::batch::launch_batch_preview,
            launch::batch::launch_batch_run,
            local_search::local_find,
            local_search::local_reveal,
            research::research_collect,
            parallel_read::parallel_read,
            browser_seats::browser_status,
            browser_seats::browser_test,
            browser_seats::lab::lab_generate,
            browser_seats::lab::lab_preview,
            browser_seats::lab::lab_test,
            browser_seats::lab::lab_replay,
            browser_seats::lab::lab_export,
            reconcile::reconcile_preview,
            reconcile::reconcile_export,
            research_export::research_preview,
            research_export::research_export,
            windows::powerpoint::powerpoint_export,
            windows::powerpoint::powerpoint_slide,
            web_reader::web_read,
            permissions::online_saved,
            permissions::online_connect,
            permissions::online_models,
            permissions::online_forget,
            permissions::online_lock,
            sources::source_search,
            sources::source_open,
            gallery::gallery_run,
            gallery::gallery_pick,
            gallery::gallery_source,
            gallery::gallery_replay,
            profile_csv,
            host_action,
            windows_replay,
            mcp::commands::mcp_discover,
            mcp::commands::mcp_remove,
            mcp::commands::mcp_catalog,
            work_plan,
            work_clear_source,
            work_source,
            work_preview,
            work_run,
            work_review,
            windows::capture::capture_once,
            windows::access::access_list,
            windows::access::access_inspect,
            windows::access::access_propose,
            windows::access::grid::grid_preview,
            windows::access::grid::grid_compare,
            windows::access::parallel::parallel_preview,
            windows::access::parallel::parallel_run,
            windows::access::access_preview,
            windows::access::access_run,
            windows::access::layout::layout_preview,
            windows::access::layout::layout_run,
            windows::access::selection::selection_compare,
            windows::notepad::notepad_status,
            windows::notepad::notepad_preview,
            windows::notepad::notepad_run,
            office_status,
            office_preview,
            office_run,
            studio_preview,
            studio_run,
            studio_review,
            displays,
            inventory,
            endpoints::endpoint_probe,
            endpoints::endpoint_disconnect,
            converse,
            roles::review::work_critique,
            training::training_candidates,
            training::training_preview,
            training::training_export,
            training::training_cancel,
            training::training_verify,
            queue::queue_plan,
            queue::handoff::queue_revision,
            queue::handoff::transfer::queue_result,
            queue::handoff::queue_accept,
            new_thread,
            save_turn,
            write_desks,
            propose,
            models,
            choose,
            edit,
            organize,
            restore,
            reports,
            inspect_run,
            reveal,
            halt
        ])
        .run(tauri::generate_context!())
        .expect("desktop runtime");
}
