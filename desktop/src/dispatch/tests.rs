// SPDX-License-Identifier: MIT
use super::*;
#[test]
fn reject_self_dependency() {
    let lane = Lane {
        role: "Editor".into(),
        task: "Make a copy".into(),
        tool: "edit".into(),
        after: Some(0),
    };
    assert!(validate_jobs(&[lane]).is_err());
}

use serde_json::Value;
use std::cell::RefCell;

const SOURCE: &str = "\u{feff}// Café · source\r\nlet count = 7;\r\n";
const ORIGINAL: &str = "count = 7";
const UPDATE: &str = "count = 42";
const AGGREGATE: &str = "column\tblank\tnumeric\tsum\n1\t1\t2\t42\n";

struct Fixture {
    root: PathBuf,
    path: PathBuf,
    source: source_tool::Plan,
    chat: chat::Conversation,
}
impl Fixture {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("work-scheduler-{}", token()));
        fs::create_dir(&root).unwrap();
        let path = root.join("source.rs");
        create(&path, SOURCE.as_bytes()).unwrap();
        let source = source_tool::prepare(path.clone(), None).unwrap();

        // Offline input to the table worker. This signs only the known test
        // aggregate, without claiming a WSL run or starting a guest or model.
        let mut table = Chain::new(
            &root.join("test-summary.jsonl"),
            &token(),
            &hash(token()),
            identity(&root).unwrap(),
        )
        .unwrap();
        let summary = "CSV with header · 3 data rows\nColumn 1 · 1 blank, 2 numeric, sum 42\n";
        let plan = hash("fixture-only");
        table
            .record(
                &plan,
                &hash("local-fixture"),
                &plan,
                &hash(summary),
                "test.summary",
                "observed",
                "none",
            )
            .unwrap();
        let mut chat = chat::Conversation::default();
        chat.analysis = Some(Analysis {
            columns: vec![["1", "1", "2", "42"].map(str::to_string)],
            summary: summary.into(),
            anchor: table.anchor.clone(),
        });
        Self {
            root,
            path,
            source,
            chat,
        }
    }
    fn preview(&self, jobs: Vec<Lane>) -> Plan {
        prepare(
            &self.root,
            &self.chat,
            Some(&self.source),
            "Inspect, edit one copy and export aggregates".into(),
            "",
            jobs,
            ORIGINAL,
            UPDATE,
            BTreeMap::new(),
        )
        .unwrap()
    }
    fn run(&self, p: Plan, stop: &AtomicBool, emit: impl Fn(Step)) -> Result<Done> {
        let approval = p.preview.plan_hash.clone();
        run(&self.root, p, &approval, stop, emit)
    }
    fn complete(&self, p: Plan) -> Done {
        assert!(p.model_use().is_none() && p.calls.is_empty());
        let done = self.run(p, &AtomicBool::new(false), |_| {}).unwrap();
        assert!(done.complete && done.issues.is_empty());
        done.validated_outputs(&self.root).unwrap();
        done
    }
    fn unchanged(&self) {
        assert_eq!(fs::read(&self.path).unwrap(), SOURCE.as_bytes());
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        for name in ["source.rs", "test-summary.jsonl", "device.dpapi"] {
            let _ = fs::remove_file(self.root.join(name));
        }
        // No recursive cleanup. All test output names are known synthetic files.
        for dir in fs::read_dir(&self.root).unwrap().flatten() {
            if !dir.file_name().to_string_lossy().starts_with("work-")
                || !dir.file_type().is_ok_and(|t| t.is_dir())
            {
                continue;
            }
            for name in [
                "plan.json",
                "anchor.json",
                "receipts.jsonl",
                "01-Inspector-inspect.txt",
                "02-Editor-edit.rs",
                "03-Analyst-table.tsv",
                "01-Inspector-inspect.copy.txt",
                "untracked.txt",
                "altered.txt",
            ] {
                let _ = fs::remove_file(dir.path().join(name));
            }
            let _ = fs::remove_dir(dir.path());
        }
        let _ = fs::remove_dir(&self.root);
    }
}

fn lanes(second: Option<usize>, third: Option<usize>) -> Vec<Lane> {
    [
        ("Inspector", "Review the selected source", "inspect", None),
        (
            "Editor",
            "Update the named constant in a copy",
            "edit",
            second,
        ),
        ("Analyst", "Save the aggregate figures", "table", third),
    ]
    .into_iter()
    .map(|(role, task, tool, after)| Lane {
        role: role.into(),
        task: task.into(),
        tool: tool.into(),
        after,
    })
    .collect()
}

fn receipts(done: &Done) -> Vec<Body> {
    let folder = Path::new(&done.folder);
    let raw = fs::read(folder.join("plan.json")).unwrap();
    assert_eq!(hash(&raw), done.plan_hash);
    let plan: Value = serde_json::from_slice(&raw).unwrap();
    let policy = hash(bytes(&plan["grant"]).unwrap());
    let rows = verify(
        &fs::read(folder.join("receipts.jsonl")).unwrap(),
        &done.anchor,
    )
    .unwrap();
    assert_eq!(rows.len(), done.anchor.count);
    assert_eq!(rows[0].tool_invocations, ["work.approve"]);
    let mut prev = &done.plan_hash;
    for row in &rows {
        assert_eq!(&row.pre_state_hash, prev);
        assert_eq!(row.plan_hash, done.plan_hash);
        assert_eq!(row.policy_proof, policy);
        assert_eq!(row.tool_invocations.len(), 1);
        prev = &row.post_state_hash;
    }
    let last = rows.last().unwrap();
    let (terminal, status) = if done.complete {
        ("work.complete", "verified")
    } else {
        ("work.partial", "failed")
    };
    assert_eq!(last.tool_invocations, [terminal]);
    assert_eq!(last.status, status);
    for p in &done.results {
        let event = format!("work.{}.{}.readback", p.slot, p.tool);
        let digest = hash(fs::read(folder.join(&p.file)).unwrap());
        assert_eq!(p.hash, digest);
        assert_eq!(
            rows.iter()
                .filter(|r| r.tool_invocations == [event.as_str()]
                    && r.status == "verified"
                    && r.pre_state_hash == digest
                    && r.post_state_hash == digest)
                .count(),
            1
        );
    }
    rows
}
fn position(rows: &[Body], event: &str) -> usize {
    rows.iter()
        .position(|r| r.tool_invocations == [event])
        .unwrap()
}

#[test]
fn local_workers_prepare_together_and_preserve_original() {
    let f = Fixture::new();
    let p = f.preview(lanes(None, None));
    assert!(!p.dir.exists() && p.model_use().is_none());
    let preview = p.preview.clone();
    assert_eq!(
        preview.files,
        [
            "01-Inspector-inspect.txt",
            "02-Editor-edit.rs",
            "03-Analyst-table.tsv"
        ]
    );
    let change = preview.change.unwrap();
    assert_eq!(change.line, 2);
    let revised = SOURCE.replace(ORIGINAL, UPDATE);
    assert_eq!(change.updated_digest, hash(&revised));
    let manifest: Value = serde_json::from_slice(&p.manifest).unwrap();
    assert_eq!(manifest["grant"]["apps"], json!([]));
    assert_eq!(manifest["grant"]["domains"], json!([]));
    assert_eq!(
        manifest["grant"]["tools"],
        json!(["edit", "inspect", "table"])
    );
    assert!(!String::from_utf8(p.manifest.clone())
        .unwrap()
        .contains(ORIGINAL));
    let done = f.complete(p.clone());
    let rows = receipts(&done);
    assert_eq!(rows.len(), 11);
    // Inspect scheduler order, independent of OS thread scheduling and speed.
    // Three preparations must precede the first serialized output write.
    assert_eq!(position(&rows, "work.0.inspect.prepare"), 1);
    assert_eq!(position(&rows, "work.1.edit.prepare"), 2);
    assert_eq!(position(&rows, "work.2.table.prepare"), 3);
    let results = done.review_targets(&f.root).unwrap();
    assert_eq!(
        results.iter().map(|r| r.slot).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    let report = fs::read_to_string(p.dir.join(&results[0].file)).unwrap();
    assert!(report.contains(&hash(SOURCE)) && !report.contains(ORIGINAL));
    assert_eq!(
        fs::read(p.dir.join(&results[1].file)).unwrap(),
        revised.as_bytes()
    );
    assert_eq!(
        fs::read(p.dir.join(&results[2].file)).unwrap(),
        AGGREGATE.as_bytes()
    );
    f.unchanged();
    assert!(f
        .run(p, &AtomicBool::new(false), |_| panic!("replayed approval"))
        .is_err());
    done.validated_outputs(&f.root).unwrap();
}

#[test]
fn dependency_requires_signed_readback_before_next_preparation() {
    let f = Fixture::new();
    let p = f.preview(lanes(Some(0), Some(1)));
    let events = RefCell::new(Vec::new());
    let done = f
        .run(p, &AtomicBool::new(false), |event| {
            events.borrow_mut().push((event.slot, event.stage))
        })
        .unwrap();
    let rows = receipts(&done);
    assert!(done.complete);
    assert!(position(&rows, "work.0.inspect.readback") < position(&rows, "work.1.edit.prepare"));
    assert!(position(&rows, "work.1.edit.readback") < position(&rows, "work.2.table.prepare"));
    assert_eq!(
        events.into_inner(),
        [
            (0, "waiting"),
            (1, "waiting"),
            (2, "waiting"),
            (0, "working"),
            (0, "verified"),
            (1, "working"),
            (1, "verified"),
            (2, "working"),
            (2, "verified")
        ]
    );
    f.unchanged();
}

#[test]
fn output_collision_blocks_only_dependents_and_never_overwrites() {
    let f = Fixture::new();
    let p = f.preview(lanes(Some(0), None));
    let existing = p.dir.join(&p.preview.files[0]);
    let dependent = p.dir.join(&p.preview.files[1]);
    let done = f
        .run(p, &AtomicBool::new(false), |e| {
            if (e.slot, e.stage) == (0, "working") {
                create(&existing, b"preexisting file").unwrap()
            }
        })
        .unwrap();
    assert!(!done.complete);
    assert!(done.validated_outputs(&f.root).is_err());
    assert_eq!(
        done.issues.iter().map(|i| i.slot).collect::<Vec<_>>(),
        [0, 1]
    );
    assert_eq!(done.results.len(), 1);
    assert_eq!(done.results[0].slot, 2);
    assert_eq!(done.results[0].text, AGGREGATE);
    assert_eq!(fs::read(&existing).unwrap(), b"preexisting file");
    assert!(!dependent.exists());
    let rows = receipts(&done);
    assert!(position(&rows, "work.0.inspect.stop") < position(&rows, "work.1.blocked"));
    assert!(!rows
        .iter()
        .any(|r| r.tool_invocations == ["work.1.edit.prepare"]));
    f.unchanged();
}

#[test]
fn source_rechecked_in_worker_and_failure_cascades() {
    let f = Fixture::new();
    let p = f.preview(lanes(Some(0), Some(1)));
    let changed = b"external revision after preflight";
    let done = f
        .run(p.clone(), &AtomicBool::new(false), |e| {
            if (e.slot, e.stage) == (0, "working") {
                fs::write(&f.path, changed).unwrap()
            }
        })
        .unwrap();
    assert!(!done.complete && done.results.is_empty());
    assert_eq!(
        done.issues.iter().map(|i| i.slot).collect::<Vec<_>>(),
        [0, 1, 2]
    );
    assert!(p
        .preview
        .files
        .iter()
        .all(|name| !p.dir.join(name).exists()));
    let rows = receipts(&done);
    assert_eq!(
        rows.iter()
            .map(|r| r.tool_invocations[0].as_str())
            .collect::<Vec<_>>(),
        [
            "work.approve",
            "work.0.inspect.prepare",
            "work.0.inspect.stop",
            "work.1.blocked",
            "work.2.blocked",
            "work.partial"
        ]
    );
    assert_eq!(fs::read(&f.path).unwrap(), changed);
}

#[test]
fn cancellation_at_worker_start_or_after_readback_is_truthful() {
    for stage in ["waiting", "working", "verified"] {
        let f = Fixture::new();
        let p = f.preview(lanes(Some(0), Some(1)));
        let stop = AtomicBool::new(false);
        let done = f
            .run(p.clone(), &stop, |e| {
                if e.slot == 0 && e.stage == stage {
                    stop.store(true, Ordering::SeqCst)
                }
            })
            .unwrap();
        let saved = usize::from(stage == "verified");
        assert!(stop.load(Ordering::SeqCst));
        assert!(!done.complete && done.results.len() == saved && done.issues.len() == 3 - saved);
        assert!(done.validated_outputs(&f.root).is_err());
        for (i, name) in p.preview.files.iter().enumerate() {
            assert_eq!(p.dir.join(name).exists(), i < saved)
        }
        let rows = receipts(&done);
        assert_eq!(
            rows.iter().filter(|r| r.status == "blocked").count(),
            if stage == "waiting" { 3 } else { 2 }
        );
        f.unchanged();
    }
}

#[test]
fn stale_approval_and_preflight_changes_create_no_workspace() {
    let f = Fixture::new();
    let p = f.preview(lanes(None, None));
    let no_events = |_: Step| panic!("unexpected worker launch");
    assert!(run(
        &f.root,
        p.clone(),
        &hash("not-approved"),
        &AtomicBool::new(false),
        no_events
    )
    .is_err());
    assert!(f.run(p.clone(), &AtomicBool::new(true), no_events).is_err());
    for expiry in [0, now().unwrap() + TTL * 2] {
        let mut altered = p.clone();
        altered.preview.expires_utc_ms = expiry;
        assert!(f.run(altered, &AtomicBool::new(false), no_events).is_err());
    }
    let mut altered = p.clone();
    altered.manifest.push(b' ');
    assert!(f.run(altered, &AtomicBool::new(false), no_events).is_err());
    fs::write(&f.path, b"unreviewed revision").unwrap();
    assert!(f
        .run(p.clone(), &AtomicBool::new(false), no_events)
        .is_err());
    assert!(!p.dir.exists());
    assert_eq!(fs::read(&f.path).unwrap(), b"unreviewed revision");
}

#[test]
fn reject_duplicate_grants_missing_capabilities_and_invalid_dependencies() {
    let f = Fixture::new();
    assert!(validate_jobs(&[]).is_err());
    for after in [1, 2, usize::MAX] {
        assert!(validate_jobs(&lanes(Some(after), None)).is_err())
    }
    for original in lanes(None, None) {
        let mut second = original.clone();
        second.task = "Another distinct task".into();
        assert!(validate_jobs(&[original, second]).is_err());
    }
    let mut too_many = lanes(None, None);
    too_many.resize(7, too_many[0].clone());
    assert!(validate_jobs(&too_many).is_err());
    let test = |library: &chat::Conversation,
                src: Option<&source_tool::Plan>,
                jobs: Vec<Lane>,
                find: &str,
                replace: &str| {
        assert!(prepare(
            &f.root,
            library,
            src,
            "Local operations".into(),
            "",
            jobs,
            find,
            replace,
            BTreeMap::new()
        )
        .is_err())
    };
    test(&f.chat, None, lanes(None, None), ORIGINAL, UPDATE);
    test(
        &chat::Conversation::default(),
        Some(&f.source),
        lanes(None, None),
        ORIGINAL,
        UPDATE,
    );
    test(
        &f.chat,
        Some(&f.source),
        lanes(None, None),
        ORIGINAL,
        ORIGINAL,
    );
    test(
        &f.chat,
        Some(&f.source),
        lanes(None, None),
        "missing",
        UPDATE,
    );
    for tool in ["mcp", "unknown", "report"] {
        let mut jobs = lanes(None, None);
        jobs[1].tool = tool.to_owned();
        test(&f.chat, Some(&f.source), jobs, ORIGINAL, UPDATE);
    }
    f.unchanged();
}

#[test]
fn tampering_with_signed_evidence_or_current_bytes_invalidates_delivery() {
    let f = Fixture::new();
    let p = f.preview(lanes(None, None));
    let done = f.complete(p.clone());
    receipts(&done);
    for name in ["anchor.json", "plan.json", "receipts.jsonl"]
        .into_iter()
        .chain(p.preview.files.iter().map(String::as_str))
    {
        let file = p.dir.join(name);
        let original = fs::read(&file).unwrap();
        let mut changed = original.clone();
        if name == "receipts.jsonl" {
            // Keep the envelope parseable. A single signature nibble must fail.
            let signature = b"\"signature\":\"";
            let start = changed
                .windows(signature.len())
                .position(|w| w == signature)
                .unwrap()
                + signature.len();
            changed[start] = if changed[start] == b'a' { b'b' } else { b'a' };
            assert!(verify(&changed, &done.anchor).is_err());
        } else {
            changed.push(b' ')
        }
        fs::write(&file, &changed).unwrap();
        assert!(done.validated_outputs(&f.root).is_err(), "{name}");
        assert!(done.review_targets(&f.root).is_err());
        fs::write(&file, &original).unwrap();
        done.validated_outputs(&f.root).unwrap();
    }
    for mode in 0..6 {
        let mut forged = done.clone();
        match mode {
            0 => forged.results.swap(0, 1),
            1 => forged.results[1].role = "Other".into(),
            2 => forged.results[1].hash = hash("wrong"),
            3 => forged.anchor.final_hash = hash("different run"),
            4 => forged.results[0].slot = 2,
            _ => forged.results[1].tool = "table".into(),
        }
        assert!(forged.validated_outputs(&f.root).is_err());
    }
    fs::remove_file(p.dir.join(&p.preview.files[1])).unwrap();
    assert!(done.validated_outputs(&f.root).is_err());
    f.unchanged();
}

#[test]
fn mutated_local_preview_never_dispatches() {
    let f = Fixture::new();
    let p = f.preview(lanes(None, None));
    for mode in 0..9 {
        let mut changed = p.clone();
        match mode {
            0 => changed.preview.files[0] = "altered.txt".into(),
            1 => changed.preview.jobs[1].after = Some(0),
            2 => changed.preview.jobs[1].task = "A different task".into(),
            3 => changed.preview.folder.push('Z'),
            4 => changed.preview.change = None,
            5 => changed.preview.expires_utc_ms -= 100,
            6 => changed.goal = "Changed after approval".into(),
            7 => changed.analysis.as_mut().unwrap().columns[0][3] = "43".into(),
            _ => changed.preview.files.clear(),
        }
        assert!(f
            .run(changed, &AtomicBool::new(false), |_| panic!(
                "mutated plan launched, case {mode}"
            ))
            .is_err());
        assert!(!p.dir.exists());
    }
    f.unchanged();
}
#[test]
fn changed_returned_preview_or_filename_rejected() {
    let f = Fixture::new();
    let p = f.preview(lanes(None, None));
    let done = f.complete(p.clone());
    let mut forged = done.clone();
    forged.results[1].text = "Unreviewed replacement text".into();
    assert!(forged.validated_outputs(&f.root).is_err());
    let mut renamed = done.clone();
    renamed.results[0].file = "01-Inspector-inspect.copy.txt".into();
    fs::rename(
        p.dir.join(&done.results[0].file),
        p.dir.join(&renamed.results[0].file),
    )
    .unwrap();
    assert!(renamed.validated_outputs(&f.root).is_err());
    f.unchanged();
}
#[test]
fn additional_untracked_file_invalidates_delivery() {
    let f = Fixture::new();
    let p = f.preview(lanes(None, None));
    let done = f.complete(p.clone());
    create(&p.dir.join("untracked.txt"), b"not in approved plan").unwrap();
    assert!(done.validated_outputs(&f.root).is_err());
    assert!(done.review_targets(&f.root).is_err());
    f.unchanged();
}
