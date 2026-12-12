// SPDX-License-Identifier: MIT
use super::*;
use crate::proof::{hash, verify};
use serde_json::{json, Value};
use std::{
    fs,
    path::PathBuf,
    sync::{atomic::AtomicUsize, Barrier, Mutex},
};

fn task(tool: &str, query: &str, count: usize) -> Value {
    json!({"tool":tool,"query":query,"count":count})
}
fn compile(jobs: Vec<Value>, cap: usize) -> Result<Plan> {
    let r = json!({"id":"2".repeat(32),"workers":cap,"jobs":jobs});
    Plan::compile(serde_json::from_value(r).map_err(|_| "request")?)
}
fn pair(cap: usize) -> Plan {
    compile(
        vec![
            task("photos", "snowshoe hares", 7),
            task("research", "arctic ecology", 8),
        ],
        cap,
    )
    .unwrap()
}

#[test]
fn capability_boundaries() {
    let photos = task("photos", "Lagomorphs", 7);
    for jobs in [
        vec![],
        vec![photos.clone(); 5],
        vec![photos.clone(), task("photos", "lagomorphs", 1)],
        vec![photos.clone(), task("photos", "Rabbits", 6)],
        vec![
            task("research", "Ecology", 40),
            task("research", "Plants", 21),
        ],
        vec![task("photos", "https://example.org", 1)],
        vec![task("research", "private token", 2)],
        vec![task("research", "hello\nworld", 1)],
        vec![task("control", "Settings", 1)],
        vec![task("photos", "a", usize::MAX)],
        vec![task("photos", "Rabbits", 0)],
        vec![json!({"tool":"research","query":"Biology","count":2,"url":"https://example.org"})],
    ] {
        assert!(compile(jobs, 0).is_err());
    }
    assert!(compile(vec![photos], 13).is_err());
    for id in ["", "Z", "0123456789abcdef0123456789abcdeF", "../posts"] {
        let data = json!({"id":id,"workers":1,"jobs":[task("photos","Foxes",1)]});
        assert!(Plan::compile(serde_json::from_value(data).unwrap()).is_err());
    }
}
#[test]
fn auto_and_small_limits() {
    for (cap, wanted) in [
        (0, [7, 2]),
        (12, [7, 2]),
        (1, [1, 1]),
        (3, [2, 1]),
        (4, [2, 2]),
    ] {
        let p = pair(cap);
        assert_eq!(p.jobs.iter().map(|j| j.workers).collect::<Vec<_>>(), wanted);
        assert_eq!(p.workers, if cap == 1 { 1 } else { wanted.iter().sum() });
        let prompt = p.prompt();
        for phrase in [
            "snowshoe hares",
            "arctic ecology",
            "Wikimedia Commons",
            "Crossref and OpenAlex",
        ] {
            assert!(prompt.contains(phrase));
        }
    }
}
#[test]
fn overlap_failure_isolation_and_cap() {
    let p = pair(3);
    let inside = AtomicUsize::new(0);
    let barrier = Barrier::new(2);
    let mut results = Vec::new();
    schedule(
        &p,
        &AtomicBool::new(false),
        |_| Ok(()),
        |j| {
            inside.fetch_add(j.workers, Ordering::SeqCst);
            barrier.wait();
            assert_eq!(inside.load(Ordering::SeqCst), 3);
            barrier.wait();
            inside.fetch_sub(j.workers, Ordering::SeqCst);
            if j.index == 0 {
                Err("fixture refusal".to_owned())
            } else {
                Ok(7)
            }
        },
        |j, r| {
            results.push((j.index, r.ok()));
            Ok(())
        },
    )
    .unwrap();
    results.sort();
    assert_eq!(results, vec![(0, None), (1, Some(7))]);
}
#[test]
fn stop_prevents_waiting_reads() {
    let p = pair(1);
    let stop = AtomicBool::new(false);
    let seen = Mutex::new(Vec::new());
    let output = schedule(
        &p,
        &stop,
        |_| Ok(()),
        |j| {
            seen.lock().unwrap().push(j.index);
            stop.store(true, Ordering::SeqCst);
            Ok(())
        },
        |_, _| panic!(),
    );
    assert!(output.is_err());
    assert_eq!(*seen.lock().unwrap(), [0]);
}
#[test]
fn queue_slots_reused_only_after_completion() {
    let p = compile(
        vec![
            task("photos", "Cats", 1),
            task("research", "Dogs", 3),
            task("photos", "Koalas", 2),
        ],
        1,
    )
    .unwrap();
    let counter = AtomicUsize::new(0);
    schedule(
        &p,
        &AtomicBool::new(false),
        |_| Ok(()),
        |j| {
            assert_eq!(j.workers, 1);
            assert_eq!(counter.load(Ordering::SeqCst), j.index);
            Ok(j.index)
        },
        |j, out| {
            assert_eq!(out?, j.index);
            counter.fetch_add(1, Ordering::SeqCst);
            Ok(())
        },
    )
    .unwrap();
    assert_eq!(counter.load(Ordering::SeqCst), 3);
}
struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let d = std::env::temp_dir().join(format!("swarm-reads-{}", crate::audit::token()));
        fs::create_dir(&d).unwrap();
        Self(d)
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn failed_rows_are_signed_but_never_successful() {
    let fixture = Fixture::new();
    let p = pair(4);
    let mut log = journal::Journal::start(&fixture.0, &p).unwrap();
    for lane in p.jobs.iter().rev() {
        let row = Row::collect(
            &mut Task::default(),
            &fixture.0,
            lane,
            Err("don't log this".into()),
        )
        .unwrap();
        log.observe(lane, &row).unwrap();
        assert!(log.observe(lane, &row).is_err());
    }
    let a = log.finish(&p).unwrap();
    let d = fixture.0.join(format!("reads-{}", a.run));
    let report = fs::read(d.join("results.json")).unwrap();
    assert!(!String::from_utf8_lossy(&report).contains("log this"));
    let records = verify(&fs::read(d.join("receipts.jsonl")).unwrap(), &a).unwrap();
    assert_eq!(records.len(), 6);
    assert_eq!(records[3].tool_invocations, ["reads.1.research"]);
    assert_eq!(records.last().unwrap().post_state_hash, hash(report));
    assert_eq!(records.last().unwrap().status, "failed");
}
