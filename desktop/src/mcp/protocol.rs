// SPDX-License-Identifier: MIT
//! One MCP transport per discovery or approved action. No prompts, resources,
//! sampling, roots, extensions, browser login or server-initiated callbacks.
use super::*;
use serde_json::json;
use std::collections::BTreeSet;
use std::time::{Duration, Instant};

pub(super) const MODERN: &str = "2026-07-28";
pub(super) const LEGACY: &str = "2025-11-25";
const MALFORMED: &str = "Unexpected MCP response. Check the selected protocol and server.";
const INVALID: &str = "Unable to verify the MCP tool list. No tool was called.";
const UNCERTAIN: &str =
    "The server may have received this action. Check the connected app before retrying.";
const CLIENT: &str = "SwarmOS";
const MAX_PAGES: usize = 8;

enum Wire {
    Http(http::Transport),
    Local(stdio::Transport, TemporaryFolder),
}
struct TemporaryFolder(PathBuf);
impl Drop for TemporaryFolder {
    fn drop(&mut self) {
        // Never recursively delete anything a connected program wrote.
        let _ = std::fs::remove_dir(&self.0);
    }
}
pub(super) struct Session {
    wire: Wire,
    id: u64,
    started: Instant,
    version: String,
}
impl Session {
    pub(super) fn open(
        target: &Target,
        base: &Path,
        modern: bool,
        stop: &AtomicBool,
    ) -> Result<Self> {
        if stop.load(Ordering::SeqCst) {
            return Err("Stopped before discovery.".into());
        }
        let wire = match target {
            Target::Http(url) => {
                let mut h = http::Transport::open(url).map_err(|_| "Invalid MCP URL.")?;
                h.set_version(if modern { MODERN } else { LEGACY });
                Wire::Http(h)
            }
            Target::Program(spec, pin) => {
                crate::audit::directory(base)?;
                let path = base.join(format!("mcp-process-{}", crate::audit::token()));
                std::fs::create_dir(&path)
                    .map_err(|_| "Unable to prepare an empty MCP working directory.")?;
                let guard = TemporaryFolder(path);
                let w = stdio::Transport::open(spec, pin, &guard.0, stop).map_err(|_| {
                    "The approved local program changed or could not be started. Reconnect it."
                })?;
                Wire::Local(w, guard)
            }
        };
        Ok(Self {
            wire,
            id: 0,
            started: Instant::now(),
            version: if modern { MODERN } else { LEGACY }.into(),
        })
    }
    fn exchange(&mut self, req: &Value, stop: &AtomicBool) -> Result<Option<Value>> {
        if stop.load(Ordering::SeqCst) || self.started.elapsed() > Duration::from_secs(75) {
            return Err("MCP session stopped or timed out.".into());
        }
        match &mut self.wire {
            Wire::Http(h) => h.exchange(req, stop),
            Wire::Local(s, guard) => {
                let _ = &guard.0;
                s.exchange(req, stop)
            }
        }
        .map_err(|_| {
            "MCP connection failed or interrupted. Check the server address and protocol.".into()
        })
    }
    fn client() -> Value {
        json!({"name":CLIENT,"version":env!("CARGO_PKG_VERSION")})
    }
    fn request(&mut self, method: &str, mut params: Value, stop: &AtomicBool) -> Result<Value> {
        self.id += 1;
        if self.version == MODERN {
            params["_meta"] = json!({"io.modelcontextprotocol/protocolVersion":MODERN,
                "io.modelcontextprotocol/clientInfo":Self::client(),
                "io.modelcontextprotocol/clientCapabilities":{}});
        }
        let req = json!({"jsonrpc":"2.0","id":self.id,"method":method,"params":params});
        let mut response = self.exchange(&req, stop)?.ok_or(MALFORMED)?;
        if response["jsonrpc"] != "2.0"
            || response["id"] != self.id
            || response.get("method").is_some()
        {
            return Err(MALFORMED.into());
        }
        if response.get("error").is_some() {
            return Err("The MCP server rejected this request.".into());
        }
        let result = response["result"].take();
        if !result.is_object()
            || result.get("inputRequests").is_some()
            || result.get("requestState").is_some()
            || (self.version == MODERN && result["resultType"] != "complete")
            || result.get("resultType").is_some_and(|v| v != "complete")
        {
            return Err(MALFORMED.into());
        }
        Ok(result)
    }
    fn handshake(&mut self, stop: &AtomicBool) -> Result<Value> {
        if self.version == MODERN {
            let info = self.request("server/discover", json!({}), stop)?;
            if !info["supportedVersions"]
                .as_array()
                .is_some_and(|v| v.iter().any(|x| x == MODERN))
                || !info["capabilities"]["tools"].is_object()
            {
                return Err("This server does not offer MCP tools for this protocol.".into());
            }
            return Ok(info["_meta"]["io.modelcontextprotocol/serverInfo"].clone());
        }
        let info = self.request(
            "initialize",
            json!({"protocolVersion":LEGACY,"capabilities":{},"clientInfo":Self::client()}),
            stop,
        )?;
        let returned = info["protocolVersion"].as_str().ok_or(MALFORMED)?;
        if !matches!(returned, LEGACY | "2025-06-18" | "2025-03-26")
            || !info["capabilities"]["tools"].is_object()
            || !info["serverInfo"].is_object()
        {
            return Err(
                "Use a compatible 2025 MCP server offering tools, or select the 2026 protocol."
                    .into(),
            );
        }
        if let Wire::Http(ref mut h) = self.wire {
            h.set_version(returned)
        }
        self.version = returned.to_string();
        if self
            .exchange(
                &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                stop,
            )?
            .is_some()
        {
            return Err(MALFORMED.into());
        }
        Ok(info["serverInfo"].clone())
    }
    pub(super) fn discover(&mut self, stop: &AtomicBool) -> Result<Discovery> {
        let identity = self.handshake(stop)?;
        let mut seen = BTreeSet::new();
        let mut cursors = BTreeSet::new();
        let mut entries = BTreeMap::<String, String>::new();
        let mut tools = Vec::new();
        let mut args = json!({});
        let mut total = 0;
        for page in 0..MAX_PAGES {
            let list = self.request("tools/list", args.clone(), stop)?;
            let items = list["tools"].as_array().ok_or(INVALID)?;
            for item in items {
                let name = item["name"].as_str().ok_or(INVALID)?;
                if !tool_name(name) || !seen.insert(name.to_ascii_lowercase()) || seen.len() > 256 {
                    return Err(INVALID.into());
                }
                let raw = bytes(item)?;
                total += raw.len();
                if total > 512 * 1024 {
                    return Err(INVALID.into());
                }
                entries.insert(name.to_owned(), hash(&raw));
                // Descriptions and annotations are untrusted. Only a small text
                // excerpt is shown in the UI. They never enter the model prompt.
                if raw.len() > 65536
                    || schema::check(&item["inputSchema"]).is_err()
                    || item["execution"]["taskSupport"] == "required"
                {
                    continue;
                }
                let description = item["description"]
                    .as_str()
                    .unwrap_or("")
                    .chars()
                    .filter(|c| safe_char(*c))
                    .take(400)
                    .collect();
                tools.push(Tool {
                    name: name.to_owned(),
                    description,
                    input_schema: item["inputSchema"].clone(),
                });
            }
            match list.get("nextCursor") {
                None => break,
                Some(v) => {
                    let next = v
                        .as_str()
                        .filter(|s| !s.is_empty() && s.len() <= 1024 && s.chars().all(safe_char))
                        .ok_or(INVALID)?;
                    if page + 1 == MAX_PAGES || !cursors.insert(next.to_owned()) {
                        return Err(INVALID.into());
                    }
                    args = json!({"cursor":next})
                }
            }
        }
        if tools.is_empty() {
            return Err("No supported MCP tools. Choose a server with typed object inputs and text or JSON results.".into());
        }
        tools.sort_by(|a, b| a.name.cmp(&b.name));
        let pin = hash(bytes(&(
            "mcp-catalog-v1",
            &self.version,
            &identity,
            &entries,
        ))?);
        Ok(Discovery {
            version: self.version.clone(),
            pin,
            skipped: entries.len() - tools.len(),
            tools,
        })
    }
    pub(super) fn call(
        mut self,
        b: &Summary,
        stop: &AtomicBool,
    ) -> Result<(crate::work_products::Product, Option<String>)> {
        let result = self
            .request(
                "tools/call",
                json!({"name":b.tool,"arguments":b.arguments}),
                stop,
            )
            .map_err(|_| UNCERTAIN)?;
        if result.get("isError").is_some_and(|x| x != false) {
            return Err(
                "The tool reported an error. Inspect the app before attempting anything else."
                    .into(),
            );
        }
        let raw = bytes(&result)?;
        let record = hash(raw);
        let product=extract(&result).map_err(|_|"The server returned unsupported content. Check the app, as the action may already be complete.")?;
        Ok((product, Some(record)))
    }
}

fn extract(result: &Value) -> Result<crate::work_products::Product> {
    let chunks = result["content"].as_array().ok_or(MALFORMED)?;
    if chunks.len() > 128 {
        return Err(MALFORMED.into());
    }
    let mut safe = Vec::new();
    for chunk in chunks {
        if chunk["type"] != "text" {
            return Err(MALFORMED.into());
        }
        let text = chunk["text"].as_str().ok_or(MALFORMED)?;
        safe.push(text)
    }
    let structured = result.get("structuredContent");
    if structured.is_some_and(|v| !v.is_object()) || safe.is_empty() && structured.is_none() {
        return Err(MALFORMED.into());
    }
    // No MIME rendering, web navigation, URI expansion or downstream agent context.
    let doc = json!({"text":safe, "structuredContent":structured});
    let mut pretty = serde_json::to_string_pretty(&doc).map_err(|_| MALFORMED)?;
    if pretty.len() > 256 * 1024 || !pretty.chars().all(|c| safe_char(c) || c == '\n') {
        return Err(MALFORMED.into());
    }
    let text = if pretty.encode_utf16().count() > 15000 {
        format!(
            "{} …\n\nPreview truncated. Open the saved JSON to inspect all fields.",
            pretty.chars().take(7200).collect::<String>()
        )
    } else {
        pretty.clone()
    };
    pretty.push('\n');
    Ok(crate::work_products::Product {
        bytes: pretty.into_bytes(),
        text,
        extension: "json",
    })
}
