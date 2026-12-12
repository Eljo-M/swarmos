// SPDX-License-Identifier: MIT
//! A single approved MCP endpoint. No redirects, proxy, ambient authentication,
//! server-initiated actions, background subscriptions or automatic tool retries.
//! https://modelcontextprotocol.io/specification/2025-11-25/basic/transports
//! https://modelcontextprotocol.io/specification/2026-07-28/basic/transports/streamable-http
use anyhow::{anyhow, bail, ensure, Result};
use base64::{engine::general_purpose::STANDARD, Engine as _};
use reqwest::{
    blocking::{Client, Response},
    header::{HeaderMap, HeaderValue},
    Url,
};
use serde_json::Value;
use std::{
    io::{BufReader, Read},
    net::{IpAddr, SocketAddr, ToSocketAddrs},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    thread,
    time::{Duration, Instant},
};

const MAX: usize = 512 * 1024;
const TIME: Duration = Duration::from_secs(45);
const INVALID: &str =
    "Choose a loopback HTTP or public HTTPS MCP endpoint without secrets or URL parameters.";
const FAILURE: &str = "The MCP connection failed. Reconnect before continuing.";
const PROTOCOL: &str = "Invalid or unexpected MCP response.";
const CLOSED: &str = "This MCP session ended. Reconnect before continuing.";
const SESSION: &str = "mcp-session-id";
const MODERN: &str = "2026-07-28";
const VERSIONS: [&str; 4] = ["2025-11-25", "2025-06-18", "2025-03-26", MODERN];

// Limit HTTPS to public addresses. Treat special-use and transition prefixes
// conservatively, including IPv4 mappings, NAT64, Teredo and 6to4.
pub(crate) fn public(ip: IpAddr) -> bool {
    match ip {
        IpAddr::V4(v) => !matches!(
            v.octets(),
            [0 | 10 | 127 | 224..=255, ..]
                | [100, 64..=127, ..]
                | [169, 254, ..]
                | [172, 16..=31, ..]
                | [192, 0, 0 | 2, _]
                | [192, 88, 99, _]
                | [192, 168, ..]
                | [198, 18 | 19, ..]
                | [198, 51, 100, _]
                | [203, 0, 113, _]
        ),
        IpAddr::V6(v) => {
            let [a, b, ..] = v.segments();
            (0x2000..=0x3fff).contains(&a)
                && !matches!(
                    (a, b),
                    (0x2001, 0..=0x1ff | 0xdb8) | (0x2002, _) | (0x3fff, 0..=0xfff)
                )
        }
    }
}
pub(crate) fn safe_domain(host: &str) -> bool {
    let suffix = host.rsplit('.').next().unwrap_or("");
    host.len() <= 253
        && host.contains('.')
        && suffix.len() >= 2
        && suffix.bytes().all(|b| b.is_ascii_alphabetic())
        && !matches!(
            suffix,
            "localhost"
                | "local"
                | "internal"
                | "localdomain"
                | "arpa"
                | "home"
                | "lan"
                | "onion"
                | "invalid"
                | "test"
        )
        && host.split('.').all(|label| {
            (1..=63).contains(&label.len())
                && !label.starts_with('-')
                && !label.ends_with('-')
                && label
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b == b'-')
        })
}
fn safe_path(path: &str) -> bool {
    if path.is_empty() {
        return true;
    }
    let parts = path.trim_end_matches('/').split('/');
    !path.contains("//")
        && parts.into_iter().all(|part| {
            let lower = part.to_ascii_lowercase();
            (1..=24).contains(&part.len())
                && part.as_bytes()[0].is_ascii_alphanumeric()
                && part
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
                && !part.ends_with('.')
                && !part.contains("..")
                && ![
                    "sk-",
                    "sk_",
                    "key-",
                    "key_",
                    "aiza",
                    "ghp_",
                    "github_pat_",
                    "akia",
                    "eyj",
                    "token",
                    "secret",
                    "api-key",
                    "apikey",
                    "bearer",
                ]
                .iter()
                .any(|s| lower.starts_with(s))
                && !(part.len() >= 16
                    && (part.bytes().all(|b| b.is_ascii_alphanumeric())
                        || (part.bytes().any(|b| b.is_ascii_digit())
                            && part.bytes().any(|b| b.is_ascii_alphabetic()))))
        })
}
fn literal(url: &Url) -> Option<IpAddr> {
    url.host_str()?.trim_matches(['[', ']']).parse().ok()
}
/// Strict offline normalization. DNS is deferred until an authorized exchange.
pub fn validate(endpoint: &str) -> Result<String> {
    ensure!(
        endpoint.len() <= 512
            && endpoint.bytes().all(|b| b.is_ascii_graphic())
            && !endpoint.contains(['\\', '@', '?', '#', '%']),
        INVALID
    );
    let (_, rest) = endpoint.split_once("://").ok_or_else(|| anyhow!(INVALID))?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    ensure!(
        !authority.is_empty()
            && !authority.ends_with(':')
            && !path.starts_with('/')
            && safe_path(path),
        INVALID
    );
    let mut url = Url::parse(endpoint).map_err(|_| anyhow!(INVALID))?;
    let host = url.host_str().ok_or_else(|| anyhow!(INVALID))?;
    let port = url
        .port_or_known_default()
        .filter(|v| *v > 0)
        .ok_or_else(|| anyhow!(INVALID))?;
    // Reject noncanonical IPv4 aliases such as octal, 127.1 or decimal dwords.
    ensure!(
        authority.eq_ignore_ascii_case(&format!("{host}:{port}"))
            || (url.port().is_none() && authority.eq_ignore_ascii_case(host)),
        INVALID
    );
    match (url.scheme(), literal(&url)) {
        ("http", Some(ip)) if ip.is_loopback() => (),
        ("http", None) if host == "localhost" => {
            url.set_host(Some("127.0.0.1"))
                .map_err(|_| anyhow!(INVALID))?;
        }
        ("https", Some(ip)) if public(ip) => (),
        ("https", None) if safe_domain(host) => (),
        _ => bail!(INVALID),
    }
    ensure!(url.as_str().len() <= 512, INVALID);
    Ok(url.into())
}

fn checked_addresses(addrs: Vec<SocketAddr>) -> Result<Vec<SocketAddr>> {
    ensure!(
        (1..=64).contains(&addrs.len()) && addrs.iter().all(|a| public(a.ip())),
        INVALID
    );
    Ok(addrs)
}
fn client(url: &Url) -> Result<Client> {
    let mut builder = Client::builder()
        .no_proxy()
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .tls_backend_native()
        .tls_version_min(reqwest::tls::Version::TLS_1_2)
        .connect_timeout(Duration::from_secs(8))
        .timeout(TIME);
    if url.scheme() == "https" {
        builder = builder.https_only(true);
        if literal(url).is_none() {
            // Resolve once and pin all addresses on this Client. Preserve the
            // exact DNS name on the URL for Host and certificate validation.
            let host = url.host_str().ok_or_else(|| anyhow!(INVALID))?;
            let port = url
                .port_or_known_default()
                .ok_or_else(|| anyhow!(INVALID))?;
            let addresses = checked_addresses(
                (host, port)
                    .to_socket_addrs()
                    .map_err(|_| anyhow!(FAILURE))?
                    .take(65)
                    .collect(),
            )?;
            builder = builder.resolve_to_addrs(host, &addresses);
        }
    }
    builder.build().map_err(|_| anyhow!(FAILURE))
}

fn header<'a>(headers: &'a HeaderMap, key: &'static str) -> Result<Option<&'a HeaderValue>> {
    let mut all = headers.get_all(key).into_iter();
    let value = all.next();
    ensure!(all.next().is_none(), PROTOCOL);
    Ok(value)
}
fn session_id(
    headers: &HeaderMap,
    prior: Option<&HeaderValue>,
    init: bool,
) -> Result<Option<HeaderValue>> {
    if let Some(id) = header(headers, SESSION)? {
        ensure!(
            (1..=1024).contains(&id.as_bytes().len())
                && id.as_bytes().iter().all(u8::is_ascii_graphic),
            PROTOCOL
        );
        ensure!(init || Some(id) == prior, PROTOCOL);
        let mut id = id.clone();
        id.set_sensitive(true);
        return Ok(Some(id));
    }
    Ok(prior.cloned())
}

// Reject duplicate envelope members, including escaped spelling aliases.
// Never pass a response to the caller under a different ID or method.
fn message(bytes: &[u8], id: u64) -> Result<Option<Value>> {
    struct Envelope;
    impl<'de> serde::de::Visitor<'de> for Envelope {
        type Value = Value;
        fn expecting(&self, f: &mut std::fmt::Formatter) -> std::fmt::Result {
            f.write_str("an MCP response")
        }
        fn visit_map<M: serde::de::MapAccess<'de>>(
            self,
            mut m: M,
        ) -> std::result::Result<Value, M::Error> {
            let mut fields = serde_json::Map::new();
            while let Some((k, v)) = m.next_entry::<String, Value>()? {
                if fields.insert(k, v).is_some() {
                    return Err(serde::de::Error::custom("duplicate member"));
                }
            }
            Ok(Value::Object(fields))
        }
    }
    let mut de = serde_json::Deserializer::from_slice(bytes);
    let data =
        serde::Deserializer::deserialize_map(&mut de, Envelope).map_err(|_| anyhow!(PROTOCOL))?;
    de.end().map_err(|_| anyhow!(PROTOCOL))?;
    ensure!(data["jsonrpc"] == "2.0", PROTOCOL);
    if let Some(method) = data.get("method") {
        ensure!(
            data.get("id").is_none()
                && data.get("result").is_none()
                && data.get("error").is_none()
                && method
                    .as_str()
                    .is_some_and(|v| v.starts_with("notifications/"))
                && data.get("params").is_none_or(Value::is_object),
            PROTOCOL
        );
        // Notifications carry no authority, including progress and log data.
        return Ok(None);
    }
    ensure!(
        data["id"].as_u64() == Some(id) && data.get("params").is_none(),
        PROTOCOL
    );
    match (data.get("result"), data.get("error")) {
        (Some(v), None) if v.is_object() && v.get("inputRequests").is_none() => (),
        (None, Some(e)) if e["code"].as_i64().is_some() && e["message"].is_string() => (),
        _ => bail!(PROTOCOL),
    }
    Ok(Some(data))
}

fn events(reader: impl Read, id: u64, cancel: &AtomicBool) -> Result<Value> {
    // SSE permits CRLF, CR or LF and multiple data lines in one event.
    // Return as soon as a complete matching event is available, without
    // waiting for a long-lived server to close the underlying connection.
    let mut line = Vec::new();
    let mut data = Vec::new();
    let mut cr = false;
    let mut first = true;
    let mut count = 0;
    for (n, byte) in BufReader::new(reader.take((MAX + 1) as u64))
        .bytes()
        .enumerate()
    {
        ensure!(n < MAX && !cancel.load(Ordering::SeqCst), PROTOCOL);
        let b = byte.map_err(|_| anyhow!(FAILURE))?;
        if cr && b == b'\n' {
            cr = false;
            continue;
        }
        cr = b == b'\r';
        if !cr && b != b'\n' {
            line.push(b);
            continue;
        }
        let raw = std::str::from_utf8(&line).map_err(|_| anyhow!(PROTOCOL))?;
        let raw = if first {
            first = false;
            raw.trim_start_matches('\u{feff}')
        } else {
            raw
        };
        if raw.is_empty() {
            if !data.is_empty() {
                count += 1;
                ensure!(count <= 256, PROTOCOL);
                data.pop();
                if !data.is_empty() {
                    if let Some(v) = message(&data, id)? {
                        return Ok(v);
                    }
                }
                data.clear();
            }
        } else {
            let (field, value) = raw.split_once(':').unwrap_or((raw, ""));
            if field == "data" {
                data.extend_from_slice(value.strip_prefix(' ').unwrap_or(value).as_bytes());
                data.push(b'\n');
            }
        }
        line.clear();
    }
    bail!(PROTOCOL)
}

fn body(mut response: Response, id: Option<u64>, cancel: &AtomicBool) -> Result<Option<Value>> {
    ensure!(!cancel.load(Ordering::SeqCst), CLOSED);
    ensure!(
        response.content_length().is_none_or(|n| n <= MAX as u64),
        PROTOCOL
    );
    if response.status().as_u16() == 404 {
        bail!(CLOSED)
    }
    if matches!(response.status().as_u16(), 401 | 403) {
        bail!("MCP access denied. Automatic authentication is disabled.")
    }
    let Some(id) = id else {
        ensure!(
            response.status().as_u16() == 202
                && response.read(&mut [0u8; 1]).map_err(|_| anyhow!(FAILURE))? == 0,
            PROTOCOL
        );
        return Ok(None);
    };
    ensure!(response.status().as_u16() == 200, PROTOCOL);
    let mime = header(response.headers(), "content-type")?
        .and_then(|h| h.to_str().ok())
        .and_then(|s| s.split(';').next())
        .unwrap_or("")
        .trim();
    if mime.eq_ignore_ascii_case("text/event-stream") {
        return events(response, id, cancel).map(Some);
    }
    ensure!(mime.eq_ignore_ascii_case("application/json"), PROTOCOL);
    let mut bytes = Vec::new();
    response
        .take((MAX + 1) as u64)
        .read_to_end(&mut bytes)
        .map_err(|_| anyhow!(FAILURE))?;
    ensure!(bytes.len() <= MAX, PROTOCOL);
    let value = message(&bytes, id)?;
    ensure!(value.is_some(), PROTOCOL);
    Ok(value)
}

fn encoded_name(s: &str) -> Result<HeaderValue> {
    ensure!((1..=1024).contains(&s.len()), PROTOCOL);
    let plain = s.trim() == s
        && s.bytes()
            .all(|b| b.is_ascii_graphic() || b == b' ' || b == b'\t')
        && !(s.starts_with("=?base64?") && s.ends_with("?="));
    let text = if plain {
        s.to_owned()
    } else {
        format!("=?base64?{}?=", STANDARD.encode(s.as_bytes()))
    };
    let mut h = HeaderValue::from_bytes(text.as_bytes()).map_err(|_| anyhow!(PROTOCOL))?;
    h.set_sensitive(true);
    Ok(h)
}
fn modern_headers(method: &str, params: &Value) -> Result<HeaderMap> {
    let meta = &params["_meta"];
    ensure!(
        meta["io.modelcontextprotocol/protocolVersion"] == MODERN
            && meta["io.modelcontextprotocol/clientInfo"].is_object()
            && meta["io.modelcontextprotocol/clientCapabilities"].is_object(),
        PROTOCOL
    );
    ensure!(
        (1..=128).contains(&method.len()) && method.bytes().all(|b| b.is_ascii_graphic()),
        PROTOCOL
    );
    let mut h = HeaderMap::new();
    h.insert(
        "mcp-method",
        HeaderValue::from_bytes(method.as_bytes()).map_err(|_| anyhow!(PROTOCOL))?,
    );
    let name = match method {
        "tools/call" | "prompts/get" => Some(&params["name"]),
        "resources/read" => Some(&params["uri"]),
        _ => None,
    };
    if let Some(v) = name {
        h.insert(
            "mcp-name",
            encoded_name(v.as_str().ok_or_else(|| anyhow!(PROTOCOL))?)?,
        );
    }
    Ok(h)
}

pub struct Transport {
    url: Url,
    client: Option<Client>,
    session: Option<HeaderValue>,
    version: &'static str,
    closed: bool,
}
impl Transport {
    pub fn open(endpoint: &str) -> Result<Self> {
        let url = Url::parse(&validate(endpoint)?).map_err(|_| anyhow!(INVALID))?;
        Ok(Self {
            url,
            client: None,
            session: None,
            version: VERSIONS[0],
            closed: false,
        })
    }
    pub fn set_version(&mut self, v: &str) {
        if self.client.is_some() && (self.version == MODERN) != (v == MODERN) {
            self.closed = true;
            return;
        }
        match VERSIONS.iter().find(|&&version| version == v) {
            Some(version) => self.version = version,
            None => self.closed = true,
        }
    }
    pub fn exchange(&mut self, req: &Value, stop: &AtomicBool) -> Result<Option<Value>> {
        ensure!(!self.closed, CLOSED);
        let start = Instant::now();
        self.closed = true; // Fail closed after any ambiguous delivery.
        ensure!(!stop.load(Ordering::SeqCst), "Canceled.");
        ensure!(
            req["jsonrpc"] == "2.0" && req.get("result").is_none() && req.get("error").is_none(),
            PROTOCOL
        );
        let method = req["method"].as_str().ok_or_else(|| anyhow!(PROTOCOL))?;
        let id = match req.get("id") {
            Some(v) => Some(v.as_u64().ok_or_else(|| anyhow!(PROTOCOL))?),
            None => None,
        };
        ensure!(
            method.starts_with("notifications/") == id.is_none(),
            PROTOCOL
        );
        let init = method == "initialize";
        ensure!(!init || self.client.is_none(), CLOSED);
        let headers = if self.version == MODERN {
            ensure!(!init && id.is_some() && self.session.is_none(), PROTOCOL);
            modern_headers(method, &req["params"])?
        } else {
            HeaderMap::new()
        };
        let raw = serde_json::to_vec(req).map_err(|_| anyhow!(PROTOCOL))?;
        ensure!(raw.len() <= MAX, PROTOCOL);
        let url = self.url.clone();
        let version = self.version;
        let session = self.session.take();
        let client_before = self.client.take();
        let cancelled = Arc::new(AtomicBool::new(false));
        let cancel = cancelled.clone();
        let (tx, rx) = mpsc::channel();
        thread::Builder::new()
            .spawn(move || {
                let run = || -> Result<_> {
                    let client = match client_before {
                        Some(c) => c,
                        None => client(&url)?,
                    };
                    let mut request = client
                        .post(url)
                        .headers(headers)
                        .header("accept", "application/json, text/event-stream")
                        .header("content-type", "application/json")
                        .body(raw);
                    if !init {
                        request = request.header("mcp-protocol-version", version)
                    }
                    if let Some(token) = &session {
                        request = request.header(SESSION, token.clone())
                    }
                    let left = TIME
                        .checked_sub(start.elapsed())
                        .ok_or_else(|| anyhow!(FAILURE))?;
                    ensure!(!cancel.load(Ordering::SeqCst) && !left.is_zero(), FAILURE);
                    let response = request.timeout(left).send().map_err(|_| anyhow!(FAILURE))?;
                    let after = session_id(response.headers(), session.as_ref(), init)?;
                    let reply = body(response, id, &cancel)?;
                    Ok((client, after, reply))
                };
                let _ = tx.send(run());
            })
            .map_err(|_| anyhow!(FAILURE))?;
        loop {
            if stop.load(Ordering::SeqCst) || start.elapsed() >= TIME {
                cancelled.store(true, Ordering::SeqCst);
                bail!("MCP exchange canceled or timed out. A sent tool may still finish. Check its effects before reconnecting.");
            }
            match rx.recv_timeout(
                TIME.saturating_sub(start.elapsed())
                    .min(Duration::from_millis(35)),
            ) {
                Ok(value) => {
                    let (client, session, reply) = value?;
                    ensure!(
                        !stop.load(Ordering::SeqCst) && start.elapsed() < TIME,
                        CLOSED
                    );
                    self.client = Some(client);
                    self.session = session;
                    self.closed = false;
                    return Ok(reply);
                }
                Err(mpsc::RecvTimeoutError::Timeout) => (),
                Err(_) => bail!(FAILURE),
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;
    use std::{
        io::{BufRead, Write},
        net::TcpListener,
    };

    fn response(status: &str, headers: &str, body: &str) -> String {
        format!(
            "HTTP/1.1 {status}\r\nConnection: close\r\n{headers}Content-Length: {}\r\n\r\n{body}",
            body.len()
        )
    }
    fn json_reply(id: u64, headers: &str) -> String {
        response(
            "200 OK",
            &format!("Content-Type: application/json; charset=utf-8\r\n{headers}"),
            &json!({"jsonrpc":"2.0","id":id,"result":{}}).to_string(),
        )
    }

    // Local finite fixture. Each response corresponds to one observed POST.
    fn fixture(responses: Vec<String>) -> (Transport, thread::JoinHandle<Vec<(String, Value)>>) {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let endpoint = format!("http://{}/mcp", socket.local_addr().unwrap());
        let transport = Transport::open(&endpoint).unwrap();
        let handle = thread::spawn(move || {
            socket.set_nonblocking(true).unwrap();
            let mut captured = vec![];
            for response in responses {
                let start = Instant::now();
                let mut stream = loop {
                    if let Ok((s, _)) = socket.accept() {
                        break s;
                    }
                    assert!(start.elapsed() < Duration::from_secs(5), "missing POST");
                    thread::sleep(Duration::from_millis(2));
                };
                stream.set_nonblocking(false).unwrap();
                stream
                    .set_read_timeout(Some(Duration::from_secs(4)))
                    .unwrap();
                let mut reader = BufReader::new(&stream);
                let mut headers = String::new();
                loop {
                    assert!(reader.read_line(&mut headers).unwrap() > 0);
                    if headers.ends_with("\r\n\r\n") {
                        break;
                    }
                }
                let headers = headers.to_ascii_lowercase();
                assert!(headers.starts_with("post /mcp http/1.1\r\n"));
                assert!(headers.contains("accept: application/json, text/event-stream\r\n"));
                assert!(headers.contains("content-type: application/json\r\n"));
                for denied in [
                    "authorization:",
                    "cookie:",
                    "referer:",
                    "proxy-authorization:",
                ] {
                    assert!(!headers.contains(denied));
                }
                let n = headers
                    .lines()
                    .find_map(|l| l.strip_prefix("content-length: "))
                    .unwrap()
                    .parse::<usize>()
                    .unwrap();
                let mut bytes = vec![0; n];
                reader.read_exact(&mut bytes).unwrap();
                captured.push((headers, serde_json::from_slice(&bytes).unwrap()));
                stream.write_all(response.as_bytes()).unwrap();
            }
            captured
        });
        (transport, handle)
    }
    fn req(id: u64, method: &str) -> Value {
        json!({"jsonrpc":"2.0","method":method,"id":id,"params":{}})
    }
    fn modern(id: u64, method: &str) -> Value {
        let mut r = req(id, method);
        r["params"]["_meta"] = json!({"io.modelcontextprotocol/protocolVersion":MODERN,
            "io.modelcontextprotocol/clientInfo":{"name":"fixture","version":"1"},
            "io.modelcontextprotocol/clientCapabilities":{}});
        r
    }
    #[test]
    fn normalizes_only_clear_loopback_or_public_tls() {
        for (raw, want) in [
            ("http://[::1]:8811/mcp", "http://[::1]:8811/mcp"),
            ("http://127.0.0.1:8181/mcp/", "http://127.0.0.1:8181/mcp/"),
            ("HTTP://LOCALHOST:80", "http://127.0.0.1/"),
            (
                "https://MCP.Example.org:8443/v1/mcp",
                "https://mcp.example.org:8443/v1/mcp",
            ),
            ("https://example.org:443", "https://example.org/"),
        ] {
            assert_eq!(validate(raw).unwrap(), want);
        }
        for bad in [
            "http://example.org/mcp",
            "ftp://example.org",
            "http://127.1/mcp",
            "http://2130706433/mcp",
            "http://0177.0.0.1/",
            "http://127.0.0.1:0/",
            "http://[::ffff:127.0.0.1]/",
            "https://[::1]/",
            "https://localhost/",
            "https://box.local/mcp",
            "https://user:password@example.org/mcp",
            "https://@example.org/",
            "https://example.org/mcp?key=private",
            "https://example.org/mcp#fragment",
            "https://example.org//mcp",
            "https://example.org/../mcp",
            "https://example.org/mcp/%2e%2e",
            "https://example.org\\evil",
            "https://example.org/./mcp",
            "https://example.org/secret",
            "https://example.org/mcp/sk-test",
            "https://example.org/0123456789abcdef",
            "https://example.org//",
            "http://127.0.0.1/ \n",
        ] {
            assert!(validate(bad).is_err(), "{bad}");
        }
        assert!(validate(&format!("https://example.org/{}", "ok/".repeat(190))).is_err());
    }

    #[test]
    fn no_mixed_public_and_private_dns_sets() {
        let public_addr = "1.1.1.1:443".parse().unwrap();
        assert!(checked_addresses(vec![public_addr]).is_ok());
        assert!(checked_addresses(vec![]).is_err());
        for special in [
            "0.0.0.0",
            "127.0.0.1",
            "10.42.0.3",
            "172.16.0.1",
            "192.168.1.1",
            "100.64.0.1",
            "169.254.169.254",
            "198.18.0.1",
            "203.0.113.7",
            "255.255.255.255",
            "::1",
            "::ffff:1.1.1.1",
            "fc00::1",
            "fe80::1",
            "2001:db8::1",
            "2002::1",
            "64:ff9b::1",
        ] {
            let ip = special.parse::<IpAddr>().unwrap();
            assert!(checked_addresses(vec![public_addr, SocketAddr::new(ip, 443)]).is_err());
            assert!(validate(&format!("https://{}/mcp", SocketAddr::new(ip, 443))).is_err());
        }
    }
    #[test]
    fn legacy_negotiation_notifications_and_matching_sse() {
        let stream=concat!(": heartbeat\r\nid: ready\r\ndata:\r\n\r\n",
            "event: message\ndata: {\"jsonrpc\":\"2.0\",\"method\":\"notifications/progress\",\"params\":{}}\n\n",
            "data: {\"jsonrpc\":\"2.0\",\rdata: \"id\":2,\"result\":{\"tools\":[]}}\r\r");
        let (mut transport, handle) = fixture(vec![
            json_reply(
                1,
                "Mcp-Session-Id: fixture-77\r\nSet-Cookie: ambient=forbidden\r\n",
            ),
            response("202 Accepted", "", ""),
            response(
                "200 OK",
                "Content-Type: text/event-stream; charset=utf-8\r\n",
                stream,
            ),
        ]);
        let stop = AtomicBool::new(false);
        let reply = transport
            .exchange(&req(1, "initialize"), &stop)
            .unwrap()
            .unwrap();
        assert_eq!(reply["id"], 1);
        transport.set_version("2025-06-18");
        let note = json!({"jsonrpc":"2.0","method":"notifications/initialized"});
        assert_eq!(transport.exchange(&note, &stop).unwrap(), None);
        let answer = transport
            .exchange(&req(2, "tools/list"), &stop)
            .unwrap()
            .unwrap();
        assert_eq!(answer["result"]["tools"], json!([]));
        let sent = handle.join().unwrap();
        assert_eq!(sent[1].1, note);
        assert!(!sent[0].0.contains("mcp-session-id"));
        for (headers, _) in &sent[1..] {
            assert!(headers.contains("mcp-session-id: fixture-77\r\n"));
            assert!(headers.contains("mcp-protocol-version: 2025-06-18\r\n"));
            assert!(!headers.contains("mcp-method:"));
        }
    }
    #[test]
    fn stateless_headers_exact_metadata_without_session() {
        let (mut t, h) = fixture(vec![json_reply(1, ""), json_reply(2, "")]);
        t.set_version(MODERN);
        let stop = AtomicBool::new(false);
        let list = modern(1, "tools/list");
        let mut call = modern(2, "tools/call");
        call["params"]["name"] = json!("count_lines");
        call["params"]["arguments"] = json!({"note":"never mirrored"});
        for msg in [&list, &call] {
            t.exchange(msg, &stop).unwrap();
        }
        let seen = h.join().unwrap();
        assert_eq!(seen[1].1, call);
        assert!(seen[0].0.contains("mcp-method: tools/list\r\n"));
        assert!(!seen[0].0.contains("mcp-name:"));
        assert!(seen[1].0.contains("mcp-method: tools/call\r\n"));
        assert!(seen[1].0.contains("mcp-name: count_lines\r\n"));
        for (headers, _) in seen {
            assert!(headers.contains("mcp-protocol-version: 2026-07-28\r\n"));
            assert!(!headers.contains("mcp-session-id:") && !headers.contains("never mirrored"));
        }
    }
    #[test]
    fn sentinels_and_stateless_metadata_fail_closed() {
        for s in [
            " padded ",
            "Hello, 世界",
            "line1\nline2",
            "=?base64?literal?=",
        ] {
            let v = encoded_name(s).unwrap();
            assert_eq!(
                v.to_str().unwrap(),
                format!("=?base64?{}?=", STANDARD.encode(s))
            );
        }
        let mut v = modern(1, "tools/call");
        assert!(modern_headers("tools/call", &v["params"]).is_err());
        v["params"]["name"] = json!("ok");
        v["params"]["_meta"]["io.modelcontextprotocol/protocolVersion"] = json!("2025-11-25");
        assert!(modern_headers("tools/call", &v["params"]).is_err());
        let mut t = Transport::open("http://127.0.0.1:1/mcp").unwrap();
        t.set_version("bad\r\nname: injected");
        assert!(t.exchange(&v, &AtomicBool::new(false)).is_err());
    }
    #[test]
    fn no_replay_or_redirect_after_transport_failures() {
        for response in [
            response(
                "302 Found",
                "Location: http://127.0.0.1:1/next\r\n",
                "confidential",
            ),
            response(
                "401 Unauthorized",
                "WWW-Authenticate: Basic\r\n",
                "confidential",
            ),
            response("404 Not Found", "", "confidential"),
            response("202 Accepted", "", ""),
            response("200 OK", "Content-Type: text/plain\r\n", "confidential"),
            response(
                "200 OK",
                "Content-Type: application/json\r\nContent-Type: text/event-stream\r\n",
                "{}",
            ),
            json_reply(1, "Mcp-Session-Id: bad id\r\n"),
            json_reply(1, "Mcp-Session-Id: a\r\nMcp-Session-Id: b\r\n"),
            json_reply(2, ""),
        ] {
            let (mut t, h) = fixture(vec![response]);
            let first = t
                .exchange(&req(1, "initialize"), &AtomicBool::new(false))
                .unwrap_err();
            assert!(!first.to_string().contains("confidential"));
            assert!(t
                .exchange(&req(1, "initialize"), &AtomicBool::new(false))
                .is_err());
            assert_eq!(h.join().unwrap().len(), 1);
        }
    }
    #[test]
    fn session_cannot_change_or_appear_late() {
        for initial in ["", "Mcp-Session-Id: original\r\n"] {
            let (mut t, h) = fixture(vec![
                json_reply(1, initial),
                json_reply(2, "Mcp-Session-Id: unexpected\r\n"),
            ]);
            let stop = AtomicBool::new(false);
            t.exchange(&req(1, "initialize"), &stop).unwrap();
            assert!(t.exchange(&req(2, "tools/list"), &stop).is_err());
            h.join().unwrap();
        }
    }
    #[test]
    fn rejects_server_requests_batches_duplicates_wrong_id_and_oversize() {
        for bad in [
            r#"{"jsonrpc":"2.0","id":1,"method":"sampling/createMessage"}"#,
            r#"{"jsonrpc":"2.0","id":1,"result":{"inputRequests":{}}}"#,
            r#"{"jsonrpc":"2.0","id":1,"result":{},"error":null}"#,
            r#"{"jsonrpc":"2.0","id":"1","result":{}}"#,
            r#"{"jsonrpc":"2.0","id":2,"i\u0064":1,"result":{}}"#,
            r#"{"jsonrpc":"2.0","id":1,"result":{}} []"#,
            r#"[{"jsonrpc":"2.0","id":1,"result":{}}]"#,
        ] {
            assert!(message(bad.as_bytes(), 1).is_err());
        }
        let cancel = AtomicBool::new(false);
        assert!(events(&vec![b'x'; MAX + 1][..], 1, &cancel).is_err());
        assert!(events(
            &b"data: {\"jsonrpc\":\"2.0\",\"id\":1,\"result\":{}}\n"[..],
            1,
            &cancel
        )
        .is_err());
        let err = json!({"jsonrpc":"2.0","id":1,"error":{"code":-32601,"message":"unknown"}});
        assert_eq!(message(err.to_string().as_bytes(), 1).unwrap(), Some(err));
    }
    #[test]
    fn cancellation_closes_a_live_event_stream() {
        let socket = TcpListener::bind("127.0.0.1:0").unwrap();
        let mut transport =
            Transport::open(&format!("http://{}/mcp", socket.local_addr().unwrap())).unwrap();
        transport.set_version(MODERN);
        let stop = Arc::new(AtomicBool::new(false));
        let gate = stop.clone();
        let server = thread::spawn(move || {
            let (mut stream, _) = socket.accept().unwrap();
            stream
                .set_read_timeout(Some(Duration::from_secs(3)))
                .unwrap();
            let mut reader = BufReader::new(&stream);
            let mut headers = String::new();
            while !headers.ends_with("\r\n\r\n") {
                assert!(reader.read_line(&mut headers).unwrap() > 0);
            }
            let n = headers
                .to_ascii_lowercase()
                .lines()
                .find_map(|l| l.strip_prefix("content-length: "))
                .unwrap()
                .parse::<usize>()
                .unwrap();
            reader.read_exact(&mut vec![0; n]).unwrap();
            stream.write_all(b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\n: open\n\n").unwrap();
            thread::sleep(Duration::from_millis(30));
            gate.store(true, Ordering::SeqCst);
            let start = Instant::now();
            while stream.write_all(b": heartbeat\n\n").is_ok() {
                assert!(
                    start.elapsed() < Duration::from_secs(3),
                    "stream remained connected"
                );
                thread::sleep(Duration::from_millis(15));
            }
        });
        assert!(transport.exchange(&modern(1, "tools/list"), &stop).is_err());
        assert!(stop.load(Ordering::SeqCst) && transport.closed);
        server.join().unwrap();
    }
    #[test]
    fn cancellation_prevents_dispatch() {
        let mut t = Transport::open("http://127.0.0.1:1/mcp").unwrap();
        assert!(t
            .exchange(&req(1, "initialize"), &AtomicBool::new(true))
            .is_err());
        assert!(t.closed);
    }
}
