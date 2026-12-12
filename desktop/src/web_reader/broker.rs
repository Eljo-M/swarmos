// SPDX-License-Identifier: MIT
//! Single-use HTTPS broker for public document retrieval. A page has no
//! authority to redirect, send a second request or widen the approved scope.
use super::{running, Error, Kind, Raw, LIMIT};
use crate::{
    mcp::http::{public, safe_domain},
    proof::Result,
};
use reqwest::{
    blocking::Client,
    header::{HeaderMap, CONTENT_DISPOSITION, CONTENT_ENCODING, CONTENT_TYPE},
    Url,
};
use std::{
    collections::HashSet,
    io::Read,
    net::{SocketAddr, ToSocketAddrs},
    sync::{atomic::AtomicBool, mpsc},
    thread,
    time::{Duration, Instant},
};

const INVALID: &str =
    "Use a public HTTPS page without private links, ports, login details, parameters or fragments.";
const TIME: Duration = Duration::from_secs(12);
fn opaque(value: &str) -> bool {
    let s = value.to_ascii_lowercase();
    let compact: String = s.chars().filter(char::is_ascii_alphanumeric).collect();
    [
        "password",
        "apikey",
        "accesskey",
        "authtoken",
        "credential",
        "privatekey",
        "bearer",
        "token",
        "secret",
        "webhook",
        "unsubscribe",
        "signout",
        "logout",
        "activateaccount",
        "resetpassword",
        "magiclink",
    ]
    .iter()
    .any(|m| compact.contains(m))
        || [
            "sk-",
            "sk_",
            "ghp_",
            "github_pat_",
            "akia",
            "aiza",
            "eyj",
            "xoxb-",
            "xoxp-",
        ]
        .iter()
        .any(|m| s.starts_with(m))
        || (s.len() >= 20
            && (s.bytes().all(|b| b.is_ascii_alphanumeric())
                || (s.bytes().filter(u8::is_ascii_digit).count() >= 6
                    && s.bytes().any(|b| b.is_ascii_alphabetic()))))
}
fn normalize(raw: &str) -> Result<Url> {
    if raw.len() > 384 || !raw.bytes().all(|b| b.is_ascii_graphic()) {
        return Err(INVALID.into());
    }
    let rest = raw.strip_prefix("https://").ok_or(INVALID)?;
    let (authority, path) = rest.split_once('/').unwrap_or((rest, ""));
    if authority.is_empty()
        || rest.contains(['\\', '@', '?', '#', '%', ':'])
        || path.starts_with('/')
        || path.contains("//")
        || path.split('/').any(|p| {
            p.len() > 96
                || p.starts_with('.')
                || p.ends_with('.')
                || p.contains("..")
                || opaque(p)
                || !p
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._~-".contains(&b))
        })
    {
        return Err(INVALID.into());
    }
    let url = Url::parse(raw).map_err(|_| INVALID)?;
    let host = url.host_str().ok_or(INVALID)?;
    if !authority.eq_ignore_ascii_case(host)
        || !safe_domain(host)
        || host.split('.').any(|l| l.starts_with("xn--") || opaque(l))
    {
        return Err(INVALID.into());
    }
    Ok(url)
}
pub(super) fn validate(raw: &[String]) -> Result<Vec<Url>> {
    if !(1..=4).contains(&raw.len()) {
        return Err("Select 1–4 public pages.".into());
    }
    let mut seen = HashSet::new();
    raw.iter()
        .map(|s| {
            let url = normalize(s)?;
            if !seen.insert(url.clone()) {
                return Err("Remove duplicate addresses.".into());
            }
            Ok(url)
        })
        .collect()
}
fn checked(addresses: Vec<SocketAddr>) -> std::result::Result<Vec<SocketAddr>, Error> {
    if !(1..=32).contains(&addresses.len())
        || addresses.iter().any(|a| a.port() != 443 || !public(a.ip()))
    {
        return Err(Error::Blocked);
    }
    Ok(addresses)
}
fn resolve(host: &str, stop: &AtomicBool) -> std::result::Result<Vec<SocketAddr>, Error> {
    running(stop)?;
    let (tx, rx) = mpsc::sync_channel(1);
    let host = host.to_owned();
    // Only DNS work on this thread. An abandoned lookup cannot issue a GET.
    thread::Builder::new()
        .spawn(move || {
            let _ = tx.send(
                (host.as_str(), 443)
                    .to_socket_addrs()
                    .map(|a| a.take(33).collect::<Vec<_>>()),
            );
        })
        .map_err(|_| Error::Failed)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        running(stop)?;
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(addrs)) => return checked(addrs),
            Ok(Err(_)) | Err(mpsc::RecvTimeoutError::Disconnected) => return Err(Error::Failed),
            Err(mpsc::RecvTimeoutError::Timeout) => (),
        }
    }
    Err(Error::Failed)
}
fn media(headers: &HeaderMap) -> std::result::Result<Kind, Error> {
    if headers.contains_key(CONTENT_DISPOSITION)
        || headers.get_all(CONTENT_ENCODING).iter().count() > 1
        || headers
            .get(CONTENT_ENCODING)
            .is_some_and(|h| !h.as_bytes().eq_ignore_ascii_case(b"identity"))
        || headers.get_all(CONTENT_TYPE).iter().count() != 1
    {
        return Err(Error::Blocked);
    }
    let value = headers[CONTENT_TYPE]
        .to_str()
        .map_err(|_| Error::Blocked)?
        .to_ascii_lowercase();
    let mut parts = value.split(';');
    let kind = match parts.next().unwrap_or_default().trim() {
        "text/html" => Kind::Html,
        "text/plain" => Kind::Plain,
        _ => return Err(Error::Blocked),
    };
    if let Some(p) = parts.next() {
        let Some((key, charset)) = p.trim().split_once('=') else {
            return Err(Error::Blocked);
        };
        if parts.next().is_some()
            || key.trim() != "charset"
            || !matches!(
                charset.trim(),
                "utf-8" | "utf8" | "us-ascii" | "\"utf-8\"" | "\"utf8\"" | "\"us-ascii\""
            )
        {
            return Err(Error::Blocked);
        }
    }
    Ok(kind)
}
fn bounded(
    mut input: impl Read,
    stop: &AtomicBool,
    started: Instant,
) -> std::result::Result<Vec<u8>, Error> {
    let mut data = Vec::new();
    let mut chunk = [0u8; 16 * 1024];
    loop {
        running(stop)?;
        if started.elapsed() >= TIME {
            return Err(Error::Failed);
        }
        let n = input.read(&mut chunk).map_err(|_| Error::Failed)?;
        if started.elapsed() >= TIME {
            return Err(Error::Failed);
        }
        if n == 0 {
            break;
        }
        if data.len() + n > LIMIT {
            return Err(Error::Blocked);
        }
        data.extend_from_slice(&chunk[..n]);
    }
    if data.is_empty() || data.contains(&0) || std::str::from_utf8(&data).is_err() {
        return Err(Error::Blocked);
    }
    Ok(data)
}
pub(super) fn fetch(url: &Url, stop: &AtomicBool) -> std::result::Result<Raw, Error> {
    if normalize(url.as_str()).as_ref() != Ok(url) {
        return Err(Error::Blocked);
    }
    let host = url.host_str().ok_or(Error::Blocked)?;
    let addresses = resolve(host, stop)?;
    running(stop)?;
    let client = Client::builder()
        .https_only(true)
        .no_proxy()
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .tls_backend_native()
        .tls_version_min(reqwest::tls::Version::TLS_1_2)
        .resolve_to_addrs(host, &addresses)
        .connect_timeout(Duration::from_secs(5))
        .timeout(TIME)
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .build()
        .map_err(|_| Error::Failed)?;
    running(stop)?;
    let started = Instant::now();
    let mut response = client
        .get(url.clone())
        .header("Accept", "text/html, text/plain")
        .header("Accept-Encoding", "identity")
        .header("User-Agent", "SwarmOS-PublicReader/1.0")
        .send()
        .map_err(|_| Error::Failed)?;
    running(stop)?;
    if response.url() != url
        || response.status().is_redirection()
        || response
            .remote_addr()
            .is_none_or(|a| !addresses.contains(&a))
        || response.content_length().is_some_and(|n| n > LIMIT as u64)
    {
        return Err(Error::Blocked);
    }
    if response.status() != reqwest::StatusCode::OK {
        return Err(Error::Failed);
    }
    let kind = media(response.headers())?;
    let data = bounded(&mut response, stop, started)?;
    Ok(Raw { kind, data })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn checks_entire_url_before_any_network_work() {
        for url in [
            "http://example.org/",
            "https://localhost/",
            "https://local.host.local/x",
            "https://192.168.0.1/",
            "https://2130706433/",
            "https://127.1/",
            "https://[::1]/",
            "https://[2001:db8::88]/",
            "https://8.8.8.8/",
            "https://example.org:443/path",
            "https://example.org:8443/path",
            "https://user:pass@example.org/",
            "https://user@example.org",
            "https://example.org/public?key=secret",
            "https://example.org/#target",
            "https://exämple.org/",
            "https://xn--exmple-cua.org/",
            "https://example.org/..",
            "https://example.org//x",
            "https://example.org/./path",
            "https://example.org/one%2ftwo",
            "https://example.org/../two",
            "https://example.org/\\x",
            "https://example.org/secret",
            "https://example.org/logout",
            "https://example.org/ghp_test",
            "https://example.org/AJaBCde504f9380daa40885947aA3774",
            "https://example.org/a\r\nb",
            "file:///C:/doc",
            "data:text/html,example",
            "https://example.org/;x",
        ] {
            assert!(normalize(url).is_err(), "{url}");
        }
        for url in [
            "https://example.org/",
            "https://docs.python.org/3/library/html.parser.html",
            "https://www.rfc-editor.org/rfc/rfc9110.txt",
            "https://learn.microsoft.com/en-us/microsoft-edge/webview2/concepts/security",
        ] {
            assert_eq!(normalize(url).unwrap().as_str(), url);
        }
        assert!(validate(&[]).is_err());
        assert!(validate(&["https://EXAMPLE.org".into(), "https://example.org/".into()]).is_err());
        assert!(validate(&vec!["https://example.org".into(); 5]).is_err());
    }
    #[test]
    fn every_dns_answer_must_be_public_and_on_port_443() {
        let good = "1.1.1.1:443".parse().unwrap();
        assert!(checked(vec![good]).is_ok());
        for addr in [
            "10.0.0.1:443",
            "172.31.0.1:443",
            "169.254.169.254:443",
            "127.0.0.1:443",
            "[::ffff:127.0.0.1]:443",
            "[64:ff9b::7f00:1]:443",
            "[fd00::1]:443",
            "[::1]:443",
            "1.1.1.1:80",
        ] {
            assert!(checked(vec![good, addr.parse().unwrap()]).is_err());
        }
        assert!(checked(vec![]).is_err());
        assert!(checked(vec![good; 33]).is_err());
    }
    #[test]
    fn single_declared_utf8_text_type_and_no_attachments() {
        let mut h = HeaderMap::new();
        for value in [
            "application/octet-stream",
            "text/html; charset=latin1",
            "image/svg+xml",
            "text/html; charset=utf-8; charset=us-ascii",
            "text/html; charset=\"utf-8",
            "multipart/form-data",
        ] {
            h.insert(CONTENT_TYPE, value.parse().unwrap());
            assert!(media(&h).is_err());
        }
        h.insert(
            CONTENT_TYPE,
            "text/HTML; charset=\"UTF-8\"".parse().unwrap(),
        );
        assert!(matches!(media(&h), Ok(Kind::Html)));
        h.insert(CONTENT_TYPE, "text/plain".parse().unwrap());
        assert!(matches!(media(&h), Ok(Kind::Plain)));
        h.append(CONTENT_TYPE, "text/plain".parse().unwrap());
        assert!(media(&h).is_err());
        h.insert(CONTENT_TYPE, "text/html".parse().unwrap());
        h.insert(CONTENT_ENCODING, "br".parse().unwrap());
        assert!(media(&h).is_err());
        h.remove(CONTENT_ENCODING);
        h.insert(CONTENT_DISPOSITION, "attachment".parse().unwrap());
        assert!(media(&h).is_err());
    }
    #[test]
    fn enforce_actual_body_and_stop_before_any_dns_request() {
        let stop = AtomicBool::new(false);
        let start = Instant::now();
        assert!(bounded(&[0xff][..], &stop, start).is_err());
        assert!(bounded(&b"a\0b"[..], &stop, start).is_err());
        assert!(bounded(&vec![b'x'; LIMIT][..], &stop, start).is_ok());
        assert!(bounded(&vec![b'x'; LIMIT + 1][..], &stop, start).is_err());
        assert!(bounded(&b"x"[..], &stop, start - TIME).is_err());
        stop.store(true, std::sync::atomic::Ordering::SeqCst);
        assert!(matches!(
            fetch(&normalize("https://example.org/").unwrap(), &stop),
            Err(Error::Stopped)
        ));
    }
}
