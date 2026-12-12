// SPDX-License-Identifier: MIT
use super::*;
use std::path::PathBuf;

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let temp = std::env::temp_dir().join(format!("swarmos-handoff-test-{}", token()));
        fs::create_dir(&temp).unwrap();
        Self(temp)
    }
    fn evidence(&self, prefix: &str, op: &str, status: &str, body: &[u8]) -> Anchor {
        let run = token();
        let dir = self.0.join(format!("{prefix}-{run}"));
        fs::create_dir(&dir).unwrap();
        let mut c = Chain::new(
            &dir.join("receipts.jsonl"),
            &run,
            &hash(token()),
            identity(&self.0).unwrap(),
        )
        .unwrap();
        create(&dir.join("plan.json"), b"synthetic").unwrap();
        create(&dir.join("Verified.txt"), body).unwrap();
        c.record(
            &hash("synthetic"),
            &hash("policy"),
            &hash("before"),
            &hash(body),
            op,
            status,
            "none",
        )
        .unwrap();
        let anchor = c.anchor.clone();
        drop(c);
        create(&dir.join("anchor.json"), &bytes(&anchor).unwrap()).unwrap();
        anchor
    }
    fn draft(&self) -> Anchor {
        self.evidence(
            "windows",
            "notepad.snapshot",
            "verified",
            b"Synthetic private subject",
        )
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn row(tool: &str, subject: &str, after: Option<usize>) -> Row {
    Row {
        input: None,
        tool: tool.into(),
        subject: subject.into(),
        after,
        count: 1,
    }
}
fn jobs() -> Vec<Row> {
    vec![
        row("notepad", "Synthetic private subject", None),
        row("local", "Next synthetic lookup", Some(0)),
    ]
}

#[test]
fn accepted_collection_supplies_only_the_reviewed_full_export() {
    let f = Fixture::new();
    let mut t = Task::default();
    let stop = AtomicBool::new(false);
    let query = "solar photovoltaic energy";
    let mut search = row("research", query, None);
    search.count = 3;
    let output = row("research_export", "Create a cited presentation", Some(0));
    let rev = revise(
        &f.0,
        &mut t.handoffs,
        None,
        None,
        vec![search, output],
        &stop,
    )
    .unwrap()
    .anchor
    .run;
    let c = t
        .research
        .store(crate::research::queue_fixture(&f.0, query, 3, &stop).unwrap())
        .unwrap();
    let bind = |t: &Task, run: &str, ids: &[usize]| {
        serde_json::from_value::<export::Binding>(json!({"revision":rev,"slot":1}))
            .unwrap()
            .bind(&f.0, t, run, ids, &stop)
    };
    let ids = [1, 2, 3];
    t.handoffs.research(query, c.abstracts, &c.anchor);
    assert!(bind(&t, &c.run, &ids).is_err());
    grant(&f, &mut t, &rev, 0, &c.anchor).unwrap();
    assert!(bind(&t, &token(), &ids).is_err());
    assert!(bind(&t, &c.run, &[1, 2]).is_err());
    assert!(bind(&t, &c.run, &[1, 1, 3]).is_err());
    assert!(bind(&t, &c.run, &[3, 2, 1]).is_err());
    let loc =
        f.0.join(format!("research-{}", c.run))
            .join("locators.json");
    let bound = bind(&t, &c.run, &ids).unwrap();
    let done = crate::research_export::queue_fixture(&f.0, &c, &ids, &stop).unwrap();
    let a = done.queue_anchor();
    assert!(!loc.exists());
    assert!(grant(&f, &mut t, &rev, 1, a).is_err());
    bound.publish(&f.0, &mut t, &done, &stop).unwrap();
    let projected = fs::read(&loc).unwrap();
    assert!(!String::from_utf8_lossy(&projected).contains("excerpt"));
    bind(&t, &c.run, &ids).unwrap();
    fs::write(&loc, b"changed").unwrap();
    assert!(bind(&t, &c.run, &ids).is_err());
    assert!(grant(&f, &mut t, &rev, 1, a).is_err());
    assert_eq!(fs::read(&loc).unwrap(), b"changed");
    fs::write(&loc, projected).unwrap();
    let path =
        f.0.join(format!("research-{}", a.run))
            .join("Briefing.pptx");
    let original = fs::read(&path).unwrap();
    fs::write(&path, b"changed").unwrap();
    assert!(grant(&f, &mut t, &rev, 1, a).is_err());
    fs::write(path, original).unwrap();
    grant(&f, &mut t, &rev, 1, a).unwrap();
    assert!(bind(&t, &c.run, &ids).is_err());
}
#[test]
fn research_requires_exact_topic_and_budget_and_a_pinned_collection() {
    let f = Fixture::new();
    let mut t = Task::default();
    let mut item = row("research", "Solar cells", None);
    assert_ne!(
        item.commitment(0).unwrap(),
        hash(bytes(&("queue.job.v1", 0, &item)).unwrap())
    );
    for n in [0, 1, 12, 30, 60, 61] {
        item.count = n;
        assert_eq!(item.valid(0), (1..=60).contains(&n));
    }
    let local = row("local", "paper", None);
    assert_eq!(
        local.commitment(1).unwrap(),
        hash(bytes(&("queue.job.v1", 1, &local)).unwrap())
    );
    item.count = 8;
    let review = revise(
        &f.0,
        &mut t.handoffs,
        None,
        None,
        vec![item.clone(), local.clone()],
        &AtomicBool::new(false),
    )
    .unwrap();
    let a = f.evidence("research", "research.collection", "observed", b"synthetic");
    for (topic, n) in [
        ("Solar cells", 7),
        ("Solar cells", 30),
        ("Solar cells", 1),
        ("Solar", 8),
    ] {
        t.handoffs.research(topic, n, &a);
        assert!(!t.handoffs.results.contains_key(&a.run));
    }
    t.handoffs.research(&item.subject, item.count, &a);
    let observation = &t.handoffs.results[&a.run];
    assert_eq!(
        observation.scope,
        hash("queue.result.v2/research/8/Solar cells")
    );
    assert!(observation.matches(&item));
    assert!(grant(&f, &mut t, &review.anchor.run, 0, &a).is_err()); // no cached collection
    item.count = 9;
    let updated = revise(
        &f.0,
        &mut t.handoffs,
        None,
        Some(review.anchor.run),
        vec![item, local],
        &AtomicBool::new(false),
    )
    .unwrap();
    assert!(grant(&f, &mut t, &updated.anchor.run, 0, &a).is_err());
}
fn start(f: &Fixture, t: &mut Task) -> String {
    revise(
        &f.0,
        &mut t.handoffs,
        None,
        None,
        jobs(),
        &AtomicBool::new(false),
    )
    .unwrap()
    .anchor
    .run
}
fn grant(f: &Fixture, t: &mut Task, revision: &str, slot: usize, a: &Anchor) -> Result<Acceptance> {
    accept(
        &f.0,
        t,
        revision.into(),
        slot,
        a.run.clone(),
        &AtomicBool::new(false),
        |_| Ok(()),
    )
}

#[test]
fn accepted_parent_required_before_observing_dependent() {
    let f = Fixture::new();
    let mut t = Task::default();
    let rev = start(&f, &mut t);
    let draft = f.draft();
    let early = f.evidence("find", "local.find", "observed", b"early");
    t.handoffs.local("Next synthetic lookup", 1, &early);
    assert!(grant(&f, &mut t, &rev, 1, &early).is_err());
    t.handoffs.notepad("Other private subject", &draft);
    assert!(grant(&f, &mut t, &rev, 0, &draft).is_err());
    t.handoffs.notepad(&jobs()[0].subject, &draft);
    assert!(grant(&f, &mut t, &rev, 1, &draft).is_err());
    let first = grant(&f, &mut t, &rev, 0, &draft).unwrap();
    assert!(grant(&f, &mut t, &rev, 0, &draft).is_err());
    assert!(grant(&f, &mut t, &rev, 1, &early).is_err());
    let next = f.evidence("find", "local.find", "observed", b"late");
    t.handoffs.local("Next synthetic lookup", 1, &next);
    let second = grant(&f, &mut t, &rev, 1, &next).unwrap();
    for run in [&rev, &first.anchor.run, &second.anchor.run] {
        let dir = f.0.join(format!("handoff-{run}"));
        let doc = fs::read_to_string(dir.join("commitments.json")).unwrap();
        assert!(!doc.contains("private") && !doc.contains("synthetic"));
        if run == &second.anchor.run {
            assert!(doc.contains(&first.anchor.final_hash))
        }
    }
}
#[test]
fn signed_receipt_alone_cannot_alter_native_scope_or_status() {
    let f = Fixture::new();
    let mut t = Task::default();
    let rev = start(&f, &mut t);
    for (op, status) in [
        ("notepad.snapshot", "failed"),
        ("access.readback", "verified"),
        ("notepad.snapshot", "observed"),
    ] {
        let forged = f.evidence("windows", op, status, b"Synthetic private subject");
        t.handoffs.notepad(&jobs()[0].subject, &forged);
        assert!(grant(&f, &mut t, &rev, 0, &forged).is_err());
    }
    assert!(grant(&f, &mut t, &rev, 99, &f.draft()).is_err());
    assert!(t.handoffs.revisions[&rev].accepted.is_empty());
}
#[test]
fn receipt_and_bytes_rechecked_after_native_prompt() {
    let f = Fixture::new();
    let mut t = Task::default();
    let rev = start(&f, &mut t);
    let a = f.draft();
    t.handoffs.notepad(&jobs()[0].subject, &a);
    let dir = f.0.join(format!("windows-{}", a.run));
    let result = accept(
        &f.0,
        &mut t,
        rev.clone(),
        0,
        a.run.clone(),
        &AtomicBool::new(false),
        |prompt| {
            assert!(prompt.contains(&a.final_hash));
            fs::write(dir.join("Verified.txt"), "changed").unwrap();
            Ok(())
        },
    );
    assert!(result.is_err());
    fs::write(dir.join("Verified.txt"), jobs()[0].subject.as_bytes()).unwrap();
    fs::write(dir.join("receipts.jsonl"), b"no chain").unwrap();
    assert!(grant(&f, &mut t, &rev, 0, &a).is_err());
}
#[test]
fn denial_and_stop_do_not_certify() {
    let f = Fixture::new();
    let mut t = Task::default();
    let rev = start(&f, &mut t);
    let a = f.draft();
    t.handoffs.notepad(&jobs()[0].subject, &a);
    let stop = AtomicBool::new(false);
    assert!(
        accept(&f.0, &mut t, rev.clone(), 0, a.run.clone(), &stop, |_| Err(
            "declined".into()
        ))
        .is_err()
    );
    assert!(
        accept(&f.0, &mut t, rev.clone(), 0, a.run.clone(), &stop, |_| {
            stop.store(true, Ordering::SeqCst);
            Ok(())
        })
        .is_err()
    );
    assert!(t.handoffs.revisions[&rev].accepted.is_empty());
}
#[test]
fn revision_retains_only_unchanged_prerequisites() {
    let f = Fixture::new();
    let mut t = Task::default();
    let rev = start(&f, &mut t);
    let a = f.draft();
    t.handoffs.notepad(&jobs()[0].subject, &a);
    grant(&f, &mut t, &rev, 0, &a).unwrap();
    let next = f.evidence("find", "local.find", "observed", b"next");
    t.handoffs.local(&jobs()[1].subject, 2, &next);
    grant(&f, &mut t, &rev, 1, &next).unwrap();
    let stop = AtomicBool::new(false);
    let mut v = jobs();
    v.push(row("unsupported", "", None));
    let other = revise(
        &f.0,
        &mut t.handoffs,
        None,
        Some(rev.clone()),
        v.clone(),
        &stop,
    )
    .unwrap();
    assert_eq!(other.accepted, vec![0, 1]);
    assert!(grant(&f, &mut t, &rev, 0, &a).is_err());
    v[0].subject.push('!');
    let amended = revise(
        &f.0,
        &mut t.handoffs,
        None,
        Some(other.anchor.run),
        v,
        &stop,
    )
    .unwrap();
    assert!(amended.accepted.is_empty());
}
#[test]
fn observation_cannot_be_replayed_in_another_revision() {
    let f = Fixture::new();
    let mut t = Task::default();
    let rev = start(&f, &mut t);
    let a = f.draft();
    t.handoffs.notepad(&jobs()[0].subject, &a);
    let new = start(&f, &mut t);
    assert!(grant(&f, &mut t, &new, 0, &a).is_err());
    grant(&f, &mut t, &rev, 0, &a).unwrap();
    assert!(grant(&f, &mut t, &new, 0, &a).is_err());
}
#[test]
fn invalid_dependency_count_or_unpinned_source_never_reaches_approval() {
    let f = Fixture::new();
    let mut t = Task::default();
    for kind in 0..7 {
        let mut v = jobs();
        let mut source = None;
        match kind {
            0 => v[0].after = Some(1),
            1 => v[1].after = Some(1),
            2 => v[1].count = 2,
            3 => v[1].subject.push('\u{202e}'),
            4 => v[1].tool = "unknown".into(),
            5 => source = Some(token()),
            _ => v.clear(),
        }
        assert!(revise(
            &f.0,
            &mut t.handoffs,
            source,
            None,
            v,
            &AtomicBool::new(false)
        )
        .is_err());
    }
    assert!(t.handoffs.revisions.is_empty());
}
#[test]
fn stale_revision_fails_on_modified_commitments() {
    let f = Fixture::new();
    let mut t = Task::default();
    let rev = start(&f, &mut t);
    let a = f.draft();
    t.handoffs.notepad(&jobs()[0].subject, &a);
    fs::write(f.0.join(format!("handoff-{rev}/commitments.json")), b"{}").unwrap();
    assert!(grant(&f, &mut t, &rev, 0, &a).is_err());
}
