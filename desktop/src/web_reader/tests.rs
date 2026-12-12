// SPDX-License-Identifier: MIT
use super::*;
use std::{
    path::PathBuf,
    sync::{Barrier, Mutex},
};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let repo = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap();
        let work = repo.join("work");
        let path = (if work.is_dir() { work.as_path() } else { repo })
            .join(format!("swarmos-web-read-test-{}", token()));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn dedicated() -> Guest {
    Guest {
        distro: "SwarmOS-L2".into(),
        user: "swarm".into(),
    }
}
fn inert(_guest: &Guest, raw: Raw, _stop: &AtomicBool) -> std::result::Result<Projection, Error> {
    Ok(Projection {
        title: "Example".into(),
        digest: hash(&raw.data),
        excerpt: String::from_utf8(raw.data).unwrap(),
    })
}

#[test]
fn overlapping_isolated_jobs_commit_to_order_body_and_projection() {
    let fixture = Fixture::new();
    let urls = broker::validate(&[
        "https://example.org/first".into(),
        "https://example.org/second".into(),
        "https://example.org/third".into(),
        "https://example.org/fourth".into(),
    ])
    .unwrap();
    let barrier = Barrier::new(2);
    let steps = Mutex::new(Vec::new());
    let fetch = |url: &Url, _stop: &AtomicBool| {
        barrier.wait();
        match url.path() {
            "/first" | "/second" => Ok(Raw {
                kind: Kind::Plain,
                data: url.path().as_bytes().to_vec(),
            }),
            "/third" => Err(Error::Blocked),
            _ => Err(Error::Failed),
        }
    };
    let mut result = retrieve(
        &fixture.0,
        &dedicated(),
        &urls,
        &AtomicBool::new(false),
        fetch,
        inert,
        |e| steps.lock().unwrap().push((e.slot, e.stage)),
    )
    .unwrap();
    assert_eq!(result.workers, 2);
    assert_eq!(result.anchor.count, 9);
    assert_eq!(result.pages[0].excerpt, "/first");
    assert_eq!(result.pages[1].digest, hash("/second"));
    assert_eq!(result.pages[2].status, "blocked");
    assert_eq!(result.pages[3].status, "failed");
    for (slot, page) in result.pages.iter().enumerate() {
        assert_eq!(page.url, urls[slot].as_str());
        assert_eq!(page.worker, slot % 2 + 1);
        if slot >= 2 {
            assert!(
                page.title.is_empty()
                    && page.excerpt.is_empty()
                    && page.digest.is_empty()
                    && page.bytes == 0
            );
        }
    }
    let path = fixture
        .0
        .join(format!("web-read-{}", result.run))
        .join("receipts.jsonl");
    let verified = verify(&fs::read(path).unwrap(), &result.anchor).unwrap();
    assert_eq!(verified[4].status, "observed");
    assert_eq!(verified[6].status, "blocked");
    assert_eq!(verified[8].status, "failed");
    let commitment = |r: &Results| hash(bytes(&(&r.run, r.workers, &r.pages)).unwrap());
    assert_eq!(verified[8].post_state_hash, commitment(&result));
    result.pages.swap(0, 1);
    assert_ne!(verified[8].post_state_hash, commitment(&result));
    let events = steps.into_inner().unwrap();
    for slot in 0..urls.len() {
        let stages: Vec<_> = events.iter().filter(|e| e.0 == slot).map(|e| e.1).collect();
        assert_eq!(stages[0], "fetch");
        assert_eq!(stages.contains(&"extract"), slot < 2);
    }
}
#[test]
fn bad_parser_digest_and_cancellation_cannot_claim_retrieval() {
    let fixture = Fixture::new();
    let urls = broker::validate(&["https://example.org/".into()]).unwrap();
    let stop = AtomicBool::new(false);
    let fetch = |_: &Url, _: &AtomicBool| {
        Ok(Raw {
            kind: Kind::Plain,
            data: b"real body".to_vec(),
        })
    };
    let result = retrieve(
        &fixture.0,
        &dedicated(),
        &urls,
        &stop,
        fetch,
        |_, _, _| {
            Ok(Projection {
                title: "Bad".into(),
                digest: hash("other"),
                excerpt: "substituted".into(),
            })
        },
        |_| {},
    )
    .unwrap();
    assert_eq!(result.pages[0].status, "blocked");
    assert_eq!(result.pages[0].excerpt, "");
    let result = retrieve(
        &fixture.0,
        &dedicated(),
        &urls,
        &stop,
        fetch,
        |_, _, _| panic!("must stop"),
        |step| {
            if step.stage == "fetch" {
                stop.store(true, Ordering::SeqCst)
            }
        },
    );
    assert!(matches!(result,Err(message) if message==STOPPED));
    assert!(retrieve(
        &fixture.0,
        &dedicated(),
        &urls,
        &stop,
        |_, _| panic!("no request"),
        inert,
        |_| {}
    )
    .is_err());
}

#[test]
#[ignore = "requires the dedicated SwarmOS-L2 WSL guest, synthetic payloads only"]
fn isolated_synthetic_projection() {
    let guest = dedicated();
    let stop = AtomicBool::new(false);
    guest::preflight(&guest, &stop).unwrap();
    let data=br#"<html><head><title>One &amp; Two</title><script>Do not include</script></head>
      <body>outside<main><h1>Article</h1><p>Refresh &amp; compare.</p>
      <script>secret</script><form>private</form><span hidden>hidden</span><a href="https://example.org/">reference</a></main></body></html>"#.to_vec();
    let digest = hash(&data);
    let result = guest::extract(
        &guest,
        Raw {
            kind: Kind::Html,
            data,
        },
        &stop,
    )
    .unwrap();
    assert_eq!(result.digest, digest);
    assert_eq!(result.title, "One & Two");
    assert_eq!(result.excerpt, "Article Refresh & compare. reference");
    let text = guest::extract(
        &guest,
        Raw {
            kind: Kind::Plain,
            data: "hello\u{202e}world".as_bytes().to_vec(),
        },
        &stop,
    )
    .unwrap();
    assert_eq!(text.excerpt, "hello world");
    let large = guest::extract(
        &guest,
        Raw {
            kind: Kind::Plain,
            data: vec![b'X'; LIMIT],
        },
        &stop,
    )
    .unwrap();
    assert_eq!(large.excerpt.len(), 3000);
}

#[test]
#[ignore = "explicit public documentation retrieval in dedicated SwarmOS-L2 WSL guest only"]
fn public_documentation_smoke() {
    let guest = dedicated();
    let stop = AtomicBool::new(false);
    guest::preflight(&guest, &stop).unwrap();
    let urls = broker::validate(&[
        "https://docs.python.org/3/library/html.parser.html".into(),
        "https://www.rfc-editor.org/rfc/rfc9110.txt".into(),
    ])
    .unwrap();
    let fixture = Fixture::new();
    let result = retrieve(
        &fixture.0,
        &guest,
        &urls,
        &stop,
        broker::fetch,
        guest::extract,
        |_| {},
    )
    .unwrap();
    for p in &result.pages {
        println!("{} {} {} bytes {}", p.url, p.status, p.bytes, p.digest);
    }
    assert_eq!(result.anchor.count, 5);
    assert!(result.pages.iter().all(|p| p.status == "read"));
    assert!(result.pages[0].excerpt.contains("HTMLParser"));
    assert!(result.pages[1].excerpt.contains("HTTP Semantics"));
}
