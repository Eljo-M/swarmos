// SPDX-License-Identifier: MIT
//! Operator-requested English Wikipedia excerpts. No crawler, cookies, model,
//! browser automation, or authority derived from article text. Signed records
//! attest the response and projection, never the truth of an article.
use crate::{
    audit::{directory, token},
    dispatch::read_output,
    permissions,
    proof::*,
    root, work, Session,
};
use reqwest::{blocking::Client, Url};
use serde::{Deserialize, Serialize};
use std::{
    collections::HashSet,
    fs,
    io::Read,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_api::Win32::System::Com::{
    CoInitializeEx, CoUninitialize, COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE,
};
use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};

const API: &str = "https://en.wikipedia.org/w/api.php";
const AGENT: &str = concat!(
    "SwarmOS-SourceReader/",
    env!("CARGO_PKG_VERSION"),
    " (https://github.com/Eljo-M/swarmos)"
);
const LICENSE:&str="English Wikipedia contributors · excerpts abridged · CC BY-SA 4.0 · https://creativecommons.org/licenses/by-sa/4.0/";
const MAX_BYTES: usize = 512 * 1024;
const MAX_SAFE: u64 = 9_007_199_254_740_991;
const MAX_RESULTS: usize = 5;
const QUERY_ERROR:&str="Use 2–160 characters of public search terms. Omit credentials, personal information, links and search operators.";
const FAILED: &str =
    "Wikipedia returned an incomplete or unsupported response. No sources were accepted.";
const NETWORK: &str =
    "Could not reach English Wikipedia securely. Check the connection and try again.";
const STOPPED: &str = "Wikipedia search stopped. A request already sent cannot be recalled.";

#[derive(Serialize)]
struct Source {
    id: u64,
    title: String,
    url: String,
    extract: String,
    revision: u64,
}
#[derive(Serialize)]
pub struct Results {
    query: String,
    results: Vec<Source>,
    retrieved_utc_ms: u64,
    attribution: &'static str,
    anchor: Anchor,
}

fn valid_id(id: u64) -> bool {
    (1..=MAX_SAFE).contains(&id)
}
fn citation(revision: u64) -> Result<String> {
    if !valid_id(revision) {
        return Err(FAILED.into());
    }
    Ok(format!(
        "https://en.wikipedia.org/w/index.php?oldid={revision}"
    ))
}
fn checked_url(known: &HashSet<u64>, revision: u64) -> Result<String> {
    if !known.contains(&revision) {
        return Err("Choose a citation returned by a recent search.".into());
    }
    citation(revision)
}
fn query_ok(q: &str) -> bool {
    if q.len() > 640
        || !(2..=160).contains(&q.chars().count())
        || q.trim() != q
        || q.starts_with(['-', '.'])
        || !q.chars().any(char::is_alphanumeric)
        || q.chars().any(|c| {
            !(c.is_alphanumeric()
                || matches!(
                    c,
                    ' ' | ',' | '.' | '-' | '\'' | '’' | '(' | ')' | '\u{0300}'..='\u{036f}'
                ))
        })
    {
        return false;
    }
    // Heuristics are only a guardrail. Native review shows the entire exact query.
    let lower = q.to_lowercase();
    let compact: String = lower.chars().filter(|c| c.is_alphanumeric()).collect();
    if [
        "apikey",
        "accesstoken",
        "authorizationbearer",
        "privatekey",
        "password",
        "sessioncookie",
        "clientsecret",
        "passcode",
        "passphrase",
        "recoverycode",
        "githubpat",
        "secretkey",
        "refreshtoken",
        "authtoken",
    ]
    .iter()
    .any(|k| compact.contains(*k))
    {
        return false;
    }
    let mut digits = 0;
    for c in q.chars() {
        if c.is_numeric() {
            digits += 1;
            if digits >= 6 {
                return false;
            }
        } else {
            digits = 0
        }
    }
    !q.split_whitespace().any(|word| {
        let s = word.to_lowercase();
        matches!(word, "OR" | "NOT" | "AND")
            || s.starts_with('-')
            || s == "bearer"
            || [
                "sk-", "ghp-", "xoxb-", "xoxp-", "glpat-", "www.", "http.", "ssh-",
            ]
            .iter()
            .any(|p| s.starts_with(*p))
            || s.len() >= 16
                && ["akia", "asia", "aiza", "eyj"]
                    .iter()
                    .any(|p| s.starts_with(*p))
            || s.len() >= 24 && s.is_ascii() && s.bytes().any(|b| b.is_ascii_digit())
            || s.len() >= 32 && s.is_ascii() && s.bytes().all(|b| b.is_ascii_alphanumeric())
            || s.split_once('.').is_some_and(|(left, right)| {
                !left.is_empty() && right.chars().any(char::is_alphabetic)
            })
    })
}
fn url(q: &str) -> Result<Url> {
    if !query_ok(q) {
        return Err(QUERY_ERROR.into());
    }
    let mut url = Url::parse(API).map_err(|_| NETWORK)?;
    // Search and revision IDs come from one response. Never follow continuation
    // tokens or links in that response. The excerpt can be independently cached.
    url.query_pairs_mut().extend_pairs([
        ("action", "query"),
        ("format", "json"),
        ("formatversion", "2"),
        ("generator", "search"),
        ("gsrnamespace", "0"),
        ("gsrlimit", "5"),
        ("prop", "extracts|revisions"),
        ("rvprop", "ids"),
        ("exintro", "1"),
        ("explaintext", "1"),
        ("exchars", "600"),
        ("exlimit", "5"),
        ("gsrsearch", q),
    ]);
    Ok(url)
}
fn check_stop(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(STOPPED.into())
    } else {
        Ok(())
    }
}
fn fetch(q: &str, stop: &AtomicBool) -> Result<Vec<u8>> {
    check_stop(stop)?;
    let request = url(q)?;
    let start = Instant::now();
    let timeout = Duration::from_secs(15);
    let client = Client::builder()
        .https_only(true)
        .tls_backend_native()
        .tls_version_min(reqwest::tls::Version::TLS_1_2)
        .user_agent(AGENT)
        .no_proxy()
        .redirect(reqwest::redirect::Policy::none())
        .retry(reqwest::retry::never())
        .referer(false)
        .connect_timeout(Duration::from_secs(5))
        .timeout(timeout)
        .build()
        .map_err(|_| NETWORK)?;
    check_stop(stop)?;
    let mut res = client
        .get(request)
        .header(reqwest::header::ACCEPT, "application/json")
        .send()
        .map_err(|_| NETWORK)?;
    check_stop(stop)?;
    match res.status().as_u16() {
        200 => {}
        429 | 503 => {
            return Err("Wikipedia is limiting requests. Please wait before trying again.".into())
        }
        _ => return Err(NETWORK.into()),
    }
    if res.content_length().is_some_and(|n| n > MAX_BYTES as u64)
        || !res
            .headers()
            .get(reqwest::header::CONTENT_TYPE)
            .and_then(|x| x.to_str().ok())
            .and_then(|t| t.split(';').next())
            .is_some_and(|t| t.trim().eq_ignore_ascii_case("application/json"))
    {
        return Err(FAILED.into());
    }
    let mut out = Vec::new();
    let mut block = [0u8; 8192];
    loop {
        let n = res.read(&mut block).map_err(|_| NETWORK)?;
        check_stop(stop)?;
        if start.elapsed() > timeout {
            return Err(NETWORK.into());
        }
        if n == 0 {
            return Ok(out);
        }
        if out.len() + n > MAX_BYTES {
            return Err(FAILED.into());
        }
        out.extend_from_slice(&block[..n]);
    }
}

#[derive(Deserialize)]
struct Reply {
    batchcomplete: bool,
    query: Option<Pages>,
    error: Option<serde::de::IgnoredAny>,
    errors: Option<serde::de::IgnoredAny>,
    warnings: Option<serde::de::IgnoredAny>,
}
#[derive(Deserialize)]
struct Pages {
    pages: Vec<Page>,
}
#[derive(Deserialize)]
struct Page {
    pageid: u64,
    ns: i32,
    index: u32,
    title: String,
    extract: String,
    revisions: Vec<Revision>,
    missing: Option<bool>,
    invalid: Option<bool>,
}
#[derive(Deserialize)]
struct Revision {
    revid: u64,
}
fn plain(s: &str, max: usize) -> String {
    // Excerpts may contain unusual Unicode or markup despite explaintext.
    // The consumer must render only text nodes, no Markdown or model context.
    let mut output = String::new();
    let mut space = false;
    let mut count = 0;
    for c in s.chars() {
        if c.is_control()
            || c.is_whitespace()
            || matches!(c,'\u{00ad}'|'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')
        {
            space = !output.is_empty();
            continue;
        }
        if count + usize::from(space) >= max {
            output.push('…');
            break;
        }
        if space {
            output.push(' ');
            count += 1;
            space = false
        }
        output.push(match c {
            '<' => '‹',
            '>' => '›',
            _ => c,
        });
        count += 1;
    }
    output
}
fn parse(data: &[u8]) -> Result<Vec<Source>> {
    if data.len() > MAX_BYTES {
        return Err(FAILED.into());
    }
    let reply: Reply = serde_json::from_slice(data).map_err(|_| FAILED)?;
    if !reply.batchcomplete
        || reply.error.is_some()
        || reply.errors.is_some()
        || reply.warnings.is_some()
    {
        return Err(FAILED.into());
    }
    // A no-match generator response contains only {"batchcomplete":true}.
    let Some(Pages { mut pages }) = reply.query else {
        return Ok(vec![]);
    };
    if pages.len() > MAX_RESULTS {
        return Err(FAILED.into());
    }
    pages.sort_by_key(|p| p.index);
    let mut ids = HashSet::new();
    let mut revisions = HashSet::new();
    let mut ranks = HashSet::new();
    let mut results = Vec::new();
    for page in pages {
        let [rev] = page.revisions.as_slice() else {
            return Err(FAILED.into());
        };
        if page.ns != 0
            || page.invalid == Some(true)
            || page.missing == Some(true)
            || !valid_id(page.pageid)
            || page.index == 0
            || page.index > MAX_RESULTS as u32
            || !ids.insert(page.pageid)
            || !revisions.insert(rev.revid)
            || !ranks.insert(page.index)
            || page.title.len() > 1024
            || page.extract.len() > 16 * 1024
        {
            return Err(FAILED.into());
        }
        let title = plain(&page.title, 255);
        if title.is_empty() {
            return Err(FAILED.into());
        }
        results.push(Source {
            id: page.pageid,
            title,
            url: citation(rev.revid)?,
            extract: plain(&page.extract, 800),
            revision: rev.revid,
        });
    }
    Ok(results)
}

fn utc_ms() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "System time unavailable.")?
        .as_millis()
        .try_into()
        .map_err(|_| "System time unavailable.".into())
}

// Keep queries and article text out of the receipt folder. The signed digests
// bind both the original bytes and the safe fields shown in the UI.
fn record<T>(
    base: &Path,
    kind: &str,
    request: &str,
    operation: impl FnOnce() -> Result<(T, String, String)>,
) -> Result<(T, Anchor)> {
    let run = token();
    let plan = bytes(
        &serde_json::json!({"schema":"wikipedia.v1","run":run,"kind":kind,"host":"en.wikipedia.org","request_sha256":hash(request),"created_utc_ms":utc_ms()?}),
    )?;
    directory(base)?;
    let key = identity(base)?;
    let dir = base.join(format!("sources-{run}"));
    fs::create_dir(&dir).map_err(|_| "Could not create a source receipt.")?;
    directory(&dir)?;
    create(&dir.join("plan.json"), &plan)?;
    let mut chain = Chain::new(
        &dir.join("receipts.jsonl"),
        &run,
        &hash(rand::random::<[u8; 32]>()),
        key,
    )?;
    let plan_hash = hash(&plan);
    let policy = hash(bytes(&(
        "wikipedia.v1",
        kind,
        API,
        MAX_BYTES,
        MAX_RESULTS,
        "explicit",
        "no-model",
    ))?);
    let request_hash = hash(request);
    chain.record(
        &plan_hash,
        &policy,
        &hash("empty"),
        &request_hash,
        kind,
        "prepared",
        "none",
    )?;
    let result = operation();
    match &result {
        Ok((_, observed, projected)) => {
            chain.record(
                &plan_hash,
                &policy,
                &request_hash,
                observed,
                kind,
                "observed",
                "none",
            )?;
            chain.record(
                &plan_hash,
                &policy,
                observed,
                projected,
                "wikipedia.receipt",
                "observed",
                "none",
            )?;
        }
        Err(_) => chain.record(
            &plan_hash,
            &policy,
            &request_hash,
            &hash("operation failed"),
            kind,
            "failed",
            "none",
        )?,
    }
    let anchor = chain.anchor.clone();
    drop(chain);
    directory(&dir)?;
    if hash(read_output(&dir.join("plan.json"), 8192)?) != plan_hash {
        return Err("Source receipt plan changed.".into());
    }
    verify(&read_output(&dir.join("receipts.jsonl"), 65536)?, &anchor)?;
    create(&dir.join("anchor.json"), &bytes(&anchor)?)?;
    Ok((result?.0, anchor))
}
fn search(
    base: &Path,
    query: String,
    stop: &AtomicBool,
    transport: impl FnOnce(&str, &AtomicBool) -> Result<Vec<u8>>,
) -> Result<Results> {
    let request = url(&query)?;
    check_stop(stop)?;
    let ((results, retrieved_utc_ms), anchor) =
        record(base, "wikipedia.search", request.as_str(), || {
            let raw = transport(&query, stop)?;
            check_stop(stop)?;
            let retrieved = utc_ms()?;
            let results = parse(&raw)?;
            let projection = hash(bytes(&(&query, &results, retrieved, LICENSE))?);
            Ok(((results, retrieved), hash(raw), projection))
        })?;
    Ok(Results {
        query,
        results,
        retrieved_utc_ms,
        attribution: LICENSE,
        anchor,
    })
}
fn remember(known: &mut HashSet<u64>, results: &[Source]) {
    if known.len() + results.len() > 500 {
        known.clear()
    }
    known.extend(results.iter().map(|r| r.revision))
}
#[tauri::command]
pub async fn source_search(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    query: String,
) -> Result<Results> {
    work(state, move |t, stop| {
        if !query_ok(&query) {
            return Err(QUERY_ERROR.into());
        }
        let message = format!(
            "Send this exact query to en.wikipedia.org over HTTPS?\n\n“{query}”\n\n\
             One public search returns up to five article excerpts. Wikipedia receives the query \
             and connection information. Leave out private information. No conversation or file is attached."
        );
        permissions::approve(&app, "Search English Wikipedia?", &message, stop)?;
        let response = search(&root(&app)?, query, stop, fetch)?;
        remember(&mut t.source_revisions, &response.results);
        Ok(response)
    }).await
}

fn open_revision(known: &HashSet<u64>, revision: u64) -> Result<()> {
    let url = checked_url(known, revision)?;
    let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
    let verb = wide("open");
    let link = wide(&url);
    // Shell handlers may require STA. Do not change a shared worker's apartment.
    let accepted = std::thread::Builder::new()
        .spawn(move || {
            // SAFETY: Fixed verb and HTTPS authority, validated decimal revision.
            // Buffers live through the call. Balance successful COM setup on this
            // same dedicated thread. No command line, arguments or working path.
            unsafe {
                if CoInitializeEx(None, COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE).is_err()
                {
                    return false;
                }
                let code = ShellExecuteW(
                    std::ptr::null_mut(),
                    verb.as_ptr(),
                    link.as_ptr(),
                    std::ptr::null(),
                    std::ptr::null(),
                    SW_SHOWNORMAL,
                );
                CoUninitialize();
                code as isize > 32
            }
        })
        .map_err(|_| "Cannot start the citation handler.")?
        .join()
        .map_err(|_| "Could not confirm the browser handoff.")?;
    if !accepted {
        return Err("Windows did not accept the citation link.".into());
    }
    Ok(())
}
#[tauri::command]
pub async fn source_open(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    revision: u64,
) -> Result<Anchor> {
    work(state, move |t, stop| {
        let url = checked_url(&t.source_revisions, revision)?;
        check_stop(stop)?;
        let _focus = crate::windows::focus::acquire(stop)?;
        let ((), anchor) = record(&root(&app)?, "wikipedia.open", &url, || {
            check_stop(stop)?;
            open_revision(&t.source_revisions, revision)?;
            // Shell acceptance alone cannot prove browser navigation or page contents.
            Ok((
                (),
                hash("Windows accepted link"),
                hash(bytes(&("browser handoff", revision))?),
            ))
        })?;
        Ok(anchor)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    const TERM: &str = "Distributed computing";
    fn page(rank: u32) -> Value {
        json!({"pageid":10+rank,"ns":0,"index":rank,"title":format!("Paper {rank}"),"extract":"Article excerpt.","revisions":[{"revid":100+rank,"parentid":10}]})
    }
    fn response(rows: Vec<Value>) -> Vec<u8> {
        bytes(&json!({"batchcomplete":true,"query":{"pages":rows}})).unwrap()
    }
    struct Temp(std::path::PathBuf);
    impl Temp {
        fn new() -> Self {
            let path = std::env::temp_dir().join(format!("wiki-test-{}", token()));
            fs::create_dir(&path).unwrap();
            Self(path)
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn fixed_https_and_single_query_parameter() {
        for q in [
            TERM,
            "Moore's law",
            "2010 FIFA World Cup",
            "Tōkyō",
            "天文",
            "Énergie solaire",
            "Outer planets (astronomy)",
        ] {
            let u = url(q).unwrap();
            assert_eq!(u.scheme(), "https");
            assert_eq!(u.host_str(), Some("en.wikipedia.org"));
            assert_eq!(u.path(), "/w/api.php");
            assert!(u.fragment().is_none() && u.port().is_none() && u.username().is_empty());
            let p: Vec<_> = u.query_pairs().filter(|(n, _)| n == "gsrsearch").collect();
            assert_eq!(p.len(), 1);
            assert_eq!(p[0].1, q);
        }
    }
    #[test]
    fn refuse_operators_secrets_and_ambient_paths() {
        for q in [
            "x",
            "",
            " test",
            " test ",
            "a\nb",
            "a\u{202e}b",
            "new&action=edit",
            "a#fragment",
            "C:\\private",
            "wiki.org",
            "foo@example.org",
            "https://example.test",
            "intitle:Earth",
            "Earth OR Mars",
            "Earth -Mars",
            "password Alice",
            "Bearer key",
            "API key",
            "sk-live-example",
            "AIza1234abcdlongkey",
            "eyJlongsecretJWTlong",
            "private-key",
            "123456",
            "query%26evil",
        ] {
            assert!(url(q).is_err(), "accepted {q}");
        }
        assert!(!query_ok(&"界".repeat(161)));
    }
    #[test]
    fn ranks_from_response_and_fixed_revision_links() {
        let mut first = page(1);
        first["url"] = "file:///somewhere".into();
        first["revisions"][0]["link"] = "https://arbitrary.invalid".into();
        let rows = parse(&response(vec![page(2), first])).unwrap();
        assert_eq!(rows[0].id, 11);
        assert_eq!(rows[0].revision, 101);
        assert_eq!(
            rows[0].url,
            "https://en.wikipedia.org/w/index.php?oldid=101"
        );
        assert_eq!(rows[1].id, 12);
        assert!(parse(br#"{"batchcomplete":true}"#).unwrap().is_empty());
    }
    #[test]
    fn duplicate_ranks_revisions_or_identifiers_fail() {
        for field in ["index", "pageid", "revisions"] {
            let mut second = page(2);
            second[field] = page(1)[field].clone();
            assert!(parse(&response(vec![page(1), second])).is_err());
        }
        assert!(parse(&response((1..=6).map(page).collect())).is_err());
        assert!(parse(&vec![b' '; MAX_BYTES + 1]).is_err());
    }
    #[test]
    fn malformed_or_partial_is_not_a_no_match() {
        for body in [
            r#"{}"#,
            r#"{"batchcomplete":true,"error":{}}"#,
            r#"{"batchcomplete":false}"#,
            r#"{"batchcomplete":true,"warnings":{}}"#,
            r#"{"batchcomplete":true,"batchcomplete":true}"#,
            r#"<html>not JSON</html>"#,
        ] {
            assert!(parse(body.as_bytes()).is_err());
        }
        for (k, v) in [
            ("pageid", json!(0)),
            ("ns", json!(2)),
            ("index", json!(0)),
            ("title", json!("")),
            ("missing", json!(true)),
            ("invalid", json!(true)),
            ("revisions", json!([])),
            ("revisions", json!([{"revid":0}])),
            ("revisions", json!([{"revid":MAX_SAFE+1}])),
        ] {
            let mut one = page(1);
            one[k] = v;
            assert!(parse(&response(vec![one])).is_err());
        }
    }
    #[test]
    fn inert_display_strings_no_control_marks() {
        let mut row = page(1);
        row["title"] = "A \u{202e} B".into();
        row["extract"] =
            format!("<script>alert(1)</script>\u{200b}\r\n{}", "海".repeat(1000)).into();
        let rows = parse(&response(vec![row])).unwrap();
        assert_eq!(rows[0].title, "A B");
        assert!(!rows[0].extract.contains(['<', '>', '\n', '\r', '\u{200b}']));
        assert!(rows[0].extract.chars().count() <= 801);
    }
    #[test]
    fn citation_must_be_from_returned_session_results() {
        let mut known = HashSet::new();
        let rows = parse(&response(vec![page(1)])).unwrap();
        assert!(checked_url(&known, 101).is_err());
        remember(&mut known, &rows);
        assert_eq!(checked_url(&known, 101).unwrap(), rows[0].url);
        assert!(checked_url(&known, 102).is_err());
        known.insert(0);
        assert!(checked_url(&known, 0).is_err());
        known.insert(u64::MAX);
        assert!(checked_url(&known, u64::MAX).is_err());
    }
    #[test]
    fn pre_dispatch_stop_and_invalid_query_never_reach_transport() {
        let tmp = Temp::new();
        let stopped = AtomicBool::new(true);
        assert!(search(&tmp.0, TERM.into(), &stopped, |_, _| panic!()).is_err());
        assert!(search(
            &tmp.0,
            "bad\nquery".into(),
            &AtomicBool::new(false),
            |_, _| panic!()
        )
        .is_err());
        assert_eq!(fs::read_dir(&tmp.0).unwrap().count(), 0);
    }
    #[test]
    fn signed_projection_binds_response_bytes_and_revision() {
        let tmp = Temp::new();
        let raw = response(vec![page(1)]);
        let r = search(&tmp.0, TERM.into(), &AtomicBool::new(false), |q, _| {
            assert_eq!(q, TERM);
            Ok(raw.clone())
        })
        .unwrap();
        let dir = tmp.0.join(format!("sources-{}", r.anchor.run));
        let plan = fs::read(dir.join("plan.json")).unwrap();
        assert!(!String::from_utf8_lossy(&plan).contains(TERM));
        let bytes_on_disk = fs::read(dir.join("receipts.jsonl")).unwrap();
        let chain = verify(&bytes_on_disk, &r.anchor).unwrap();
        assert_eq!(chain[0].plan_hash, hash(&plan));
        assert_eq!(chain[1].post_state_hash, hash(raw));
        let projection = |rows: &Vec<Source>| {
            hash(bytes(&(&r.query, rows, r.retrieved_utc_ms, r.attribution)).unwrap())
        };
        assert_eq!(chain[2].post_state_hash, projection(&r.results));
        let mut changed = r.results;
        changed[0].revision += 1;
        assert_ne!(chain[2].post_state_hash, projection(&changed));
        assert!(verify(&bytes_on_disk[1..], &r.anchor).is_err());
    }
    #[test]
    fn stopped_or_bad_response_cannot_yield_results() {
        let tmp = Temp::new();
        let stop = AtomicBool::new(false);
        let r = search(&tmp.0, TERM.into(), &stop, |_, s| {
            s.store(true, Ordering::SeqCst);
            Ok(response(vec![page(1)]))
        });
        assert_eq!(r.err().unwrap(), STOPPED);
        let dir = fs::read_dir(&tmp.0)
            .unwrap()
            .flatten()
            .find(|e| e.path().is_dir())
            .unwrap()
            .path();
        let anchor: Anchor =
            serde_json::from_slice(&fs::read(dir.join("anchor.json")).unwrap()).unwrap();
        let chain = verify(&fs::read(dir.join("receipts.jsonl")).unwrap(), &anchor).unwrap();
        assert_eq!(chain.last().unwrap().status, "failed");
    }
    #[test]
    #[ignore = "Sends the fixed public query Distributed computing to English Wikipedia once"]
    fn live_public_wikipedia() {
        let tmp = Temp::new();
        let r = search(&tmp.0, TERM.into(), &AtomicBool::new(false), fetch).unwrap();
        assert!((1..=MAX_RESULTS).contains(&r.results.len()));
        assert!(r
            .results
            .iter()
            .any(|s| s.title.eq_ignore_ascii_case(TERM) && !s.extract.is_empty()));
        for s in &r.results {
            eprintln!(
                "source {} revision {} excerpt chars {}",
                s.id,
                s.revision,
                s.extract.chars().count()
            );
        }
        eprintln!(
            "receipt records {} root {}",
            r.anchor.count, r.anchor.final_hash
        );
    }
}
