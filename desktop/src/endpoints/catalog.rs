// SPDX-License-Identifier: MIT
//! Retain only routing facts. Never import server-supplied prompts, paths,
//! templates, endpoint URLs or tool definitions.
use super::*;
use std::collections::HashSet;
use transport::{request, Resource::*};

pub(super) fn safe_id(s: &str) -> bool {
    (1..=180).contains(&s.len())
        && s.trim() == s
        && s.as_bytes()[0].is_ascii_alphanumeric()
        && !s.contains("..")
        && !s.contains("//")
        && !s.to_ascii_lowercase().contains("localhost:")
        && !s.contains("127.0.0.1:")
        && !s.contains("  ")
        && !s.ends_with('/')
        && !s.ends_with(':')
        && s.bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"-_./:+() ".contains(&b))
        && !online::sensitive(s)
}
fn remote(v: &Value) -> bool {
    [
        "remote_model",
        "remote_host",
        "external_provider",
        "provider_id",
        "external_model",
    ]
    .iter()
    .any(|k| !v[*k].is_null())
        || v["remote"] == true
        || v["cloud"] == true
}
fn positive(v: &Value) -> Option<u64> {
    v.as_u64().filter(|n| (1..=100_000_000).contains(n))
}
fn caps(v: &Value, name: &str) -> Option<bool> {
    v["capabilities"][name].as_bool().or_else(|| {
        v["capabilities"]
            .as_array()
            .map(|a| a.iter().any(|s| s == name))
    })
}
fn text_model(v: &Value) -> bool {
    if v["embedding"] == true
        || v["type"]
            .as_str()
            .is_some_and(|s| matches!(s, "embedding" | "image" | "decision" | "audio" | "video"))
    {
        return false;
    }
    if let Some(mods) = v["output_modalities"].as_array() {
        if !mods.iter().any(|m| m == "text") {
            return false;
        }
    }
    if let Some(c) = v["capabilities"].as_array() {
        if c.iter().any(|m| m == "embedding") && !c.iter().any(|m| m == "completion") {
            return false;
        }
    }
    true
}
fn rows<'a>(v: &'a Value, name: &str) -> Result<&'a [Value]> {
    v[name]
        .as_array()
        .filter(|r| r.len() <= 4096)
        .map(Vec::as_slice)
        .ok_or_else(|| UNSAFE.into())
}
pub(super) fn fetch(ep: Endpoint, key: &str, stop: &AtomicBool) -> Result<Vec<Item>> {
    let data = request(ep, key, Catalog, stop)?;
    let extra = match ep.kind {
        Kind::Ollama => request(ep, key, Running, stop)?,
        Kind::LlamaCpp => request(ep, key, Props, stop)?,
        _ => Value::Null,
    };
    parse(ep, key, &data, &extra)
}
fn parse(ep: Endpoint, key: &str, data: &Value, extra: &Value) -> Result<Vec<Item>> {
    let fields = match ep.kind {
        Kind::Ollama => ("models", "name"),
        Kind::LmStudio => ("models", "key"),
        _ => ("data", "id"),
    };
    let source = rows(data, fields.0)?;
    let processes = if ep.kind == Kind::Ollama {
        rows(extra, "models")?
    } else {
        &[]
    };
    let mut seen = HashSet::new();
    let mut out = Vec::new();
    let generation = crate::audit::token();
    for v in source {
        let Some(name) = v[fields.1].as_str() else {
            continue;
        };
        if !safe_id(name) || (!key.is_empty() && name.contains(key)) {
            continue;
        }
        if !seen.insert(name.to_ascii_lowercase()) {
            return Err(UNSAFE.into());
        }
        if remote(v) || !text_model(v) {
            continue;
        }
        let mut loaded = v["loaded"].as_bool();
        let mut vision = caps(v, "vision");
        let mut tools = caps(v, "tools").or_else(|| caps(v, "trained_for_tool_use"));
        let mut context =
            positive(&v["context_length"]).or_else(|| positive(&v["max_context_length"]));
        let mut identity = Value::Null;
        let mut quant = v["quant"].as_str();
        match ep.kind {
            Kind::Ollama => {
                if name.to_ascii_lowercase().contains("cloud")
                    || name.contains(' ')
                    || v["model"].as_str().is_some_and(|s| s != name)
                {
                    continue;
                }
                let Some(digest) = v["digest"]
                    .as_str()
                    .filter(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
                else {
                    continue;
                };
                let running = processes
                    .iter()
                    .find(|p| p["name"] == name || p["model"] == name);
                if running.is_some_and(|p| remote(p) || p["digest"] != digest) {
                    continue;
                }
                loaded = Some(running.is_some());
                if let Some(p) = running {
                    context = positive(&p["context_length"]).or(context)
                }
                quant = v["details"]["quantization_level"].as_str();
                identity = json!(digest);
            }
            Kind::LmStudio => {
                if v["type"] != "llm" {
                    continue;
                }
                let instances = rows(v, "loaded_instances")?;
                loaded = Some(instances.len() == 1);
                if let [instance] = instances {
                    let Some(id) = instance["id"].as_str().filter(|s| safe_id(s)) else {
                        continue;
                    };
                    context = positive(&instance["config"]["context_length"]).or(context);
                    identity = json!(id);
                }
                quant = v["quantization"]["name"]
                    .as_str()
                    .or_else(|| v["quantization"].as_str());
            }
            Kind::LlamaCpp => {
                if source.len() == 1 {
                    context = positive(&extra["default_generation_settings"]["n_ctx"]).or(context);
                    vision = extra["modalities"]["vision"].as_bool().or(vision);
                    tools = extra["chat_template_caps"]["supports_tools"]
                        .as_bool()
                        .or(tools);
                }
                if let Some(status) = v["status"]["value"].as_str() {
                    loaded = Some(status == "loaded")
                }
            }
            Kind::Unsloth => {
                if v["is_alias"] == true || v["alias_of"].is_string() {
                    continue;
                }
            }
            Kind::OpenAi => {}
        }
        let quant = quant
            .filter(|q| {
                q.len() <= 32
                    && q.bytes()
                        .all(|b| b.is_ascii_alphanumeric() || b"_.-".contains(&b))
                    && (key.is_empty() || !q.contains(key))
                    && !online::sensitive(q)
            })
            .map(str::to_owned);
        let identity = hash(crate::proof::bytes(&(
            ep.name(),
            ep.port,
            name,
            identity,
            &quant,
        ))?);
        let id = hash(format!("swarm.server.v1/{generation}/{identity}"));
        let facts = Facts {
            id: id.clone(),
            loaded,
            vision,
            tools,
            context,
            quant,
        };
        let model = Model {
            id,
            provider: ep.provider().into(),
            label: name.to_owned(),
            parts: 1,
            bytes: v["size"]
                .as_u64()
                .or_else(|| v["size_bytes"].as_u64())
                .unwrap_or(0)
                .min(1 << 50),
            path: if ep.kind == Kind::Ollama {
                PathBuf::new()
            } else {
                PathBuf::from(ep.port.to_string())
            },
        };
        if out.len() >= 256 {
            return Err("Too many text models. Narrow the server catalog first.".into());
        }
        out.push(Item {
            model,
            facts,
            identity,
        })
    }
    if out.is_empty() {
        return Err(UNAVAILABLE.into());
    }
    Ok(out)
}
pub(super) fn recheck(s: &Server, m: &Model, stop: &AtomicBool) -> Result<()> {
    let old = s.item(m)?;
    let catalog = fetch(s.ep, &s.key, stop)?;
    let current = catalog
        .iter()
        .find(|i| i.identity == old.identity)
        .ok_or(STALE)?;
    match s.ep.kind {
        Kind::Unsloth | Kind::LmStudio
            if old.facts.loaded != Some(true) || current.facts.loaded != Some(true) =>
        {
            return Err(STALE.into())
        }
        Kind::Ollama => {
            let detail = request(s.ep, &s.key, Show(&m.label), stop)?;
            if remote(&detail)
                || !text_model(&detail)
                || detail["capabilities"]
                    .as_array()
                    .is_some_and(|a| !a.iter().any(|v| v == "completion"))
                || (detail.get("capabilities").is_none() && !detail["details"].is_object())
                || detail["details"]["quantization_level"]
                    .as_str()
                    .zip(current.facts.quant.as_deref())
                    .is_some_and(|(a, b)| a != b)
            {
                return Err(STALE.into());
            }
        }
        _ => {}
    }
    Ok(())
}
