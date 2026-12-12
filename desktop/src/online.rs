// SPDX-License-Identifier: MIT
//! Opt-in, one-turn HTTPS text transport. The caller owns per-goal consent.
//! Constructing models, opening a route and managing credentials are offline.
//! No untrusted URL, arbitrary header or raw upstream error crosses this boundary.
use crate::{
    audit,
    library::Model,
    proof::{dpapi, hash, Result},
};
use reqwest::{
    blocking::{Client, Request},
    header::HeaderValue,
};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::{Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, MutexGuard, Weak,
    },
    thread,
    time::Duration,
};
use zeroize::Zeroizing;

const PROVIDERS: [&str; 4] = ["OpenAI", "Anthropic", "Gemini", "OpenRouter"];
const BAD_ID: &str =
    "Enter an exact text model ID for this provider. Search and automatic routing are unavailable.";
const KEY_ERROR: &str = "Enter a valid API key for this provider.";
const LOCKED: &str = "Unlock or enter this provider's API key first.";
const STORAGE: &str = "Windows could not access this provider's local credential.";
const BAD_INPUT: &str = "Online mode accepts one bounded, text-only request.";
const NO_TEXT: &str = "The provider returned no complete, usable text.";
const NETWORK: &str =
    "The secure connection failed or timed out. Check the provider before retrying.";
const LIMIT: usize = 256 * 1024;
const CATALOG_LIMIT: usize = 8 * 1024 * 1024;

pub fn domain(provider: &str) -> Result<&'static str> {
    match provider {
        "OpenAI" => Ok("api.openai.com"),
        "Anthropic" => Ok("api.anthropic.com"),
        "Gemini" => Ok("generativelanguage.googleapis.com"),
        "OpenRouter" => Ok("openrouter.ai"),
        _ => Err("Unknown online provider.".into()),
    }
}
pub fn is_online(provider: &str) -> bool {
    domain(provider).is_ok()
}

type Secret = Zeroizing<String>;
type Store = BTreeMap<String, Arc<Secret>>;
static KEYS: Mutex<Store> = Mutex::new(BTreeMap::new());
fn keys() -> Result<MutexGuard<'static, Store>> {
    KEYS.lock().map_err(|_| LOCKED.into())
}
// Catch recognizable credentials pasted into the wrong field. Unknown formats
// still need human review. A matching active key is always blocked below.
fn other_service(s: &str) -> bool {
    [
        "ghp_",
        "gho_",
        "ghu_",
        "ghs_",
        "ghr_",
        "github_pat_",
        "glpat-",
        "xoxb-",
        "xoxp-",
        "sk_live_",
        "sk_test_",
        "rk_live_",
        "hf_",
        "AKIA",
        "ASIA",
        "npm_",
        "pypi-",
    ]
    .iter()
    .any(|p| s.starts_with(p))
        || (s.starts_with("eyJ") && s.matches('.').count() >= 2)
}
pub(crate) fn exposed_token(text: &str) -> bool {
    // Catch pasted authorization lines even when the underlying key is
    // opaque or the provider is currently locked. Never echo the input.
    let lowered = text.to_ascii_lowercase();
    if lowered.lines().any(|line| {
        let parts: Vec<_> = line.split_ascii_whitespace().collect();
        parts.windows(2).any(|p| {
            matches!(
                p[0],
                "bearer" | "basic" | "x-api-key:" | "x-goog-api-key:" | "authorization:"
            ) && p[1].len() >= 16
                && p[1]
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_./+~=".contains(&b))
        })
    }) || [
        "-----begin private key-----",
        "-----begin openssh private key-----",
        "-----begin rsa private key-----",
        "-----begin ec private key-----",
        "-----begin encrypted private key-----",
    ]
    .iter()
    .any(|p| lowered.contains(*p))
    {
        return true;
    }
    text.split(|c: char| !c.is_ascii_alphanumeric() && !"-_.".contains(c))
        .any(|token| {
            token.len() >= 16
                && (other_service(token)
                    || token.starts_with("sk-")
                    || token.starts_with("AIza")
                    || token.starts_with("AQ."))
        })
}
fn distinct_provider(store: &Store, provider: &str, key: &str) -> Result<()> {
    if store
        .iter()
        .any(|(p, k)| p != provider && k.as_str() == key)
    {
        return Err(KEY_ERROR.into());
    }
    Ok(())
}
fn check_key(provider: &str, key: &str) -> Result<()> {
    domain(provider)?;
    let mismatch = if key.starts_with("sk-ant-") {
        provider != "Anthropic"
    } else if key.starts_with("sk-or-") {
        provider != "OpenRouter"
    } else if key.starts_with("sk-") {
        provider != "OpenAI"
    } else if key.starts_with("AIza") || key.starts_with("AQ.") {
        provider != "Gemini"
    } else {
        false
    };
    if mismatch
        || key.starts_with("sk-unsloth-")
        || crate::endpoints::contains_secret(key)
        || other_service(key)
        || !(16..=1024).contains(&key.len())
        || !key
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"_-./+~=".contains(&b))
    {
        return Err(KEY_ERROR.into());
    }
    Ok(())
}
fn accepts_id(provider: &str, id: &str) -> bool {
    fn segment(s: &str) -> bool {
        s.as_bytes().first().is_some_and(u8::is_ascii_alphanumeric)
            && s.bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            && !s.ends_with('.')
            && !s.contains("..")
    }
    if id.len() > 160 {
        return false;
    }
    let lower = id.to_ascii_lowercase();
    if ["sk-", "aiza", "akia", "ghp_", "github_pat_", "hf_"]
        .iter()
        .any(|prefix| lower.starts_with(prefix))
        || [
            "search",
            "sonar",
            "deep-research",
            "deepresearch",
            "compound",
            "computer-use",
            "browser-use",
        ]
        .iter()
        .any(|s| lower.contains(s))
    {
        return false;
    }
    match provider {
        "OpenAI" => segment(id) && !matches!(lower.as_str(), "auto" | "default"),
        "Anthropic" => segment(id) && id.starts_with("claude-"),
        "Gemini" => segment(id) && (id.starts_with("gemini-") || id.starts_with("gemma-")),
        "OpenRouter" => lower.split_once('/').is_some_and(|(owner, name)| {
            let name = name.strip_suffix(":free").unwrap_or(name);
            !matches!(owner, "openrouter" | "perplexity" | "auto" | "preset")
                && segment(owner)
                && segment(name)
                && !matches!(name, "auto" | "default")
                && !name.starts_with("sk-")
        }),
        _ => false,
    }
}
pub(crate) fn active_secret(text: &str) -> bool {
    keys()
        .map(|store| store.values().any(|k| text.contains(k.as_str())))
        .unwrap_or(true)
}
pub(crate) fn sensitive(text: &str) -> bool {
    exposed_token(text) || active_secret(text) || crate::endpoints::contains_secret(text)
}
pub fn model(provider: &str, id: &str) -> Result<Model> {
    if !accepts_id(provider, id) || sensitive(id) {
        return Err(BAD_ID.into());
    }
    Ok(Model {
        id: hash(format!("online:v1:{provider}:{id}")),
        label: id.into(),
        provider: provider.into(),
        parts: 1,
        bytes: 0,
        path: PathBuf::new(),
    })
}

fn path(base: &Path, provider: &str) -> Result<PathBuf> {
    domain(provider)?;
    audit::directory(base).map_err(|_| STORAGE)?;
    Ok(base.join(format!("online-{provider}.dpapi")))
}
fn regular(p: &Path) -> Result<bool> {
    match fs::symlink_metadata(p) {
        Ok(m) if m.is_file() && m.file_attributes() & 0x541400 == 0 => Ok(true),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(false),
        _ => Err(STORAGE.into()),
    }
}
fn remove(p: &Path) -> Result<()> {
    if regular(p)? {
        fs::remove_file(p).map_err(|_| STORAGE)?;
    }
    Ok(())
}
// A pending credential never enters KEYS or the DPAPI vault until its
// operation succeeds. The task mutex serializes UI actions. Also bind to
// the previous Arc and exact vault bytes to detect a change during review.
const CHANGED: &str = "Provider credentials changed. Review the connection again.";
const CANCEL: &str = "Connection cancelled. A catalog request already sent may still finish.";
fn running(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(CANCEL.into())
    } else {
        Ok(())
    }
}
fn sealed(p: &Path) -> Result<Option<Vec<u8>>> {
    if !regular(p)? {
        return Ok(None);
    }
    let f = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x200000)
        .open(p)
        .map_err(|_| STORAGE)?;
    let m = f.metadata().map_err(|_| STORAGE)?;
    if !m.is_file() || m.file_attributes() & 0x541400 != 0 || !(1..=8192).contains(&m.len()) {
        return Err(STORAGE.into());
    }
    let mut buf = Vec::new();
    f.take(8193).read_to_end(&mut buf).map_err(|_| STORAGE)?;
    if buf.len() as u64 != m.len() {
        return Err(STORAGE.into());
    }
    Ok(Some(buf))
}
fn unseal(provider: &str, data: &[u8]) -> Result<Secret> {
    let data = dpapi(data, false).map_err(|_| STORAGE)?;
    let key = std::str::from_utf8(&data)
        .ok()
        .and_then(|s| s.strip_prefix(&format!("SwarmOS/online/v1/{provider}\0")))
        .ok_or(STORAGE)?;
    check_key(provider, key)?;
    Ok(Zeroizing::new(key.to_owned()))
}
pub fn saved(base: &Path) -> Result<Vec<String>> {
    let mut saved = Vec::new();
    for provider in PROVIDERS {
        if regular(&path(base, provider)?)? {
            saved.push(provider.to_owned());
        }
    }
    Ok(saved)
}
struct VaultSnapshot {
    base: PathBuf,
    data: Option<Vec<u8>>,
}
pub(crate) struct PendingKey {
    provider: String,
    key: Arc<Secret>,
    previous: Option<Weak<Secret>>,
    vault: Option<VaultSnapshot>,
    save: bool,
}
pub(crate) fn stage(
    base: Option<PathBuf>,
    provider: &str,
    key: Zeroizing<String>,
    save: bool,
    use_saved: bool,
) -> Result<PendingKey> {
    domain(provider)?;
    if use_saved && (!key.is_empty() || save) || save && key.is_empty() {
        return Err("Choose one credential source.".into());
    }
    let current = keys()?.get(provider).cloned();
    let previous = current.as_ref().map(Arc::downgrade);
    let vault = if save || use_saved {
        let base = base.ok_or(STORAGE)?;
        let data = sealed(&path(&base, provider)?)?;
        Some(VaultSnapshot { base, data })
    } else {
        None
    };
    let key = if use_saved {
        let data = vault
            .as_ref()
            .and_then(|s| s.data.as_deref())
            .ok_or(LOCKED)?;
        Arc::new(unseal(provider, data)?)
    } else if key.is_empty() {
        current.ok_or(LOCKED)?
    } else {
        check_key(provider, &key)?;
        Arc::new(key)
    };
    let pending = PendingKey {
        provider: provider.into(),
        key,
        previous,
        vault,
        save,
    };
    pending.check(&*keys()?)?;
    Ok(pending)
}
impl PendingKey {
    pub(crate) fn check_label(&self, id: &str) -> Result<()> {
        if id.contains(self.key.as_str()) {
            Err(BAD_ID.into())
        } else {
            Ok(())
        }
    }
    fn check_vault(&self) -> Result<()> {
        if let Some(v) = &self.vault {
            if sealed(&path(&v.base, &self.provider)?)? != v.data {
                return Err(CHANGED.into());
            }
        }
        Ok(())
    }
    fn check(&self, store: &Store) -> Result<()> {
        match (store.get(&self.provider), &self.previous) {
            (Some(current), Some(old)) if old.ptr_eq(&Arc::downgrade(current)) => {}
            (None, None) => {}
            _ => return Err(CHANGED.into()),
        }
        distinct_provider(store, &self.provider, &self.key)?;
        self.check_vault()
    }
    fn persist(&self, stop: &AtomicBool) -> Result<()> {
        let vault = self.vault.as_ref().ok_or(STORAGE)?;
        let target = path(&vault.base, &self.provider)?;
        let plain = Zeroizing::new(format!(
            "SwarmOS/online/v1/{}\0{}",
            self.provider,
            self.key.as_str()
        ));
        let data = dpapi(plain.as_bytes(), true).map_err(|_| STORAGE)?;
        if unseal(&self.provider, &data)?.as_str() != self.key.as_str() {
            return Err(STORAGE.into());
        }
        let tmp = vault.base.join(format!("online-{}.tmp", audit::token()));
        let mut f = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .share_mode(0)
            .open(&tmp)
            .map_err(|_| STORAGE)?;
        let result = (|| -> Result<()> {
            let written = f.write_all(&data).and_then(|_| f.sync_all());
            drop(f);
            written.map_err(|_| STORAGE)?;
            if sealed(&tmp)?.as_deref() != Some(data.as_slice()) {
                return Err(STORAGE.into());
            }
            self.check_vault()?;
            running(stop)?;
            // Commit point. Never remove the original to retry a failed rename.
            fs::rename(&tmp, &target).map_err(|_| STORAGE.into())
        })();
        if result.is_err() {
            let _ = fs::remove_file(&tmp);
        }
        result
    }
    fn commit(self, stop: &AtomicBool) -> Result<()> {
        let mut store = keys()?;
        self.check(&store)?;
        running(stop)?;
        if self.save {
            self.persist(stop)?;
        }
        // No fallible work or cancellation check after the atomic rename.
        if !store
            .get(&self.provider)
            .is_some_and(|k| k.as_str() == self.key.as_str())
        {
            store.insert(self.provider, self.key);
        }
        Ok(())
    }
    pub(crate) fn manual(
        self,
        id: &str,
        stop: &AtomicBool,
        approve: impl FnOnce(bool) -> Result<()>,
    ) -> Result<Model> {
        running(stop)?;
        self.check(&*keys()?)?;
        self.check_label(id)?;
        let selected = model(&self.provider, id)?;
        let replacing = self
            .previous
            .as_ref()
            .and_then(Weak::upgrade)
            .is_some_and(|old| old.as_str() != self.key.as_str())
            || (self.save && self.vault.as_ref().is_some_and(|v| v.data.is_some()));
        if replacing || self.save {
            approve(replacing)?;
        }
        self.commit(stop)?;
        Ok(selected)
    }
    fn list_using(
        self,
        stop: &AtomicBool,
        fetch: impl FnOnce(&str, &str, &AtomicBool) -> Result<Value>,
    ) -> Result<Vec<String>> {
        self.check(&*keys()?)?;
        running(stop)?;
        let data = fetch(&self.provider, &self.key, stop)?;
        running(stop)?;
        let ids = catalog(&self.provider, &data)?;
        for id in &ids {
            self.check_label(id)?
        }
        self.commit(stop)?;
        Ok(ids)
    }
    pub(crate) fn list(self, stop: &AtomicBool) -> Result<Vec<String>> {
        self.list_using(stop, |provider, key, stop| {
            let client = client()?;
            let req = request(&client, provider, key, None)?;
            running(stop)?;
            send(&client, req, CATALOG_LIMIT, key)
        })
    }
}
pub fn forget_key(base: &Path, provider: &str) -> Result<()> {
    let mut guard = keys()?;
    remove(&path(base, provider)?)?;
    guard.remove(provider);
    Ok(())
}
pub fn lock_all() -> Result<()> {
    keys()?.clear();
    Ok(())
}

// A stale route cannot pick up a replacement credential. In-flight requests
// can still finish remotely after the user cancels.
pub struct Route {
    provider: String,
    id: String,
    key: Weak<Secret>,
}
impl Route {
    fn credential(&self) -> Result<Arc<Secret>> {
        keys()?
            .get(&self.provider)
            .filter(|current| self.key.ptr_eq(&Arc::downgrade(current)))
            .cloned()
            .ok_or_else(|| LOCKED.into())
    }
}
pub fn connect(source: &Model) -> Result<Route> {
    if source.id != model(&source.provider, &source.label)?.id {
        return Err(BAD_ID.into());
    }
    let guard = keys()?;
    let key = guard.get(&source.provider).ok_or(LOCKED)?;
    Ok(Route {
        provider: source.provider.clone(),
        id: source.label.clone(),
        key: Arc::downgrade(key),
    })
}

fn one_turn(provider: &str, id: &str, input: &Value) -> Result<Value> {
    let object = input.as_object().ok_or(BAD_INPUT)?;
    if object.keys().any(|k| {
        !matches!(
            k.as_str(),
            "model"
                | "stream"
                | "messages"
                | "temperature"
                | "seed"
                | "response_format"
                | "json_schema"
                | "max_tokens"
        )
    }) || input["model"] != id
        || input["stream"] != false
        || !accepts_id(provider, id)
    {
        return Err(BAD_INPUT.into());
    }
    let turns = input["messages"]
        .as_array()
        .filter(|v| v.len() == 2)
        .ok_or(BAD_INPUT)?;
    let text = |i: usize, role: &str| {
        let m = &turns[i];
        if m["role"] != role || m.as_object().map(|v| v.len()) != Some(2) {
            return Err(BAD_INPUT);
        }
        m["content"]
            .as_str()
            .filter(|s| {
                !s.trim().is_empty() && s.len() <= 32768 && !s.contains('\0') && !sensitive(s)
            })
            .ok_or(BAD_INPUT)
    };
    let system = text(0, "system")?;
    let user = text(1, "user")?;
    let max = input["max_tokens"]
        .as_u64()
        .filter(|n| (1..=4096).contains(n))
        .ok_or(BAD_INPUT)?;
    let structured = input.get("json_schema").is_some() || input.get("response_format").is_some();
    if input
        .get("response_format")
        .is_some_and(|s| *s != json!({"type":"json_object"}))
        || input
            .get("json_schema")
            .is_some_and(|s| s["type"] != "object")
    {
        return Err(BAD_INPUT.into());
    }
    // Reconstruct from scratch. Local-only seeds, options, schemas, tools,
    // metadata and previous response identifiers must never travel.
    let body = match provider {
        "OpenAI" | "OpenRouter" => {
            let mut body = json!({"model":id,"stream":false,
                "messages":[{"role":"system","content":system},{"role":"user","content":user}]});
            if provider == "OpenAI" {
                body["max_completion_tokens"] = json!(max);
                body["store"] = json!(false);
            } else {
                body["max_tokens"] = json!(max);
                body["provider"] =
                    json!({"data_collection":"deny","allow_fallbacks":false,"zdr":true});
                body["plugins"] = json!([{"id":"web","enabled":false}]);
            }
            if structured {
                body["response_format"] = json!({"type":"json_object"});
            }
            body
        }
        "Anthropic" => json!({"model":id,"stream":false,"max_tokens":max,"system":system,
              "messages":[{"role":"user","content":user}]}),
        "Gemini" => {
            let mut config = json!({"maxOutputTokens":max,"candidateCount":1});
            if structured {
                config["responseMimeType"] = json!("application/json");
            }
            json!({"systemInstruction":{"parts":[{"text":system}]},"contents":[{"role":"user","parts":[{"text":user}]}],"generationConfig":config})
        }
        _ => return Err(BAD_ID.into()),
    };
    Ok(body)
}

fn client() -> Result<Client> {
    Client::builder()
        .https_only(true)
        .tls_backend_native()
        .tls_version_min(reqwest::tls::Version::TLS_1_2)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .connect_timeout(Duration::from_secs(10))
        .timeout(Duration::from_secs(100))
        .build()
        .map_err(|_| NETWORK.into())
}
fn request(
    client: &Client,
    provider: &str,
    key: &str,
    turn: Option<(&str, &Value)>,
) -> Result<Request> {
    let host = domain(provider)?;
    check_key(provider, key)?;
    let suffix = match (provider, turn) {
        ("OpenAI", None) | ("Anthropic", None) => "/v1/models".into(),
        ("Gemini", None) => "/v1beta/models".into(),
        // The general OpenRouter catalog can be public. Use only the
        // account-scoped, authenticated list when checking a credential.
        ("OpenRouter", None) => "/api/v1/models/user".into(),
        ("OpenAI", Some(_)) => "/v1/chat/completions".into(),
        ("Anthropic", Some(_)) => "/v1/messages".into(),
        ("Gemini", Some((id, _))) if accepts_id(provider, id) => {
            format!("/v1beta/models/{id}:generateContent")
        }
        ("OpenRouter", Some(_)) => "/api/v1/chat/completions".into(),
        _ => return Err(BAD_ID.into()),
    };
    let url = format!("https://{host}{suffix}");
    let mut builder = if let Some((id, input)) = turn {
        let body = one_turn(provider, id, input)?;
        if body.to_string().contains(key) || id.contains(key) {
            return Err(BAD_INPUT.into());
        }
        // The per-request deadline covers the whole body, even when a
        // peer delivers one chunk at a time inside the blocking I/O timeout.
        client
            .post(&url)
            .timeout(Duration::from_secs(100))
            .json(&body)
    } else {
        client.get(&url).timeout(Duration::from_secs(20))
    };
    let (name, raw) = match provider {
        "Anthropic" => {
            builder = builder.header("anthropic-version", "2023-06-01");
            ("x-api-key", Zeroizing::new(key.to_owned()))
        }
        "Gemini" => ("x-goog-api-key", Zeroizing::new(key.to_owned())),
        _ => ("authorization", Zeroizing::new(format!("Bearer {key}"))),
    };
    let mut header = HeaderValue::from_bytes(raw.as_bytes()).map_err(|_| KEY_ERROR)?;
    header.set_sensitive(true);
    let req = builder
        .header(name, header)
        .header("accept", "application/json")
        .build()
        .map_err(|_| NETWORK)?;
    if req.url().as_str() != url || req.url().port_or_known_default() != Some(443) {
        return Err(NETWORK.into());
    }
    Ok(req)
}

fn decode(status: u16, reader: impl Read, limit: usize, key: &str) -> Result<Value> {
    match status {
        200 => (),
        401 | 403 => {
            return Err("The provider denied access. Check the key and model permissions.".into())
        }
        402 | 429 => return Err("The provider reported a billing or rate limit.".into()),
        400 | 404 | 422 => {
            return Err(
                "The provider rejected the request. Check this model supports text chat.".into(),
            )
        }
        _ => return Err(NETWORK.into()),
    }
    let mut raw = Vec::new();
    reader
        .take(limit as u64 + 1)
        .read_to_end(&mut raw)
        .map_err(|_| NETWORK)?;
    if raw.len() > limit {
        return Err(NO_TEXT.into());
    }
    let data: Value = serde_json::from_slice(&raw).map_err(|_| NO_TEXT)?;
    if !data["error"].is_null() || data.to_string().contains(key) {
        return Err(NO_TEXT.into());
    }
    Ok(data)
}
fn send(client: &Client, req: Request, limit: usize, key: &str) -> Result<Value> {
    let response = client.execute(req).map_err(|_| NETWORK)?;
    if response.content_length().is_some_and(|n| n > limit as u64) {
        return Err(NO_TEXT.into());
    }
    decode(response.status().as_u16(), response, limit, key)
}
fn catalog(provider: &str, data: &Value) -> Result<Vec<String>> {
    if !data["error"].is_null() || !data["errors"].is_null() {
        return Err(NO_TEXT.into());
    }
    let gemini = provider == "Gemini";
    let rows = data[if gemini { "models" } else { "data" }]
        .as_array()
        .ok_or("Provider catalog unavailable.")?;
    let ids: BTreeSet<_> = rows
        .iter()
        .take(4000)
        .filter_map(|row| {
            let id = if gemini {
                if !row["supportedGenerationMethods"]
                    .as_array()?
                    .iter()
                    .any(|m| m == "generateContent")
                {
                    return None;
                }
                row["name"].as_str()?.strip_prefix("models/")?
            } else {
                row["id"].as_str()?
            };
            (accepts_id(provider, id) && !sensitive(id)).then(|| id.to_owned())
        })
        .collect();
    if ids.is_empty() {
        return Err("No compatible model IDs were listed. Enter one manually.".into());
    }
    Ok(ids.into_iter().collect())
}
fn active(provider: &str, key: &Arc<Secret>) -> Result<()> {
    if !keys()?.get(provider).is_some_and(|k| Arc::ptr_eq(k, key)) {
        return Err(LOCKED.into());
    }
    Ok(())
}
fn answer(provider: &str, data: &Value) -> Result<String> {
    let mut result = String::new();
    match provider {
        "OpenAI" | "OpenRouter" => {
            let row = &data["choices"][0];
            let m = &row["message"];
            if data["choices"].as_array().map(Vec::len) != Some(1)
                || row["finish_reason"] != "stop"
                || m["role"] != "assistant"
                || !m["refusal"].is_null()
                || !m["function_call"].is_null()
                || !m["tool_calls"].is_null()
                || m["annotations"].as_array().is_some_and(|v| !v.is_empty())
            {
                return Err(NO_TEXT.into());
            }
            result.push_str(m["content"].as_str().ok_or(NO_TEXT)?);
        }
        "Anthropic" => {
            if data["stop_reason"] != "end_turn" || data["role"] != "assistant" {
                return Err(NO_TEXT.into());
            }
            for part in data["content"].as_array().ok_or(NO_TEXT)? {
                match part["type"].as_str() {
                    Some("thinking" | "redacted_thinking") => continue,
                    Some("text") => result.push_str(part["text"].as_str().ok_or(NO_TEXT)?),
                    _ => return Err(NO_TEXT.into()),
                }
            }
        }
        "Gemini" => {
            let c = &data["candidates"][0];
            if data["candidates"].as_array().map(Vec::len) != Some(1)
                || c["finishReason"] != "STOP"
                || c["content"]["role"] != "model"
                || !c["groundingMetadata"].is_null()
                || !c["urlContextMetadata"].is_null()
            {
                return Err(NO_TEXT.into());
            }
            for part in c["content"]["parts"].as_array().ok_or(NO_TEXT)? {
                if part["thought"] == true {
                    continue;
                }
                if !part["functionCall"].is_null() || !part["executableCode"].is_null() {
                    return Err(NO_TEXT.into());
                }
                result.push_str(part["text"].as_str().ok_or(NO_TEXT)?);
            }
        }
        _ => return Err(NO_TEXT.into()),
    }
    let text = result.trim();
    if text.is_empty() || text.len() > 16000 || text.contains('\0') || sensitive(text) {
        return Err(NO_TEXT.into());
    }
    Ok(text.to_owned())
}

pub fn call(route: &Route, input: Value, stop: &AtomicBool) -> Result<String> {
    if stop.load(Ordering::SeqCst) {
        return Err("Canceled.".into());
    }
    let key = route.credential()?;
    let provider = route.provider.clone();
    let id = route.id.clone();
    let (tx, rx) = mpsc::channel();
    let canceled = Arc::new(AtomicBool::new(false));
    let abort = canceled.clone();
    thread::Builder::new()
        .spawn(move || {
            let run = || {
                let client = client()?;
                let req = request(&client, &provider, &key, Some((&id, &input)))?;
                active(&provider, &key)?;
                if abort.load(Ordering::SeqCst) {
                    return Err("Canceled.".into());
                }
                let data = send(&client, req, LIMIT, &key)?;
                answer(&provider, &data)
            };
            let _ = tx.send(run());
        })
        .map_err(|_| NETWORK)?;
    loop {
        if stop.load(Ordering::SeqCst) {
            canceled.store(true, Ordering::SeqCst);
            return Err(
                "Canceled. The provider may still finish and charge for a sent request.".into(),
            );
        }
        match rx.recv_timeout(Duration::from_millis(75)) {
            Ok(result) => {
                if stop.load(Ordering::SeqCst) {
                    return Err("Canceled. The provider may still charge for the request.".into());
                }
                route.credential()?;
                return result;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => (),
            Err(_) => return Err(NETWORK.into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    // Fictional names, local request builders and in-memory upstream replies.
    // No test sends traffic, reads stored keys or invokes an inference engine.
    const FIXTURE: &str = "offline_test_token_000000";
    const MATRIX: [(&str, &str, &str, &str, &str); 4] = [
        (
            "OpenAI",
            "gpt-text",
            "https://api.openai.com/v1/chat/completions",
            "https://api.openai.com/v1/models",
            "authorization",
        ),
        (
            "Anthropic",
            "claude-text",
            "https://api.anthropic.com/v1/messages",
            "https://api.anthropic.com/v1/models",
            "x-api-key",
        ),
        (
            "Gemini",
            "gemini-text",
            "https://generativelanguage.googleapis.com/v1beta/models/gemini-text:generateContent",
            "https://generativelanguage.googleapis.com/v1beta/models",
            "x-goog-api-key",
        ),
        (
            "OpenRouter",
            "vendor/text",
            "https://openrouter.ai/api/v1/chat/completions",
            "https://openrouter.ai/api/v1/models/user",
            "authorization",
        ),
    ];
    fn input(id: &str) -> Value {
        json!({"model":id,"messages":[{"role":"system","content":"Return JSON"},{"role":"user","content":"public goal"}],"stream":false,"max_tokens":256,"temperature":0.1,"seed":11})
    }
    #[test]
    fn exact_routes_and_private_headers_only() {
        let c = client().unwrap();
        for (p, id, post, get, header) in MATRIX {
            let v = input(id);
            for (turn, url, method) in [(None, get, "GET"), (Some((id, &v)), post, "POST")] {
                let r = request(&c, p, FIXTURE, turn).unwrap();
                assert_eq!(r.url().as_str(), url);
                assert_eq!(r.method(), method);
                assert_eq!(
                    r.timeout(),
                    Some(&Duration::from_secs(if method == "GET" { 20 } else { 100 }))
                );
                assert_eq!(r.url().port_or_known_default(), Some(443));
                assert!(r.headers()[header].is_sensitive());
                assert!(!format!("{r:?}").contains(FIXTURE));
                assert!(!r.headers().contains_key("cookie"));
                assert!(!r.headers().contains_key("referer"));
                if p == "Anthropic" {
                    assert_eq!(r.headers()["anthropic-version"], "2023-06-01");
                }
                if let Some(b) = r.body() {
                    let body = std::str::from_utf8(b.as_bytes().unwrap()).unwrap();
                    assert!(!body.contains(FIXTURE));
                    assert!(body.contains("public goal"));
                } else {
                    assert_eq!(method, "GET");
                }
            }
        }
    }
    #[test]
    fn provider_specific_text_requests_are_reconstructed() {
        for (p, id, ..) in MATRIX {
            let mut v = input(id);
            v["json_schema"] = json!({"type":"object","description":"do not send"});
            let data = one_turn(p, id, &v).unwrap();
            assert!(!data.to_string().contains("do not send"));
            assert!(data.get("seed").is_none() && data.get("temperature").is_none());
            assert!(data.get("tools").is_none() && data.get("previous_response_id").is_none());
            match p {
                "Anthropic" => assert_eq!(
                    data,
                    json!({"system":"Return JSON","model":id,"max_tokens":256,"stream":false,"messages":[{"role":"user","content":"public goal"}]})
                ),
                "Gemini" => assert_eq!(
                    data,
                    json!({"systemInstruction":{"parts":[{"text":"Return JSON"}]},"contents":[{"role":"user","parts":[{"text":"public goal"}]}],"generationConfig":{"maxOutputTokens":256,"candidateCount":1,"responseMimeType":"application/json"}})
                ),
                "OpenAI" => assert_eq!(
                    data,
                    json!({"model":id,"stream":false,"store":false,"messages":v["messages"],"max_completion_tokens":256,"response_format":{"type":"json_object"}})
                ),
                "OpenRouter" => {
                    assert_eq!(
                        data["provider"],
                        json!({"data_collection":"deny","allow_fallbacks":false,"zdr":true})
                    );
                    assert_eq!(data["plugins"], json!([{"id":"web","enabled":false}]));
                    assert_eq!(data["model"], id);
                }
                _ => unreachable!(),
            }
        }
    }
    #[test]
    fn no_raw_http_controls_or_context_expansion() {
        for (p, id, ..) in MATRIX {
            for field in [
                "url",
                "host",
                "proxy",
                "store",
                "tools",
                "tool_choice",
                "plugins",
                "previous_response_id",
                "file",
                "thread_id",
                "headers",
                "models",
                "extra_body",
                "user",
                "metadata",
                "web_search_options",
                "modalities",
            ] {
                let mut v = input(id);
                v[field] = json!("private");
                assert!(one_turn(p, id, &v).is_err(), "{field}");
            }
            for (index, mutated) in [
                ("/messages/0/role", json!("assistant")),
                ("/messages/1/content", json!([{"type":"file"}])),
                ("/messages/1/content", json!("x".repeat(32769))),
                ("/max_tokens", json!(4097)),
                ("/max_tokens", json!(0)),
                ("/model", json!("unknown")),
                ("/stream", json!(true)),
            ] {
                let mut v = input(id);
                *v.pointer_mut(index).unwrap() = mutated;
                assert!(one_turn(p, id, &v).is_err(), "{index}");
            }
            let mut v = input(id);
            v["messages"][1]["name"] = json!("extra");
            assert!(one_turn(p, id, &v).is_err());
            let mut v = input(id);
            v["messages"]
                .as_array_mut()
                .unwrap()
                .push(json!({"role":"user","content":"history"}));
            assert!(one_turn(p, id, &v).is_err());
        }
    }
    #[test]
    fn credentials_and_automatic_routes_cannot_cross_account_boundaries() {
        for header in [
            "Bearer synthetic_auth_unit_test",
            "Authorization: Basic U3ludGhldGljVGVzdA==",
            "x-api-key: synthetic_auth_unit_test",
            "AQ.fake_auth_unit_test",
            "-----BEGIN EC PRIVATE KEY-----",
        ] {
            let mut turn = input("gpt-text");
            turn["messages"][1]["content"] = json!(header);
            assert!(one_turn("OpenAI", "gpt-text", &turn).is_err());
        }
        for misplaced in [
            "ghp_fixture_not_a_real_secret",
            "sk_live_unit_test_not_real",
            "AKIA000000NOTREAL123",
        ] {
            assert!(check_key("OpenAI", misplaced).is_err());
            assert!(model("OpenAI", misplaced).is_err());
            let mut turn = input("gpt-text");
            turn["messages"][1]["content"] = json!(format!("Review {misplaced} safely"));
            assert!(one_turn("OpenAI", "gpt-text", &turn).is_err());
        }
        let store = Store::from([("OpenAI".into(), Arc::new(Zeroizing::new(FIXTURE.into())))]);
        assert!(distinct_provider(&store, "Gemini", FIXTURE).is_err());
        assert!(distinct_provider(&store, "OpenAI", FIXTURE).is_ok());
        assert!(model("OpenRouter", "vendor/auto:free").is_err());
        assert!(model("OpenAI", "AUTO").is_err());
        assert!(!sensitive(
            "Explain a task-specific API key format without giving a key."
        ));
    }
    #[test]
    fn reject_unsafe_routes_implicit_tools_or_account_confusion() {
        for (p, id, ..) in MATRIX {
            for tail in [
                "?key=x",
                "/../x",
                "\\evil",
                "%2f",
                "@example.org",
                ":online",
                "\r\n",
                "#",
                " ",
                "/x",
                ":443",
                "-search-preview",
            ] {
                assert!(model(p, &format!("{id}{tail}")).is_err(), "{p} {tail}");
            }
            assert!(check_key(p, "invalid\r\nsecond: injected").is_err());
        }
        for (p, id) in [
            ("OpenRouter", "openrouter/auto"),
            ("OpenRouter", "perplexity/sonar"),
            ("OpenRouter", "vendor/auto"),
            ("Gemini", "models/gemini-1"),
            ("OpenAI", "o3-deep-research"),
            ("OpenAI", "sk-proj-noncredential"),
            ("https://x", "test"),
            ("Local API", "gpt-text"),
        ] {
            assert!(model(p, id).is_err());
        }
        assert!(model("OpenRouter", "vendor/text:free").is_ok());
        assert!(check_key("Gemini", "sk-ant-invalid_example").is_err());
        assert!(check_key("OpenAI", "sk-or-invalid_example").is_err());
    }
    #[test]
    fn catalogs_have_valid_unique_model_ids_only() {
        let v = json!({"data":[{"id":"gpt-text","email":"irrelevant"},{"id":"gpt-text"},{"id":"gpt-search"},{"id":"../id"},{}]});
        assert_eq!(catalog("OpenAI", &v).unwrap(), vec!["gpt-text"]);
        let v = json!({"models":[{"name":"models/gemini-text","supportedGenerationMethods":["generateContent"]},{"name":"models/gemini-embed","supportedGenerationMethods":["embedContent"]},{"name":"gemini-missing-prefix","supportedGenerationMethods":["generateContent"]}]});
        assert_eq!(catalog("Gemini", &v).unwrap(), vec!["gemini-text"]);
        assert!(catalog("OpenRouter", &json!({"data":[]})).is_err());
    }
    #[test]
    fn converts_only_complete_text() {
        let plain = json!({"choices":[{"finish_reason":"stop","message":{"role":"assistant","content":" done "}}]});
        for p in ["OpenAI", "OpenRouter"] {
            assert_eq!(answer(p, &plain).unwrap(), "done");
            let mut v = plain.clone();
            v["choices"][0]["finish_reason"] = json!("length");
            assert!(answer(p, &v).is_err());
            for (key, val) in [
                ("tool_calls", json!([{}])),
                ("refusal", json!("no")),
                ("content", json!("x".repeat(16001))),
                ("content", json!("x\0x")),
                ("content", json!(" ")),
            ] {
                let mut v = plain.clone();
                v["choices"][0]["message"][key] = val;
                assert!(answer(p, &v).is_err());
            }
        }
        let mut a = json!({"role":"assistant","stop_reason":"end_turn","content":[{"type":"thinking","thinking":"private"},{"type":"text","text":"done"}]});
        assert_eq!(answer("Anthropic", &a).unwrap(), "done");
        a["content"][0]["type"] = json!("tool_use");
        assert!(answer("Anthropic", &a).is_err());
        let mut g = json!({"candidates":[{"finishReason":"STOP","content":{"role":"model","parts":[{"thought":true,"text":"private"},{"text":"done"}]}}]});
        assert_eq!(answer("Gemini", &g).unwrap(), "done");
        g["candidates"][0]["groundingMetadata"] = json!({});
        assert!(answer("Gemini", &g).is_err());
    }
    #[test]
    fn bounded_decode_does_not_reflect_provider_secrets() {
        let raw = format!(r#"{{"reply":"{FIXTURE}"}}"#);
        for status in [200, 301, 302, 307, 400, 401, 402, 403, 404, 422, 429, 500] {
            let message = decode(status, raw.as_bytes(), LIMIT, FIXTURE).unwrap_err();
            assert!(!message.contains(FIXTURE));
        }
        assert!(decode(200, &b"{}"[..], 2, FIXTURE).is_ok());
        assert!(decode(200, &b"{}"[..], 1, FIXTURE).is_err());
        assert!(decode(200, &b"not json"[..], 40, FIXTURE).is_err());
    }

    static SESSION_TEST: Mutex<()> = Mutex::new(());
    const FIRST: &str = "old_fixture_credential_12345";
    const NEW: &str = "new_fixture_credential_12345";
    const P: &str = "OpenAI";
    const ID: &str = "gpt-text";
    fn set_key(base: &Path, p: &str, key: String, save: bool) -> Result<()> {
        stage(Some(base.into()), p, Zeroizing::new(key), save, false)?
            .commit(&AtomicBool::new(false))
    }
    fn load_key(base: &Path, p: &str) -> Result<()> {
        stage(
            Some(base.into()),
            p,
            Zeroizing::new(String::new()),
            false,
            true,
        )?
        .commit(&AtomicBool::new(false))
    }
    struct Fixture {
        _guard: MutexGuard<'static, ()>,
        root: PathBuf,
        target: PathBuf,
        old: Route,
        initial: Vec<u8>,
    }
    impl Fixture {
        fn new() -> Self {
            let _guard = SESSION_TEST.lock().unwrap();
            let root = std::env::temp_dir().join(audit::token());
            fs::create_dir(&root).unwrap();
            set_key(&root, P, FIRST.into(), true).unwrap();
            let target = path(&root, P).unwrap();
            let old = connect(&model(P, ID).unwrap()).unwrap();
            let initial = fs::read(&target).unwrap();
            Self {
                _guard,
                root,
                target,
                old,
                initial,
            }
        }
        fn candidate(&self, save: bool) -> PendingKey {
            stage(
                Some(self.root.clone()),
                P,
                Zeroizing::new(NEW.into()),
                save,
                false,
            )
            .unwrap()
        }
        fn retained(&self) {
            assert!(self.old.credential().unwrap().as_str() == FIRST);
            assert!(fs::read(&self.target).unwrap() == self.initial);
            assert_eq!(fs::read_dir(&self.root).unwrap().count(), 1);
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = lock_all();
            let _ = fs::remove_dir_all(&self.root);
        }
    }
    fn usable() -> Value {
        json!({"data":[{"id":ID}]})
    }
    #[test]
    fn candidate_not_installed_on_error_or_catalog_rejection() {
        let f = Fixture::new();
        let stop = AtomicBool::new(false);
        for code in [401, 403, 429, 503] {
            let err = f
                .candidate(true)
                .list_using(&stop, |_, key, _| {
                    f.retained();
                    decode(code, NEW.as_bytes(), LIMIT, key)
                })
                .unwrap_err();
            assert!(!err.contains(NEW));
            f.retained();
        }
        for body in [
            json!({}),
            json!({"data":[]}),
            json!({"data":[{"id":"../bad"}]}),
            json!({"data":[{"id":NEW}]}),
            json!({"data":[{"id":ID}],"error":"key rejected"}),
        ] {
            assert!(f
                .candidate(true)
                .list_using(&stop, |_, _, _| Ok(body))
                .is_err());
            f.retained();
        }
    }
    #[test]
    fn cancellation_before_and_after_catalog_never_replaces_keys() {
        let f = Fixture::new();
        let stop = AtomicBool::new(true);
        assert!(f
            .candidate(true)
            .list_using(&stop, |_, _, _| panic!("request must not run"))
            .is_err());
        stop.store(false, Ordering::SeqCst);
        assert!(f
            .candidate(true)
            .list_using(&stop, |_, key, s| {
                assert!(key == NEW);
                f.retained();
                s.store(true, Ordering::SeqCst);
                Ok(usable())
            })
            .is_err());
        f.retained();
    }
    #[test]
    fn manual_preflight_and_native_replacement_decision_are_transactional() {
        let f = Fixture::new();
        let stop = AtomicBool::new(false);
        for id in ["bad/model", NEW, &format!("gpt-{NEW}")] {
            assert!(f.candidate(true).manual(id, &stop, |_| panic!()).is_err());
            f.retained();
        }
        assert!(f
            .candidate(true)
            .manual(ID, &stop, |replace| {
                assert!(replace);
                Err("declined".into())
            })
            .is_err());
        f.retained();
        assert!(f
            .candidate(false)
            .manual(ID, &stop, |replace| {
                assert!(replace);
                stop.store(true, Ordering::SeqCst);
                Ok(())
            })
            .is_err());
        f.retained();
        stop.store(false, Ordering::SeqCst);
        f.candidate(false)
            .manual(ID, &stop, |replace| {
                assert!(replace);
                Ok(())
            })
            .unwrap();
        assert!(f.old.credential().is_err());
        assert!(fs::read(&f.target).unwrap() == f.initial);
    }
    #[test]
    fn stopped_session_or_changed_disk_cannot_be_resurrected() {
        let f = Fixture::new();
        let stop = AtomicBool::new(false);
        let saved = stage(
            Some(f.root.clone()),
            P,
            Zeroizing::new(String::new()),
            false,
            true,
        )
        .unwrap();
        assert!(saved
            .list_using(&stop, |_, _, _| {
                fs::write(&f.target, b"external update").unwrap();
                Ok(usable())
            })
            .is_err());
        assert!(fs::read(&f.target).unwrap() == b"external update");
        assert!(load_key(&f.root, P).is_err());
        assert!(f.old.credential().is_ok());
        fs::write(&f.target, &f.initial).unwrap();
        assert!(f
            .candidate(true)
            .list_using(&stop, |_, _, _| {
                lock_all()?;
                Ok(usable())
            })
            .is_err());
        assert!(f.old.credential().is_err());
        assert!(connect(&model(P, ID).unwrap()).is_err());
        assert!(fs::read(&f.target).unwrap() == f.initial);
    }
    #[test]
    fn locked_destination_preserves_session_and_dpapi_file() {
        let f = Fixture::new();
        let _pin = fs::OpenOptions::new()
            .read(true)
            .share_mode(1)
            .open(&f.target)
            .unwrap();
        let stop = AtomicBool::new(false);
        assert!(f
            .candidate(true)
            .list_using(&stop, |_, _, _| Ok(usable()))
            .is_err());
        f.retained();
        assert!(forget_key(&f.root, P).is_err());
        f.retained();
    }
    #[test]
    fn authenticated_catalog_promotes_only_the_reviewed_key() {
        let f = Fixture::new();
        let stop = AtomicBool::new(false);
        let ids = f
            .candidate(true)
            .list_using(&stop, |p, key, _| {
                assert_eq!(p, P);
                assert!(key == NEW);
                f.retained();
                Ok(usable())
            })
            .unwrap();
        assert_eq!(ids, vec![ID]);
        assert!(f.old.credential().is_err());
        let r = connect(&model(P, ID).unwrap()).unwrap();
        assert!(r.credential().unwrap().as_str() == NEW);
        lock_all().unwrap();
        load_key(&f.root, P).unwrap();
        assert!(
            connect(&model(P, ID).unwrap())
                .unwrap()
                .credential()
                .unwrap()
                .as_str()
                == NEW
        );
    }
    #[test]
    fn stale_saved_key_cannot_displace_an_active_override_on_failed_listing() {
        let f = Fixture::new();
        set_key(&f.root, P, NEW.into(), false).unwrap();
        let active = connect(&model(P, ID).unwrap()).unwrap();
        let saved = stage(
            Some(f.root.clone()),
            P,
            Zeroizing::new(String::new()),
            false,
            true,
        )
        .unwrap();
        let stop = AtomicBool::new(false);
        assert!(saved
            .list_using(&stop, |_, key, _| {
                assert!(key == FIRST);
                Err("unauthorized".into())
            })
            .is_err());
        assert!(active.credential().unwrap().as_str() == NEW);
        assert!(fs::read(&f.target).unwrap() == f.initial);
    }
    #[test]
    fn dpapi_session_override_and_revocation_are_local() {
        let _guard = SESSION_TEST.lock().unwrap();
        let base = std::env::temp_dir().join(audit::token());
        fs::create_dir(&base).unwrap();
        let p = "OpenAI";
        let m = model(p, "gpt-text").unwrap();
        let first = "synthetic_credential_for_unit_test";
        let second = "temporary_credential_for_unit_test";
        set_key(&base, p, first.into(), true).unwrap();
        let target = path(&base, p).unwrap();
        let ciphertext = fs::read(&target).unwrap();
        assert!(!ciphertext
            .windows(first.len())
            .any(|w| w == first.as_bytes()));
        let old = connect(&m).unwrap();
        let old_key = old.credential().unwrap();
        assert!(active(p, &old_key).is_ok());
        assert!(call(&old, input(&m.label), &AtomicBool::new(true)).is_err());
        set_key(&base, p, second.into(), false).unwrap();
        assert!(old.credential().is_err());
        assert!(active(p, &old_key).is_err());
        assert_eq!(fs::read(&target).unwrap(), ciphertext);
        let temp = connect(&m).unwrap();
        assert!(temp.credential().unwrap().as_str() == second);
        assert!(model(p, second).is_err());
        assert!(!serde_json::to_string(&m).unwrap().contains(second));
        let mut v = input(&m.label);
        v["messages"][1]["content"] = json!(second);
        assert!(one_turn(p, &m.label, &v).is_err());
        assert_eq!(saved(&base).unwrap(), vec![p]);
        lock_all().unwrap();
        assert!(temp.credential().is_err() && connect(&m).is_err());
        load_key(&base, p).unwrap();
        assert!(connect(&m).unwrap().credential().unwrap().as_str() == first);
        let swapped = path(&base, "Anthropic").unwrap();
        fs::copy(&target, &swapped).unwrap();
        assert!(load_key(&base, "Anthropic").is_err());
        fs::remove_file(swapped).unwrap();
        set_key(&base, p, second.into(), true).unwrap();
        load_key(&base, p).unwrap();
        assert!(connect(&m).unwrap().credential().unwrap().as_str() == second);
        forget_key(&base, p).unwrap();
        assert!(saved(&base).unwrap().is_empty() && connect(&m).is_err());
        fs::remove_dir(base).unwrap();
    }
}
