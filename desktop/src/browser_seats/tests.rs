// SPDX-License-Identifier: MIT
use super::*;
use std::path::PathBuf;
struct Temp(PathBuf);
impl Temp {
    fn new() -> Self {
        let dir = std::env::temp_dir().join(format!("swarmos-browser-{}", token()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
}
impl Drop for Temp {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn project(base: &Path) -> (String, Task) {
    let p = studio::prepare(
        base,
        studio::Request {
            title: "Browser test".into(),
            width: 120,
            depth: 80,
            height: 24,
            recipient: String::new(),
        },
    )
    .unwrap();
    let hash = p.preview.plan_hash.clone();
    let (done, project) = studio::run(base, p, &hash, &AtomicBool::new(false), |_| {}).unwrap();
    let mut t = Task::default();
    let id = done.anchor.run;
    t.projects.insert(id.clone(), project);
    (id, t)
}
#[test]
fn only_escaped_renderer_output() {
    let p = work_products::render(
        "page",
        "Field report",
        "## Summary\n<script>fetch('http://127.0.0.1/')</script>",
    )
    .unwrap();
    let doc = page(&p.text, p.bytes.clone()).unwrap();
    assert!(!String::from_utf8(doc).unwrap().contains("<script>"));
    for extra in [
        "<img src=http://127.0.0.1/>",
        "<link href=file:///C:/a>",
        "<script>alert(1)</script>",
        "<form method=post>",
        "<meta http-equiv=refresh>",
    ] {
        let mut bytes = p.bytes.clone();
        bytes.extend(extra.as_bytes());
        assert!(page(&p.text, bytes).is_err());
    }
}
#[test]
fn no_raw_or_foreign_handles() {
    let t = Task::default();
    for id in [
        "",
        "../x",
        "https://example.com",
        "C:\\project",
        "http://169.254.169.254/",
        "00000000000000000000000000000000",
    ] {
        assert!(source(Path::new("."), &t, id, None).is_err());
        assert!(source(Path::new("."), &t, id, Some(0)).is_err());
    }
}
#[test]
fn sealed_studio_refuses_substitutions() {
    let dir = Temp::new();
    let (id, t) = project(&dir.0);
    let src = source(&dir.0, &t, &id, None).unwrap();
    assert_eq!(src.data.len(), 3);
    assert!(source(&dir.0, &t, &id, Some(0)).is_err());
    for file in [
        "code/app.js",
        "code/index.html",
        "code/style.css",
        "plan.json",
        "anchor.json",
        "receipts.jsonl",
    ] {
        let path = dir.0.join(format!("studio-{id}")).join(file);
        let original = fs::read(&path).unwrap();
        fs::write(&path, b"swapped").unwrap();
        assert!(source(&dir.0, &t, &id, None).is_err());
        fs::write(&path, &original).unwrap();
    }
}
#[test]
fn cancellation_precedes_launch() {
    assert!(guest::run(&AtomicBool::new(true), None, |_, _, _| panic!()).is_err());
}
#[test]
#[ignore = "dedicated SwarmOS-L2 with the pinned browser runtime, synthetic projects only"]
fn isolated_browser_roundtrip() {
    let dir = Temp::new();
    let (id, t) = project(&dir.0);
    let source = source(&dir.0, &t, &id, None).unwrap();
    let stop = AtomicBool::new(false);
    guest::run(&stop, None, |_, _, _| panic!()).expect("availability");
    let html = work_products::render(
        "page",
        "Local field notes",
        "## Test\nAn observation with accented text and a number 42.",
    )
    .unwrap();
    let static_source = Source {
        anchor: source.anchor.clone(),
        slot: Some(1),
        part: None,
        data: vec![page(&html.text, html.bytes).unwrap()],
    };
    for s in [&source, &static_source] {
        let report = execute(&dir.0, s, &stop, |_| {}).expect("two verified seats");
        assert_eq!(report.anchor.count, 8);
        assert_eq!(report.seats.len(), 2);
        assert!(report.seats.iter().all(|s| s.issues.is_empty()));
        assert_ne!(report.seats[0].hash, report.seats[1].hash);
        eprintln!(
            "{} ms overlap; {:?}",
            report.overlap_ms,
            report
                .seats
                .iter()
                .map(|s| s.elapsed_ms)
                .collect::<Vec<_>>()
        );
    }
}
