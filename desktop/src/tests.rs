// SPDX-License-Identifier: MIT
use crate::{audit::*, proof::*};
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::AtomicBool,
};
fn base() -> PathBuf {
    let d = std::env::temp_dir().join(format!("swarm-{}", token()));
    fs::create_dir(&d).unwrap();
    d
}
fn sources(d: &Path) -> Vec<PathBuf> {
    [
        ("alpha.txt", "one"),
        ("alpha copy.md", "one"),
        ("test.csv", "id,amount\n1,42\n"),
        ("draft.md", "third"),
    ]
    .iter()
    .map(|(name, body)| {
        let p = d.join(name);
        create(&p, body.as_bytes()).unwrap();
        p
    })
    .collect()
}
#[test]
fn edits_invalidate_and_copies_restore() {
    let d = base();
    let stop = AtomicBool::new(false);
    let input = sources(&d);
    let mut plan = inspect(input.clone(), &stop).unwrap();
    let h = plan.preview.plan_hash.clone();
    plan.revise(vec![true, true, true, false]).unwrap();
    assert_ne!(h, plan.preview.plan_hash);
    let mut run = Job::start(&d, plan, &"01".repeat(32)).unwrap();
    let applied = run.apply(&stop).unwrap();
    assert_ne!(applied.baseline, applied.current);
    assert!(Path::new(&applied.path).join("Duplicates").is_dir());
    let result = run.undo().unwrap();
    assert_eq!(result.baseline, result.current);
    assert!(run.undo().is_err());
    assert_eq!(fs::read(&input[0]).unwrap(), b"one");
    let original = fs::read(run.base.join("receipts.jsonl")).unwrap();
    let mut wrong = result.anchor.clone();
    wrong.nonce = "00".repeat(32);
    assert!(verify(&original, &wrong).is_err());
    wrong = result.anchor.clone();
    wrong.public_key = "01".repeat(32);
    assert!(verify(&original, &wrong).is_err());
    let mut changed = original.clone();
    let pos = changed.iter().position(|&v| v == b'7').unwrap();
    changed[pos] = b'4';
    assert!(verify(&changed, &result.anchor).is_err());
    assert!(verify(&original[..original.len() / 2], &result.anchor).is_err());
    let mut repeated = original.clone();
    repeated.extend_from_slice(&original);
    assert!(verify(&repeated, &result.anchor).is_err());
}
#[test]
fn sparse_selection_preserves_input_identity() {
    let dir = base();
    let stop = AtomicBool::new(false);
    let mut p = inspect(sources(&dir), &stop).unwrap();
    p.revise(vec![false, true, false, true]).unwrap();
    assert_eq!(p.preview.plan["nodes"][0]["actions"][0]["target"], "item_0");
    let mut j = Job::start(&dir, p, &"04".repeat(32)).unwrap();
    let organized = j.apply(&stop).unwrap();
    assert!(organized
        .events
        .iter()
        .any(|e| e.tool_invocations == ["snapshot.copy.1"]));
    let card = Path::new(&organized.path).join("Documents/alpha.txt");
    fs::write(&card, b"two").unwrap();
    assert!(j.undo().is_err());
    assert_eq!(fs::read(&card).unwrap(), b"two");
    fs::write(&card, b"one").unwrap();
    let restored = j.undo().unwrap();
    assert!(restored
        .events
        .iter()
        .any(|v| v.status == "blocked" && v.pre_state_hash == v.post_state_hash));
    if let Some(dest) = std::env::var_os("SWARM_CONFLICT_FIXTURE") {
        let path = PathBuf::from(dest);
        fs::create_dir_all(&path).unwrap();
        for file in ["receipts.jsonl", "plan.json"] {
            fs::copy(j.base.join(file), path.join(file)).unwrap();
        }
        fs::write(path.join("anchor.json"), bytes(&restored.anchor).unwrap()).unwrap();
    }
    let files = Path::new(&restored.path);
    assert_eq!(fs::read_dir(files).unwrap().count(), 2);
    assert_eq!(fs::read(files.join("alpha.txt")).unwrap(), b"one");
    assert_eq!(
        fs::read(files.join("test.csv")).unwrap(),
        b"id,amount\n1,42\n"
    );
}
#[test]
fn stale_and_stopped() {
    let d = base();
    let input = sources(&d);
    let stop = AtomicBool::new(false);
    let mut job = Job::start(&d, inspect(input.clone(), &stop).unwrap(), &"02".repeat(32)).unwrap();
    fs::write(&input[0], b"two").unwrap();
    assert!(job.apply(&stop).is_err());
    assert!(inspect(input, &AtomicBool::new(true)).is_err());
}
#[test]
fn refuse_rollback_over_edit() {
    let d = base();
    let stop = AtomicBool::new(false);
    let plan = inspect(sources(&d), &stop).unwrap();
    let mut job = Job::start(&d, plan, &"03".repeat(32)).unwrap();
    let done = job.apply(&stop).unwrap();
    let changed = Path::new(&done.path).join("Data").join("test.csv");
    fs::write(&changed, b"human edit").unwrap();
    assert!(job.undo().is_err());
    assert_eq!(fs::read(&changed).unwrap(), b"human edit");
}
#[test]
fn sealed_key() {
    let d = base();
    let pubkey = identity(&d).unwrap().public_key();
    assert_eq!(identity(&d).unwrap().public_key(), pubkey);
    fs::write(d.join("device.dpapi"), b"invalid").unwrap();
    assert!(identity(&d).is_err())
}
#[test]
fn stopped_worker_cannot_reintroduce_an_approval_or_reset_a_newer_one() {
    let state = crate::Session::default();
    let d = base();
    let inputs = sources(&d);
    state
        .run(0, |task, stop| {
            // halt cannot acquire the busy task mutex. The in-flight worker
            // must discard even a preview returned after that point.
            let plan = inspect(inputs.clone(), stop)?;
            state.halt();
            assert!(stop.load(std::sync::atomic::Ordering::SeqCst));
            task.pending = Some(plan);
            Ok(())
        })
        .unwrap();
    assert!(state.task.lock().unwrap().pending.is_none());
    assert!(state
        .run(0, |_, _| -> Result<()> {
            panic!("queued action ran after Escape")
        })
        .is_err());
    state
        .run(1, |task, stop| {
            task.pending = Some(inspect(inputs, stop)?);
            Ok(())
        })
        .unwrap();
    assert!(state
        .run(0, |_, _| -> Result<()> { panic!("old action ran") })
        .is_err());
    assert!(state.task.lock().unwrap().pending.is_some());
    state.halt();
    assert!(state.task.lock().unwrap().pending.is_none());
    fs::remove_dir_all(d).unwrap();
}
#[test]
#[ignore = "requires authenticated peer fixture directory"]
fn exchange() {
    let dir = PathBuf::from(std::env::var_os("SWARM_TEST_EXCHANGE").unwrap());
    let pin: Anchor =
        serde_json::from_slice(&fs::read(dir.join("l1-anchor.json")).unwrap()).unwrap();
    assert_eq!(pin.nonce, std::env::var("SWARM_NONCE_OUT").unwrap());
    let data = fs::read(dir.join("l1-w12.jsonl")).unwrap();
    let records = verify(&data, &pin).unwrap();
    assert_eq!(
        records.first().unwrap().pre_state_hash,
        records.last().unwrap().post_state_hash
    );
    assert_eq!(records.last().unwrap().status, "restored");
    println!(
        "Peer proof verified {} records {}",
        records.len(),
        pin.final_hash
    );
    let d = base();
    let stop = AtomicBool::new(false);
    let plan = inspect(sources(&d), &stop).unwrap();
    assert!(plan.preview.items.iter().any(|v| v.duplicate));
    let mut job = Job::start(&d, plan, &std::env::var("SWARM_NONCE_IN").unwrap()).unwrap();
    let initial = job.apply(&stop).unwrap();
    let complete = job.undo().unwrap();
    assert_eq!(initial.baseline, complete.current);
    for (name, file) in [
        ("receipts.jsonl", "l2-w12.jsonl"),
        ("plan.json", "l2-plan.json"),
    ] {
        fs::copy(job.base.join(name), dir.join(file)).unwrap();
    }
    fs::write(dir.join("l2-anchor.json"), bytes(&complete.anchor).unwrap()).unwrap();
    println!(
        "Local challenge verified {} records {}",
        complete.anchor.count, complete.anchor.final_hash
    );
}
