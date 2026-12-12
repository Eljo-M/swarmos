// SPDX-License-Identifier: MIT
use super::*;
fn example() -> Request {
    Request {
        title: "Prototype · 01".into(),
        width: 120,
        depth: 80,
        height: 24,
        recipient: "".into(),
    }
}
fn folder() -> PathBuf {
    let path = std::env::temp_dir().join(token());
    fs::create_dir(&path).unwrap();
    path
}
#[test]
fn studio_validation_prevents_unscoped_content() {
    for bad in [" ", "\u{202e}spoof", "Hi\r\nBcc: unsafe", &"a".repeat(73)] {
        assert!(Request {
            title: bad.to_string(),
            ..example()
        }
        .validate()
        .is_err())
    }
    for bad in [
        "a@b",
        "a..b@a.example",
        "a@-example.com",
        "a@example.com\nCc: b@example.com",
        "a@example.com,other@example.com",
    ] {
        assert!(Request {
            recipient: bad.to_owned(),
            ..example()
        }
        .validate()
        .is_err());
    }
    assert!(recipient("team+ops@example.org"));
    assert!(Request {
        height: 3,
        ..example()
    }
    .validate()
    .is_err());
    let d = Request {
        title: "🐝".repeat(72),
        ..example()
    }
    .draft();
    let raw = String::from_utf8(d.encode().unwrap()).unwrap();
    let (headers, body) = raw.split_once("\r\n\r\n").unwrap();
    assert!(!headers.contains("To: "));
    assert!(headers.starts_with("X-Unsent: 1\r\n"));
    assert!(headers.lines().all(|l| l.len() <= 78));
    assert_eq!(
        STANDARD.decode(body.replace("\r\n", "")).unwrap(),
        d.body.replace('\n', "\r\n").as_bytes()
    );
}
#[test]
fn preview_is_read_only_and_rejects_stale_approval() {
    let base = folder();
    let a = prepare(&base, example()).unwrap();
    let b = prepare(
        &base,
        Request {
            width: 125,
            ..example()
        },
    )
    .unwrap();
    assert_ne!(a.preview.plan_hash, b.preview.plan_hash);
    assert!(!a.dir.exists() && !b.dir.exists());
    assert!(run(
        &base,
        a.clone(),
        &b.preview.plan_hash,
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());
    assert!(run(
        &base,
        a.clone(),
        &a.preview.plan_hash,
        &AtomicBool::new(true),
        |_| {}
    )
    .is_err());
    assert_eq!(fs::read_dir(&base).unwrap().count(), 0);
}
#[test]
fn verified_project_outputs_bound_to_plan_and_never_replaced() {
    let base = folder();
    let plan = prepare(&base, example()).unwrap();
    let mut changed = plan.clone();
    changed.preview.code.text.push_str("unauthorized");
    let events = std::cell::RefCell::new(Vec::new());
    let (done, p) = run(
        &base,
        plan.clone(),
        &plan.preview.plan_hash,
        &AtomicBool::new(false),
        |e| events.borrow_mut().push((e.slot, e.stage)),
    )
    .unwrap();
    assert_eq!(done.anchor.count, 10);
    assert_eq!(done.files, PATHS);
    assert_eq!(events.borrow().len(), 6);
    for i in 0..3 {
        assert!(events.borrow().contains(&(i, "verified")))
    }
    for i in 0..6 {
        assert_eq!(hash(p.plan.read(i).unwrap()), plan.digests[i]);
    }
    assert!(run(
        &base,
        changed,
        &plan.preview.plan_hash,
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());
    let f = plan.dir.join(PATHS[2]);
    fs::write(&f, b"Manual change").unwrap();
    assert!(plan.read(2).is_err());
    assert!(run(
        &base,
        plan.clone(),
        &plan.preview.plan_hash,
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());
    assert_eq!(fs::read(f).unwrap(), b"Manual change");
}
#[test]
fn tampered_generated_file_cannot_be_written() {
    let base = folder();
    let mut plan = prepare(&base, example()).unwrap();
    plan.preview.code.text.push_str("\nthrow Error()");
    assert!(run(
        &base,
        plan.clone(),
        &plan.preview.plan_hash,
        &AtomicBool::new(false),
        |_| {}
    )
    .is_err());
    assert!(!plan.dir.join(PATHS[2]).exists());
    let a: Anchor =
        serde_json::from_slice(&fs::read(plan.dir.join("anchor.json")).unwrap()).unwrap();
    let chain = verify(&fs::read(plan.dir.join("receipts.jsonl")).unwrap(), &a).unwrap();
    assert_eq!(chain.last().unwrap().status, "failed");
}
