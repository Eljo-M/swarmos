// SPDX-License-Identifier: MIT
use super::*;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Barrier, Mutex},
};

const QUERY: &str = "solar photovoltaic energy";
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let work = repo.join("work");
        let dir = if work.is_dir() { work.as_path() } else { repo }
            .join(format!("research-test-{}", token()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn crossref(i: usize) -> Value {
    json!({"DOI":format!("10.1234/SOLAR{i}"),"title":[format!("Solar photovoltaic energy study {i}")],
        "container-title":["Synthetic Journal"],"issued":{"date-parts":[[2024]]},
        "author":[{"given":"Test","family":"Writer"}],"abstract":format!("<jats:p>Study {i} looks at the effects of photovoltaic panels and solar energy production across synthetic locations over several hypothetical years in a test fixture only.</jats:p>")})
}
fn alex(i: usize) -> Value {
    let mut index = json!({});
    let text=format!("Study {i} presents simulated data for solar photovoltaic energy returns over several decades across hypothetical fixture locations");
    for (n, word) in text.split_whitespace().enumerate() {
        index[word] = json!([n]);
    }
    json!({"doi":format!("https://doi.org/10.1234/solar{i}"),"title":format!("A solar photovoltaic energy report {i}"),
        "publication_year":2024,"is_retracted":false,"authorships":[{"author":{"display_name":"Fixture"}}],
        "primary_location":{"source":{"display_name":"Example"}},"abstract_inverted_index":index})
}
fn payload(name: &str, rows: Vec<Value>) -> Vec<u8> {
    if name == NAMES[0] {
        bytes(&json!({"status":"ok","message-type":"work-list","message":{"items":rows}})).unwrap()
    } else {
        bytes(&json!({"meta":{"count":rows.len()},"results":rows})).unwrap()
    }
}
pub(super) fn fixture_fetch(url: &reqwest::Url, _: &AtomicBool) -> Result<Vec<u8>> {
    Ok(if url.host_str() == Some("api.crossref.org") {
        payload(NAMES[0], (0..20).map(crossref).collect())
    } else {
        payload(NAMES[1], (10..40).map(alex).collect())
    })
}
#[test]
fn request_cannot_supply_any_endpoint_credentials_or_boolean_operators() {
    for bad in [
        "",
        "x",
        "a an the",
        "test@site.test",
        "test?secret",
        "test#123",
        "http://test",
        "test=key",
        "a\u{202e}b",
        "12345678",
        "APIkey abc",
        "token abc",
        "1234",
        "find my files",
        "a AND b",
        "topic\nother",
        " space",
        "space  query",
    ] {
        assert!(broker::addresses(bad, 30).is_err(), "{bad}");
    }
    for n in [0, 61, usize::MAX] {
        assert!(validate(QUERY, n).is_err());
    }
    let urls = broker::addresses(QUERY, 30).unwrap();
    for (i, url) in urls.iter().enumerate() {
        assert_eq!(url.scheme(), "https");
        assert_eq!(url.path(), "/works");
        assert_eq!(
            url.host_str().unwrap(),
            ["api.crossref.org", "api.openalex.org"][i]
        );
        assert_eq!(url.query_pairs().filter(|(_, v)| v == QUERY).count(), 1);
    }
    assert!(validate("énergie solaire", 60).is_ok());
    assert!(validate("可再生能源", 1).is_ok());
}

#[test]
fn markup_and_control_data_never_receive_authority() {
    assert_eq!(
        text::plain("<jats:p>Solar &amp; wind</jats:p>", 100).as_deref(),
        Some("Solar & wind")
    );
    for s in [
        "<script>run()</script>",
        "<iframe src='https://example.org'>",
        "<p",
        "&#x202e;hello",
        "a\u{2066}b",
        "<img src=x onerror=alert()>",
    ] {
        assert!(text::plain(s, 100).is_none(), "{s}");
    }
    assert_eq!(
        text::excerpt(&"word ".repeat(200), &text::terms(QUERY))
            .split_whitespace()
            .count(),
        22
    );
    assert_eq!(
        text::excerpt(&"文".repeat(300), &text::terms(QUERY))
            .chars()
            .count(),
        240
    );
}
#[test]
fn invalid_identifiers_retractions_and_irrelevant_records_are_not_counted() {
    let mut rows = vec![];
    for id in [
        "https://evil.example/",
        "10.1234/../other",
        "10.1234/a?b",
        "10.1234/a#fragment",
        "10.123/x",
        "10.1234/",
        "10.1234/%2F",
        "10.1234/https://example.com",
    ] {
        let mut row = crossref(0);
        row["DOI"] = id.into();
        rows.push(row);
    }
    let mut updated = crossref(2);
    updated["updated-by"] = json!([{"type":"retraction"}]);
    rows.push(updated);
    let mut withdrawn = crossref(3);
    withdrawn["title"] = json!(["RETRACTED Solar photovoltaic energy"]);
    rows.push(withdrawn);
    let mut unrelated = crossref(4);
    unrelated["title"] = json!(["Other work"]);
    unrelated["abstract"] = json!("No topic");
    rows.push(unrelated);
    let (_, items) = records::parse(
        NAMES[0],
        &payload(NAMES[0], rows),
        QUERY,
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(items.is_empty());
}
#[test]
fn valid_json_pointer_locates_real_inputs_and_all_counts_are_distinct() {
    let fixture = Fixture::new();
    let stop = AtomicBool::new(false);
    let progress = Mutex::new(Vec::new());
    let barrier = Barrier::new(2);
    let entry = collect(
        &fixture.0,
        QUERY,
        60,
        &stop,
        |url, stop| {
            barrier.wait();
            fixture_fetch(url, stop)
        },
        |e| progress.lock().unwrap().push((e.provider, e.stage)),
    )
    .unwrap();
    let result = entry.data;
    assert_eq!(result.sources.len(), 40);
    assert_eq!(result.abstracts, 40);
    assert_eq!(result.metadata_only, 0);
    assert!(!result.complete);
    assert_eq!(result.anchor.count, 5);
    let urls = broker::addresses(QUERY, 60).unwrap();
    let mut seen = std::collections::HashSet::new();
    for source in &result.sources {
        assert!(seen.insert(source.doi.clone()));
        assert!(source.excerpt.contains("Study"));
        let i = usize::from(source.provider == NAMES[1]);
        let raw = fixture_fetch(&urls[i], &stop).unwrap();
        assert_eq!(hash(&raw), result.providers[i].hash);
        let doc: Value = serde_json::from_slice(&raw).unwrap();
        let row = doc.pointer(&source.locator).unwrap();
        assert_eq!(
            row[["DOI", "doi"][i]]
                .as_str()
                .unwrap()
                .trim_start_matches("https://doi.org/")
                .to_ascii_lowercase(),
            source.doi
        );
    }
    assert_eq!(progress.lock().unwrap().len(), 4);
}
#[test]
fn metadata_only_gaps_duplicates_or_oversized_positions_cannot_inflate_abstracts() {
    let fixture = Fixture::new();
    let mut malformed = alex(2);
    malformed["abstract_inverted_index"] = json!({"single":[0,999999999]});
    let mut duplicate = alex(3);
    duplicate["abstract_inverted_index"] = json!({"A":[0],"B":[0]});
    let mut no_body = alex(4);
    no_body["abstract_inverted_index"] = Value::Null;
    let mut same_title = alex(5);
    same_title["title"] = alex(1)["title"].clone();
    let mut same_abstract = alex(6);
    same_abstract["abstract_inverted_index"] = alex(1)["abstract_inverted_index"].clone();
    let input = payload(
        NAMES[1],
        vec![
            alex(1),
            malformed,
            duplicate,
            no_body,
            same_title,
            same_abstract,
        ],
    );
    let entry = collect(
        &fixture.0,
        QUERY,
        30,
        &AtomicBool::new(false),
        |url, _| {
            if url.host_str() == Some("api.openalex.org") {
                Ok(input.clone())
            } else {
                Err("unavailable".into())
            }
        },
        |_| {},
    )
    .unwrap();
    assert_eq!((entry.data.abstracts, entry.data.metadata_only), (1, 3));
    assert_eq!(entry.data.providers[0].status, "failed");
    assert!(entry.data.sources[1..].iter().all(|s| s.excerpt.is_empty()));
}
#[test]
fn cache_verification_rejects_substitution_and_altered_anchors() {
    let fixture = Fixture::new();
    let mut cache = Cache::default();
    let entry = collect(
        &fixture.0,
        QUERY,
        30,
        &AtomicBool::new(false),
        fixture_fetch,
        |_| {},
    )
    .unwrap();
    let result = cache.store(entry).unwrap();
    assert!(result.complete);
    assert!(cache.get("another").is_err());
    cache.recent[0].data.sources[0].locator.push('0');
    assert!(cache.get(&result.run).is_err());
    cache.recent[0].data = result.clone();
    cache.recent[0].data.anchor.final_hash = hash("other");
    assert!(cache.get(&result.run).is_err());
    cache.recent[0].data = result.clone();
    cache.recent[0].receipts[20] ^= 1;
    assert!(cache.get(&result.run).is_err());
}
#[test]
fn stop_prevents_dispatch_and_late_replies() {
    let f = Fixture::new();
    let stop = AtomicBool::new(true);
    assert!(collect(&f.0, QUERY, 30, &stop, |_, _| panic!(), |_| panic!()).is_err());
    stop.store(false, Ordering::SeqCst);
    assert!(collect(
        &f.0,
        QUERY,
        30,
        &stop,
        |url, s| {
            stop.store(true, Ordering::SeqCst);
            fixture_fetch(url, s)
        },
        |_| {}
    )
    .is_err());
}

#[test]
#[ignore = "one approved public query to each of Crossref and OpenAlex, no credentials"]
fn approved_public_indexes() {
    let f = Fixture::new();
    let entry = collect(
        &f.0,
        QUERY,
        30,
        &AtomicBool::new(false),
        broker::fetch,
        |_| {},
    )
    .unwrap();
    let result = &entry.data;
    for p in &result.providers {
        println!("{} {} {} {}", p.name, p.status, p.returned, p.hash);
    }
    println!(
        "Run {} abstracts {} metadata {} complete {}",
        result.run, result.abstracts, result.metadata_only, result.complete
    );
    let locators = result
        .sources
        .iter()
        .map(|s| {
            json!({"id":s.id,"provider":s.provider,"doi":s.doi,
        "kind":s.kind,"locator":s.locator,"digest":s.digest})
        })
        .collect::<Vec<_>>();
    let redacted = json!({"anchor":result.anchor,"providers":result.providers,"retrieved_utc_ms":result.retrieved_utc_ms,
        "topic":QUERY,"requested":result.requested,"abstracts":result.abstracts,
        "metadata_only":result.metadata_only,"complete":result.complete,"locators":locators,
        "note":"Redacted locator list. Chain verifies response and projection commitments. Reproducing the full projection requires the original responses."});
    let work = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("work");
    let out = work.join(format!("research-locators-{}", result.run));
    fs::create_dir(&out).unwrap();
    create(&out.join("locators.json"), &bytes(&redacted).unwrap()).unwrap();
    create(&out.join("receipts.jsonl"), &entry.receipts).unwrap();
    let result = Cache::default().store(entry).unwrap();
    assert_eq!(result.abstracts, 30);
}
