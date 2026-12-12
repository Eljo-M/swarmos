// SPDX-License-Identifier: MIT
use super::*;
use reqwest::{
    blocking::{Client, Request},
    header::{HeaderValue, AUTHORIZATION},
    redirect,
};
use std::{io::Read, sync::mpsc, thread};

const HTTP: &str =
    "The local model server did not return a usable response. Check its port and API.";
const AUTH: &str = "The server refused access. Check its API token and inference permissions.";
const LIMIT_REPLY: usize = 512 * 1024;
const LIMIT_META: usize = 2 * 1024 * 1024;
const NO_TEXT: &str = "No complete, usable text response from the selected server.";
pub(super) enum Resource<'a> {
    Catalog,
    Props,
    Running,
    Show(&'a str),
    Chat(Value),
}

fn build(ep: Endpoint, key: &str, method: Resource<'_>) -> Result<(Client, Request, usize)> {
    let (path, body) = match (ep.kind, method) {
        (Kind::Ollama, Resource::Catalog) => ("/api/tags", None),
        (Kind::Ollama, Resource::Running) => ("/api/ps", None),
        (Kind::Ollama, Resource::Show(name)) => {
            ("/api/show", Some(json!({"model":name,"verbose":false})))
        }
        (Kind::Ollama, Resource::Chat(v)) => ("/api/chat", Some(v)),
        (Kind::LmStudio, Resource::Catalog) => ("/api/v1/models", None),
        (Kind::LlamaCpp, Resource::Props) => ("/props", None),
        (_, Resource::Catalog) => ("/v1/models", None),
        (_, Resource::Chat(v)) => ("/v1/chat/completions", Some(v)),
        _ => return Err(BLOCKED.into()),
    };
    let inference = matches!(path, "/api/chat" | "/v1/chat/completions");
    let url = format!("http://127.0.0.1:{}{}", ep.port, path);
    let client = Client::builder()
        .http1_only()
        .no_proxy()
        .redirect(redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .connect_timeout(Duration::from_millis(1000))
        .timeout(Duration::from_secs(if inference { 150 } else { 10 }))
        .build()
        .map_err(|_| HTTP)?;
    let mut builder = if let Some(v) = body {
        client.post(&url).json(&v)
    } else {
        client.get(&url)
    };
    if !key.is_empty() {
        let text = Zeroizing::new(format!("Bearer {key}"));
        let mut header = HeaderValue::from_bytes(text.as_bytes()).map_err(|_| BAD_KEY)?;
        header.set_sensitive(true);
        builder = builder.header(AUTHORIZATION, header)
    }
    let req = builder
        .header("accept", "application/json")
        .build()
        .map_err(|_| HTTP)?;
    if req.url().as_str() != url {
        return Err(BLOCKED.into());
    }
    Ok((
        client,
        req,
        if inference { LIMIT_REPLY } else { LIMIT_META },
    ))
}
fn decode(r: reqwest::blocking::Response, max: usize) -> Result<Value> {
    match r.status().as_u16() {
        200 => {}
        401 | 403 => return Err(AUTH.into()),
        _ => return Err(HTTP.into()),
    }
    if r.content_length().is_some_and(|n| n > max as u64) {
        return Err(HTTP.into());
    }
    let mut data = Zeroizing::new(Vec::new());
    r.take(max as u64 + 1)
        .read_to_end(&mut data)
        .map_err(|_| HTTP)?;
    if data.len() > max {
        return Err(HTTP.into());
    }
    let value: Value = serde_json::from_slice(&data).map_err(|_| HTTP)?;
    if !value.is_object() || !value["error"].is_null() || !value["errors"].is_null() {
        return Err(HTTP.into());
    }
    Ok(value)
}
pub(super) fn request(
    ep: Endpoint,
    key: &str,
    resource: Resource<'_>,
    stop: &AtomicBool,
) -> Result<Value> {
    running(stop)?;
    let (client, req, limit) = build(ep, key, resource)?;
    running(stop)?;
    let (tx, rx) = mpsc::channel();
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = cancelled.clone();
    thread::Builder::new()
        .spawn(move || {
            if !flag.load(Ordering::SeqCst) {
                let result = client
                    .execute(req)
                    .map_err(|_| HTTP.into())
                    .and_then(|r| decode(r, limit));
                let _ = tx.send(result);
            }
        })
        .map_err(|_| HTTP)?;
    loop {
        if stop.load(Ordering::SeqCst) {
            cancelled.store(true, Ordering::SeqCst);
            return Err(STOPPED.into());
        }
        match rx.recv_timeout(Duration::from_millis(60)) {
            Ok(v) => {
                running(stop)?;
                return v;
            }
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return Err(HTTP.into()),
        }
    }
}
fn only(v: &Value, allowed: &[&str]) -> bool {
    v.as_object()
        .is_some_and(|o| o.keys().all(|k| allowed.contains(&k.as_str())))
}
fn tokens(v: &Value) -> bool {
    v.as_u64().is_some_and(|n| (1..=4096).contains(&n))
}
fn knobs(v: &Value) -> bool {
    v["temperature"]
        .as_f64()
        .is_some_and(|t| (0.0..=2.0).contains(&t))
        && (v.get("seed").is_none() || v["seed"].is_u64())
}
pub(super) fn check(m: &Model, v: &Value, kind: Kind) -> Result<()> {
    let messages = v["messages"]
        .as_array()
        .filter(|a| a.len() == 2)
        .ok_or(BLOCKED)?;
    for (msg, role) in messages.iter().zip(["system", "user"]) {
        if msg["role"] != role
            || !only(msg, &["role", "content"])
            || !msg["content"]
                .as_str()
                .is_some_and(|s| !s.trim().is_empty() && s.len() <= 32768 && !s.contains('\0'))
        {
            return Err(BLOCKED.into());
        }
    }
    let valid = if kind == Kind::Ollama {
        only(v, &["model", "stream", "messages", "options", "format"])
            && only(&v["options"], &["num_predict", "temperature", "seed"])
            && tokens(&v["options"]["num_predict"])
            && knobs(&v["options"])
            && (v.get("format").is_none() || v["format"]["type"] == "object")
    } else {
        only(
            v,
            &[
                "model",
                "stream",
                "messages",
                "temperature",
                "seed",
                "max_tokens",
                "response_format",
            ],
        ) && tokens(&v["max_tokens"])
            && knobs(v)
            && (v.get("response_format").is_none()
                || v["response_format"] == json!({"type":"json_object"}))
    };
    let body = Zeroizing::new(v.to_string());
    if !valid
        || v["model"] != m.label
        || v["stream"] != false
        || body.len() > 98304
        || online::sensitive(&body)
        || messages
            .iter()
            .any(|msg| online::sensitive(msg["content"].as_str().unwrap_or_default()))
    {
        return Err(BLOCKED.into());
    }
    Ok(())
}
fn text(v: &Value, kind: Kind) -> Result<String> {
    if !v["remote_model"].is_null() || !v["remote_host"].is_null() {
        return Err(NO_TEXT.into());
    }
    let m = if kind == Kind::Ollama {
        if v["done"] != true || (!v["done_reason"].is_null() && v["done_reason"] != "stop") {
            return Err(NO_TEXT.into());
        }
        &v["message"]
    } else {
        let choices = v["choices"]
            .as_array()
            .filter(|r| r.len() == 1)
            .ok_or(NO_TEXT)?;
        if choices[0]["finish_reason"] != "stop" {
            return Err(NO_TEXT.into());
        }
        &choices[0]["message"]
    };
    if m["role"] != "assistant"
        || (!m["tool_calls"].is_null() && m["tool_calls"] != json!([]))
        || !m["function_call"].is_null()
        || !m["refusal"].is_null()
    {
        return Err(NO_TEXT.into());
    }
    let t = m["content"].as_str().ok_or(NO_TEXT)?.trim();
    if t.is_empty() || t.len() > 16000 || t.contains('\0') || online::sensitive(t) {
        return Err(NO_TEXT.into());
    }
    Ok(t.to_owned())
}
pub(super) fn complete(s: &Server, v: Value, stop: &AtomicBool) -> Result<String> {
    let reply = request(s.ep, &s.key, Resource::Chat(v), stop)?;
    text(&reply, s.ep.kind)
}
