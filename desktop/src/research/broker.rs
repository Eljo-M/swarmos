// SPDX-License-Identifier: MIT
//! One GET per independent provider. No mailto, key, account or retry.
//! https://www.crossref.org/documentation/retrieve-metadata/rest-api/access-and-authentication/
//! https://help.openalex.org/api/authentication/
use super::{check, Result};
use crate::mcp::http::public;
use reqwest::{
    blocking::Client,
    header::{CONTENT_ENCODING, CONTENT_TYPE},
    Url,
};
use std::{
    io::Read,
    net::{SocketAddr, ToSocketAddrs},
    sync::{atomic::AtomicBool, mpsc, Mutex},
    thread,
    time::{Duration, Instant},
};
const MAX: usize = 6 * 1024 * 1024;
const TIME: Duration = Duration::from_secs(16);
const FAIL: &str = "The public index did not return a usable response.";
const CROSSREF: &str = "api.crossref.org";
const OPENALEX: &str = "api.openalex.org";
static CROSSREF_RATE: Mutex<Option<Instant>> = Mutex::new(None);
static OPENALEX_RATE: Mutex<Option<Instant>> = Mutex::new(None);

pub(super) fn addresses(query: &str, count: usize) -> Result<[Url; 2]> {
    super::validate(query, count)?;
    let limit = (count * 3).clamp(12, 100).to_string();
    let mut crossref = Url::parse("https://api.crossref.org/works").map_err(|_| FAIL)?;
    crossref
        .query_pairs_mut()
        .append_pair("query.bibliographic", query)
        .append_pair("filter", "has-abstract:true")
        .append_pair("rows", &limit)
        .append_pair(
            "select",
            "DOI,title,author,issued,container-title,abstract,type,update-to,updated-by",
        );
    let mut alex = Url::parse("https://api.openalex.org/works").map_err(|_| FAIL)?;
    alex.query_pairs_mut()
        .append_pair("search",query)
        .append_pair("filter","has_abstract:true,is_retracted:false")
        .append_pair("per_page",&limit)
        .append_pair("select","id,doi,title,publication_year,authorships,primary_location,abstract_inverted_index,type,is_retracted");
    Ok([crossref, alex])
}
fn endpoint(url: &Url) -> Result<(&'static str, &'static Mutex<Option<Instant>>)> {
    if url.scheme() != "https"
        || url.path() != "/works"
        || url.port().is_some()
        || !url.username().is_empty()
        || url.password().is_some()
        || url.fragment().is_some()
        || url.query().is_none()
    {
        return Err(FAIL.into());
    }
    match url.host_str() {
        Some(CROSSREF) => Ok((CROSSREF, &CROSSREF_RATE)),
        Some(OPENALEX) => Ok((OPENALEX, &OPENALEX_RATE)),
        _ => Err(FAIL.into()),
    }
}
fn resolve(host: &'static str, stop: &AtomicBool) -> Result<Vec<SocketAddr>> {
    check(stop)?;
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .spawn(move || {
            let _ = tx.send(
                (host, 443)
                    .to_socket_addrs()
                    .map(|v| v.take(33).collect::<Vec<_>>()),
            );
        })
        .map_err(|_| FAIL)?;
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(5) {
        check(stop)?;
        match rx.recv_timeout(Duration::from_millis(50)) {
            Ok(Ok(v))
                if (1..=32).contains(&v.len())
                    && v.iter().all(|a| a.port() == 443 && public(a.ip())) =>
            {
                return Ok(v)
            }
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            _ => break,
        }
    }
    Err(FAIL.into())
}
pub(super) fn fetch(url: &Url, stop: &AtomicBool) -> Result<Vec<u8>> {
    let (host, rate) = endpoint(url)?;
    let mut rate = rate.try_lock().map_err(|_| FAIL)?;
    if rate.is_some_and(|t| t.saturating_duration_since(Instant::now()) > Duration::from_secs(2)) {
        return Err(FAIL.into());
    }
    while rate.is_some_and(|t| Instant::now() < t) {
        check(stop)?;
        thread::sleep(Duration::from_millis(50));
    }
    let addrs = resolve(host, stop)?;
    let client = Client::builder()
        .https_only(true)
        .tls_backend_native()
        .tls_version_min(reqwest::tls::Version::TLS_1_2)
        .resolve_to_addrs(host, &addrs)
        .no_proxy()
        .referer(false)
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .no_gzip()
        .no_brotli()
        .no_deflate()
        .no_zstd()
        .connect_timeout(Duration::from_secs(6))
        .timeout(TIME)
        .build()
        .map_err(|_| FAIL)?;
    check(stop)?;
    let start = Instant::now();
    *rate = Some(start + Duration::from_millis(1100));
    let mut response = client
        .get(url.clone())
        .header("Accept", "application/json")
        .header("Accept-Encoding", "identity")
        .header(
            "User-Agent",
            "SwarmOS-Research/1.0 (https://github.com/Eljo-M/swarmos)",
        )
        .send()
        .map_err(|_| FAIL)?;
    check(stop)?;
    #[cfg(test)]
    eprintln!("{} HTTP {}", host, response.status().as_u16());
    if response.status().as_u16() == 429 {
        let cooldown = response
            .headers()
            .get("Retry-After")
            .and_then(|v| v.to_str().ok())
            .and_then(|s| s.parse::<u64>().ok())
            .unwrap_or(60);
        *rate = Some(Instant::now() + Duration::from_secs(cooldown.clamp(1, 86_400)));
        return Err(FAIL.into());
    }
    let headers = response.headers();
    let mime = headers
        .get(CONTENT_TYPE)
        .and_then(|v| v.to_str().ok())
        .and_then(|v| v.split(';').next())
        .unwrap_or_default()
        .trim()
        .to_ascii_lowercase();
    if response.status() != reqwest::StatusCode::OK
        || response.url() != url
        || response.remote_addr().is_none_or(|a| !addrs.contains(&a))
        || headers.get_all(CONTENT_TYPE).iter().count() != 1
        || !matches!(
            mime.as_str(),
            "application/json" | "application/vnd.crossref-api-message+json"
        )
        || headers
            .get_all(CONTENT_ENCODING)
            .iter()
            .any(|v| !v.as_bytes().eq_ignore_ascii_case(b"identity"))
        || response.content_length().is_some_and(|n| n > MAX as u64)
    {
        return Err(FAIL.into());
    }
    let mut data = Vec::new();
    let mut buf = [0; 16384];
    loop {
        check(stop)?;
        if start.elapsed() >= TIME {
            return Err(FAIL.into());
        }
        let n = response.read(&mut buf).map_err(|_| FAIL)?;
        if start.elapsed() >= TIME || data.len() + n > MAX {
            return Err(FAIL.into());
        }
        if n == 0 {
            break;
        }
        data.extend_from_slice(&buf[..n]);
    }
    check(stop)?;
    Ok(data)
}
