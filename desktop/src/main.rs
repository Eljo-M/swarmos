#![windows_subsystem = "windows"]
mod audit;
mod chat;
mod checked_plan;
mod grounding;
mod library;
mod planner;
mod proof;
mod seats;
#[cfg(test)]
mod tests;
mod windows;
use audit::{Job, Outcome, Plan, Preview};
use proof::Result;
use std::{
    fs,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc, Mutex,
    },
};
use tauri::{Emitter, Manager, State};

#[derive(Default)]
struct Task {
    chat: chat::Conversation,
    pending: Option<Plan>,
    active: Option<Job>,
    reports: Option<PathBuf>,
    displays: Vec<windows::Display>,
    windows_runs: std::collections::HashMap<String, proof::Anchor>,
}
#[derive(Clone, Default)]
struct Session {
    task: Arc<Mutex<Task>>,
    stop: Arc<AtomicBool>,
}
async fn work<T: Send + 'static>(
    state: State<'_, Session>,
    f: impl FnOnce(&mut Task, &AtomicBool) -> Result<T> + Send + 'static,
) -> Result<T> {
    let s = state.inner().clone();
    tauri::async_runtime::spawn_blocking(move || {
        let mut task = s
            .task
            .try_lock()
            .map_err(|_| "Another operation is still running.")?;
        s.stop.store(false, Ordering::SeqCst);
        f(&mut task, &s.stop)
    })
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
    state.stop.store(true, Ordering::SeqCst)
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
            let Some(files) = rfd::FileDialog::new()
                .set_title("Choose local files to audit")
                .add_filter(
                    "Local files",
                    &[
                        "txt", "md", "csv", "tsv", "pdf", "xlsx", "docx", "rtf", "pptx", "json",
                        "png", "jpeg", "jpg", "webp",
                    ],
                )
                .pick_files()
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
    work(state, move |t, _| {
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
            key if key.starts_with("notes-") || key.starts_with("windows-") => t
                .chat
                .exports
                .get(key)
                .cloned()
                .ok_or("Save a response first.")?,
            "all" => base.clone(),
            _ => return Err("Unknown view".into()),
        };
        audit::directory(&path)?;
        if !path.starts_with(&base) {
            return Err("Unknown workspace".into());
        }
        let exe = PathBuf::from(std::env::var_os("SystemRoot").ok_or("Windows required")?)
            .join("explorer.exe");
        std::process::Command::new(exe)
            .arg(path)
            .spawn()
            .map_err(|e| e.to_string())?;
        Ok(())
    })
    .await
}
#[tauri::command]
async fn models(port: u16) -> Result<Vec<String>> {
    tauri::async_runtime::spawn_blocking(move || planner::catalog(port))
        .await
        .map_err(|_| "Catalog interrupted".to_string())?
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
        let file = if pick {
            Some(
                rfd::FileDialog::new()
                    .set_title("Open a trusted local chat model")
                    .add_filter("GGUF", &["gguf"])
                    .pick_file()
                    .ok_or("Model selection canceled.")?,
            )
        } else {
            None
        };
        planner::suggest(plan, &root(&app)?, &request, port, &id, file, stop)
    })
    .await
}
#[tauri::command]
async fn inventory(
    state: State<'_, Session>,
    mode: String,
    port: u16,
) -> Result<Vec<library::Model>> {
    work(state, move |t, _| {
        let items = match mode.as_str() {
            "scan" => library::discover(),
            "file" | "folder" => library::browse(mode == "folder")?,
            "ollama" => chat::server_models(11434, true)?,
            "server" => chat::server_models(port, false)?,
            _ => return Err("Unknown library".into()),
        };
        if mode == "scan" {
            t.chat.library.clear()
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
) -> Result<chat::Turn> {
    work(state, move |t, stop| {
        chat::ask(
            &app,
            &root(&app)?,
            &mut t.chat,
            &model,
            &prompt,
            &mode,
            count,
            stop,
        )
    })
    .await
}
#[tauri::command]
async fn new_thread(state: State<'_, Session>) -> Result<()> {
    work(state, move |t, _| {
        t.chat.turns.clear();
        t.chat.analysis = None;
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
            turn,
            &expr,
            project,
            &preflight,
            display.as_ref(),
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
fn main() {
    tauri::Builder::default()
        .manage(Session::default())
        .invoke_handler(tauri::generate_handler![
            profile_csv,
            host_action,
            windows_replay,
            displays,
            inventory,
            converse,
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
