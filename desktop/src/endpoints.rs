// SPDX-License-Identifier: MIT
//! Independently operated model servers. A loopback address is a destination,
//! not a guarantee about forwarding, billing, credentials or loaded weights.
mod catalog;
#[cfg(test)]
mod tests;
mod transport;

use crate::{
    library::Model,
    online, permissions,
    proof::{hash, Result},
    work, Session, Task,
};
use serde::Serialize;
use serde_json::{json, Value};
use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{
        atomic::{AtomicBool, AtomicUsize, Ordering},
        Arc, Mutex, MutexGuard, OnceLock, Weak,
    },
    time::{Duration, Instant},
};
use tauri::State;
use zeroize::Zeroizing;

const STALE: &str = "This model connection changed. Check its server and choose the model again.";
const BAD_KEY: &str =
    "Enter a separate session token issued by this server. Never enter a cloud API key.";
const BLOCKED: &str = "Only the approved model and bounded text from this task may be sent.";
const STOPPED: &str =
    "Stopped. An independent server may still complete and charge for a sent request.";
const UNSAFE: &str = "Server metadata was unsafe, ambiguous or incompatible.";
const UNAVAILABLE: &str =
    "No compatible text models. Check the selected server and its model library.";
const LIMIT: usize = 16;
type Secret = Zeroizing<String>;

#[derive(Clone, Copy, PartialEq, Eq, Hash)]
enum Kind {
    Unsloth,
    Ollama,
    LmStudio,
    LlamaCpp,
    OpenAi,
}
#[derive(Clone, Copy, PartialEq, Eq, Hash)]
struct Endpoint {
    kind: Kind,
    port: u16,
}
impl Endpoint {
    fn new(kind: &str, port: u16) -> Result<Self> {
        if port < 1024 {
            return Err("Choose a local port from 1024 through 65535.".into());
        }
        let kind = match kind {
            "unsloth" => Kind::Unsloth,
            "ollama" => Kind::Ollama,
            "lmstudio" => Kind::LmStudio,
            "llamacpp" => Kind::LlamaCpp,
            "openai" => Kind::OpenAi,
            _ => return Err("Select a supported server type.".into()),
        };
        Ok(Self { kind, port })
    }
    fn name(self) -> &'static str {
        match self.kind {
            Kind::Unsloth => "Unsloth Studio",
            Kind::Ollama => "Ollama",
            Kind::LmStudio => "LM Studio",
            Kind::LlamaCpp => "llama.cpp",
            Kind::OpenAi => "OpenAI-compatible server",
        }
    }
    fn provider(self) -> &'static str {
        if self.kind == Kind::Ollama {
            "Ollama API"
        } else {
            "Local API"
        }
    }
    fn check_key(self, key: &str) -> Result<()> {
        if key.is_empty() {
            return if self.kind == Kind::Unsloth {
                Err("Use an inference-only Unsloth Studio API key.".into())
            } else {
                Ok(())
            };
        }
        let unsloth = self.kind == Kind::Unsloth;
        if self.kind == Kind::Ollama
            || !(16..=1024).contains(&key.len())
            || !key
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"_-./+~=".contains(&c))
            || (unsloth != key.starts_with("sk-unsloth-"))
            || (!unsloth && online::exposed_token(key))
            || online::active_secret(key)
            || registry()?
                .sessions
                .iter()
                .any(|(ep, s)| *ep != self && s.key.as_str() == key)
        {
            return Err(BAD_KEY.into());
        }
        Ok(())
    }
    fn detail(self, key: bool, model: Option<&str>, purpose: &str, calls: usize) -> String {
        let action = if let Some(id) = model {
            format!("Check the server catalog and use this model once for the current action?\n\nModel ID   {id}\n{purpose}\nAt most {calls} text request(s). This can load or switch a model. SwarmOS sends no prior chat, images or tool definitions.")
        } else {
            "List model metadata? SwarmOS sends no prompt, file or inference request. A successful listing replaces this connection for this session only.".into()
        };
        let mut paths = match self.kind {
            Kind::Ollama => "GET /api/tags and /api/ps",
            Kind::LmStudio => "GET /api/v1/models",
            Kind::LlamaCpp => "GET /v1/models and /props",
            _ => "GET /v1/models",
        }
        .to_string();
        if model.is_some() {
            paths.push_str(if self.kind == Kind::Ollama {
                "\nPOST /api/show and /api/chat"
            } else {
                "\nPOST /v1/chat/completions"
            });
        }
        let credential = if key {
            "The selected session key is sent in the authorization header to this port."
        } else {
            "No API key is attached."
        };
        let tools = if self.kind == Kind::Unsloth {
            "\n\nStart Unsloth with --disable-tools. SwarmOS requests tools off during inference. Server settings can override that request and allow web access or code execution."
        } else {
            ""
        };
        format!("{}  ·  http://127.0.0.1:{}\n{paths}\n\n{action}{tools}\n\n{credential} The local listener can change, forward data elsewhere or incur charges. SwarmOS cannot verify its identity or enforce its price. Approve only a server you trust.",self.name(),self.port)
    }
}

#[derive(Clone, Serialize)]
pub struct Facts {
    id: String,
    loaded: Option<bool>,
    vision: Option<bool>,
    tools: Option<bool>,
    context: Option<u64>,
    quant: Option<String>,
}
#[derive(Serialize)]
pub struct Probe {
    kind: String,
    port: u16,
    credentialed: bool,
    pub models: Vec<Model>,
    facts: Vec<Facts>,
    removed: Vec<String>,
}
struct Item {
    model: Model,
    facts: Facts,
    identity: String,
}
struct Server {
    ep: Endpoint,
    key: Secret,
    items: Vec<Item>,
}
impl Server {
    fn ids(&self) -> Vec<String> {
        self.items.iter().map(|v| v.model.id.clone()).collect()
    }
    fn item(&self, m: &Model) -> Result<&Item> {
        self.items
            .iter()
            .find(|i| {
                i.model.id == m.id
                    && i.model.label == m.label
                    && i.model.provider == m.provider
                    && i.model.path == m.path
            })
            .ok_or_else(|| STALE.into())
    }
}
#[derive(Default)]
struct Registry {
    sessions: HashMap<Endpoint, Arc<Server>>,
    pending: Option<(String, usize, Instant)>,
}
static STORE: OnceLock<Mutex<Registry>> = OnceLock::new();
fn registry() -> Result<MutexGuard<'static, Registry>> {
    STORE
        .get_or_init(Default::default)
        .lock()
        .map_err(|_| STALE.into())
}
pub fn clear() -> Result<()> {
    *registry()? = Registry::default();
    Ok(())
}
pub fn contains_secret(text: &str) -> bool {
    registry()
        .map(|r| {
            r.sessions
                .values()
                .any(|s| !s.key.is_empty() && text.contains(s.key.as_str()))
        })
        .unwrap_or(true)
}
fn running(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(STOPPED.into())
    } else {
        Ok(())
    }
}
fn locate(m: &Model) -> Result<Arc<Server>> {
    crate::library::verify_selection(m)?;
    registry()?
        .sessions
        .values()
        .find(|s| s.item(m).is_ok())
        .cloned()
        .ok_or_else(|| STALE.into())
}
pub fn is_server(m: &Model) -> bool {
    matches!(m.provider.as_str(), "Ollama API" | "Local API")
}
pub(crate) fn destination(m: &Model) -> Result<String> {
    let server = locate(m)?;
    let selected = server.item(m)?;
    if matches!(server.ep.kind, Kind::Unsloth | Kind::LmStudio)
        && selected.facts.loaded != Some(true)
    {
        return Err("Load the selected role model and refresh this server first.".into());
    }
    Ok(format!(
        "{} · http://127.0.0.1:{}",
        server.ep.name(),
        server.ep.port
    ))
}
pub fn safe_model_id(s: &str) -> bool {
    catalog::safe_id(s)
}

pub fn probe(
    app: &tauri::AppHandle,
    task: &mut Task,
    kind: &str,
    port: u16,
    key: Secret,
    stop: &AtomicBool,
) -> Result<Probe> {
    let ep = Endpoint::new(kind, port)?;
    ep.check_key(&key)?;
    if !key.is_empty()
        && task
            .chat
            .library
            .iter()
            .any(|m| m.label.contains(key.as_str()))
    {
        return Err(BAD_KEY.into());
    }
    permissions::approve(
        app,
        "Check local model server?",
        &ep.detail(!key.is_empty(), None, "", 0),
        stop,
    )?;
    let result = register(ep, kind, key, stop)?;
    task.desk.pending = None;
    task.chat
        .library
        .retain(|m| !result.removed.contains(&m.id));
    task.chat.pin(result.models.clone());
    Ok(result)
}
fn register(ep: Endpoint, kind: &str, key: Secret, stop: &AtomicBool) -> Result<Probe> {
    running(stop)?;
    ep.check_key(&key)?;
    let items = catalog::fetch(ep, &key, stop)?;
    let mut reg = registry()?;
    running(stop)?;
    if reg.sessions.len() >= LIMIT && !reg.sessions.contains_key(&ep) {
        return Err("Disconnect an unused model server first.".into());
    }
    let server = Arc::new(Server { ep, key, items });
    let removed = reg
        .sessions
        .insert(ep, server.clone())
        .map(|s| s.ids())
        .unwrap_or_default();
    reg.pending = None;
    Ok(Probe {
        kind: kind.into(),
        port: ep.port,
        credentialed: !server.key.is_empty(),
        models: server.items.iter().map(|i| i.model.clone()).collect(),
        facts: server.items.iter().map(|i| i.facts.clone()).collect(),
        removed,
    })
}
#[tauri::command]
pub async fn endpoint_probe(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    kind: String,
    port: u16,
    key: String,
) -> Result<Probe> {
    let key = Zeroizing::new(key);
    work(state, move |t, stop| probe(&app, t, &kind, port, key, stop)).await
}
#[tauri::command]
pub async fn endpoint_disconnect(
    state: State<'_, Session>,
    kind: String,
    port: u16,
) -> Result<Vec<String>> {
    work(state, move |t, _| {
        let ep = Endpoint::new(&kind, port)?;
        let mut reg = registry()?;
        reg.pending = None;
        let removed = reg
            .sessions
            .remove(&ep)
            .map(|s| s.ids())
            .unwrap_or_default();
        t.desk.pending = None;
        t.chat.library.retain(|m| !removed.contains(&m.id));
        Ok(removed)
    })
    .await
}

pub fn approve_legacy(
    app: &tauri::AppHandle,
    port: u16,
    model: Option<&str>,
    stop: &AtomicBool,
) -> Result<()> {
    let ep = Endpoint::new("openai", port)?;
    if model.is_some_and(|s| !catalog::safe_id(s)) {
        return Err(STALE.into());
    }
    let purpose =
        "Send the file selection request only. No file contents or filenames are attached.";
    permissions::approve(
        app,
        "Allow local planner server?",
        &ep.detail(false, model, purpose, 1),
        stop,
    )
}
pub fn confirm(
    app: &tauri::AppHandle,
    m: &Model,
    purpose: &str,
    limit: usize,
    stop: &AtomicBool,
) -> Result<()> {
    registry()?.pending = None;
    let server = locate(m)?;
    let item = server.item(m)?;
    if matches!(server.ep.kind, Kind::Unsloth | Kind::LmStudio) && item.facts.loaded != Some(true) {
        return Err("Load this model in its server first, then refresh the catalog.".into());
    }
    let detail = server
        .ep
        .detail(!server.key.is_empty(), Some(&m.label), purpose, limit);
    permissions::approve(app, "Allow this model server?", &detail, stop)?;
    running(stop)?;
    authorize(m, limit, &server)
}
fn authorize(m: &Model, limit: usize, s: &Arc<Server>) -> Result<()> {
    let mut reg = registry()?;
    if !(1..=16).contains(&limit)
        || s.item(m).is_err()
        || !reg.sessions.get(&s.ep).is_some_and(|v| Arc::ptr_eq(v, s))
    {
        return Err(STALE.into());
    }
    reg.pending = Some((m.id.clone(), limit, Instant::now()));
    Ok(())
}
pub struct Route {
    server: Weak<Server>,
    model: Model,
    remaining: AtomicUsize,
}
pub fn connect(m: &Model, stop: &AtomicBool) -> Result<Route> {
    running(stop)?;
    let (id, limit, when) = registry()?.pending.take().ok_or(BLOCKED)?;
    if id != m.id || when.elapsed() > Duration::from_secs(30) {
        return Err(BLOCKED.into());
    }
    let s = locate(m)?;
    catalog::recheck(&s, m, stop)?;
    running(stop)?;
    Ok(Route {
        server: Arc::downgrade(&s),
        model: m.clone(),
        remaining: AtomicUsize::new(limit),
    })
}
pub fn call(route: &Route, request: Value, stop: &AtomicBool) -> Result<String> {
    running(stop)?;
    let s = route.server.upgrade().ok_or(STALE)?;
    let active = || -> Result<()> {
        running(stop)?;
        if !Arc::ptr_eq(&s, &locate(&route.model)?) {
            return Err(STALE.into());
        }
        Ok(())
    };
    active()?;
    transport::check(&route.model, &request, s.ep.kind)?;
    route
        .remaining
        .try_update(Ordering::SeqCst, Ordering::SeqCst, |n| n.checked_sub(1))
        .map_err(|_| BLOCKED)?;
    let result = transport::complete(&s, request, stop)?;
    active()?;
    Ok(result)
}
