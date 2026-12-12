// SPDX-License-Identifier: MIT
use super::*;
use std::{path::PathBuf, sync::Barrier};

struct Fixture(PathBuf);
impl Fixture {
    fn new() -> Self {
        let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
        let work = repo.join("work");
        let dir = if work.is_dir() { work.as_path() } else { repo }
            .join(format!("gallery-evidence-{}", audit::token()));
        fs::create_dir(&dir).unwrap();
        Self(dir)
    }
    fn run(&self, count: usize, workers: usize, n: usize, duplicate: bool) -> Done {
        let picks = Picks::default();
        let items = (0..n)
            .map(|i| Candidate {
                title: format!("Sample {i}"),
                author: "Fixture author".into(),
                license: "Test".into(),
                source: format!("https://commons.wikimedia.org/wiki/File:Test{i}.jpg"),
                thumbnail: i.to_string(),
            })
            .collect();
        let request = Request {
            query: "rabbits".into(),
            count,
            workers,
        };
        let target = Mutex::new(HashSet::new());
        let received = Mutex::new(Vec::new());
        let tickets = Mutex::new(Vec::new());
        let barrier = Barrier::new(workers);
        let done = execute(
            &self.0,
            &request,
            &picks,
            &AtomicBool::new(false),
            |step| {
                received
                    .lock()
                    .unwrap()
                    .push((step.slot, step.agent, step.stage));
                if let Some(ticket) = step.ticket {
                    tickets.lock().unwrap().push(ticket.clone());
                    target.lock().unwrap().insert(step.slot);
                    picks.pick(step.run, step.slot, ticket)?;
                }
                Ok(())
            },
            || Ok(items),
            |url| {
                let id = url.parse::<usize>().unwrap();
                if id < workers && n >= workers {
                    assert!(target.lock().unwrap().contains(&id));
                    barrier.wait();
                }
                if id == 1 && duplicate {
                    return Err("synthetic missing photo".into());
                }
                let data = format!("synthetic {id}").into_bytes();
                Ok(commons::Picture {
                    input_hash: hash(&data),
                    finger: 0xff << (id % 8 * 8),
                    data,
                    width: 128,
                    height: 128,
                })
            },
        )
        .unwrap();
        let timeline = done
            .pin
            .open(&self.0, &done.anchor.run, &AtomicBool::new(false))
            .unwrap();
        let exact = timeline
            .events
            .iter()
            .map(|e| (e.slot, e.agent, e.stage.as_str()))
            .collect::<Vec<_>>();
        assert_eq!(exact, *received.lock().unwrap());
        let text = String::from_utf8(bytes(&timeline).unwrap()).unwrap();
        assert!(
            !text.contains("ticket") && !text.contains("preview") && !text.contains("thumbnail")
        );
        for ticket in tickets.into_inner().unwrap() {
            assert!(!text.contains(&ticket));
        }
        done
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn real_emission_order_original_profile_and_separate_signed_sidecar() {
    let fixture = Fixture::new();
    let done = fixture.run(7, 3, 7, false);
    assert_eq!(done.timeline_version, 1);
    assert_eq!(done.anchor.count, 23);
    assert_eq!(done.pin.sidecar.count, 1);
    let timeline = done
        .pin
        .open(&fixture.0, &done.anchor.run, &AtomicBool::new(false))
        .unwrap();
    assert!(timeline.complete);
    assert_eq!(timeline.events.len(), 3 + 3 * 7);
    assert_eq!(timeline.sources.len(), 7);
    assert_eq!(timeline.anchor.final_hash, done.anchor.final_hash);
    assert_eq!(timeline.anchor.public_key, done.pin.sidecar.public_key);
    assert!(timeline
        .events
        .windows(2)
        .all(|e| e[1].seq == e[0].seq + 1 && e[1].elapsed_ms >= e[0].elapsed_ms));
    for (p, s) in done.photos.iter().zip(&timeline.sources) {
        assert_eq!(p.meta.source, s.source);
        assert_eq!(p.meta.hash, s.hash);
        assert_eq!(s.agent, s.slot % 3);
    }
    let wire = serde_json::to_value(done).unwrap();
    assert_eq!(wire["timeline_version"], 1);
    assert!(wire.get("pin").is_none());
}
#[test]
fn retry_and_partial_runs_expose_only_actual_successful_sources() {
    let fixture = Fixture::new();
    let done = fixture.run(2, 2, 3, true);
    let stop = AtomicBool::new(false);
    let movie = done.pin.open(&fixture.0, &done.anchor.run, &stop).unwrap();
    assert!(movie.complete);
    let stages = movie
        .events
        .iter()
        .filter(|e| e.slot == 1)
        .map(|e| e.stage.as_str())
        .collect::<Vec<_>>();
    assert_eq!(
        stages,
        ["search", "target", "fetch", "retry", "target", "fetch", "ready"]
    );
    assert!(movie.sources[1].source.ends_with("Test2.jpg"));
    let partial = fixture.run(3, 2, 1, false);
    let movie = partial
        .pin
        .open(&fixture.0, &partial.anchor.run, &stop)
        .unwrap();
    assert!(!movie.complete);
    assert_eq!(movie.sources.len(), 1);
    assert_eq!(
        movie.events.iter().filter(|e| e.stage == "failed").count(),
        2
    );
}
#[test]
fn every_original_and_sidecar_file_rechecked_before_return() {
    let fixture = Fixture::new();
    let done = fixture.run(1, 1, 1, false);
    let stop = AtomicBool::new(false);
    let run = &done.anchor.run;
    let dir = fixture.0.join(&done.folder);
    let side = fixture.0.join(format!("replay-{run}"));
    let verify = || done.pin.open(&fixture.0, run, &stop);
    for (folder, files) in [
        (
            &dir,
            vec![
                "plan.json",
                "anchor.json",
                "candidates.json",
                "photos.json",
                "receipts.jsonl",
                "01.jpg",
            ],
        ),
        (
            &side,
            vec!["anchor.json", "timeline.json", "receipts.jsonl"],
        ),
    ] {
        for name in files {
            let path = folder.join(name);
            let data = fs::read(&path).unwrap();
            let mut changed = data.clone();
            if name.ends_with("jsonl") {
                changed.insert(0, b' ')
            } else {
                changed[0] ^= 1;
            }
            fs::write(&path, changed).unwrap();
            assert!(verify().is_err(), "accepted modified {name}");
            fs::write(path, data).unwrap();
        }
    }
    assert!(verify().is_ok());
    create(&side.join("extra.txt"), b"unexpected").unwrap();
    assert!(verify().is_err());
}
#[test]
fn stale_pin_cross_run_mismatch_traversal_and_stop_refused() {
    let fixture = Fixture::new();
    let a = fixture.run(1, 1, 1, false);
    let b = fixture.run(1, 1, 1, false);
    let stop = AtomicBool::new(false);
    for wrong in ["", r"..\other", &b.anchor.run] {
        assert!(a.pin.open(&fixture.0, wrong, &stop).is_err());
    }
    let mut changed = a.pin.clone();
    changed.sidecar = b.pin.sidecar;
    assert!(changed.open(&fixture.0, &a.anchor.run, &stop).is_err());
    stop.store(true, Ordering::SeqCst);
    assert!(a.pin.open(&fixture.0, &a.anchor.run, &stop).is_err());
}
#[test]
fn renamed_links_and_aliased_outputs_are_never_replayed() {
    let fixture = Fixture::new();
    let done = fixture.run(1, 1, 1, false);
    let original = fixture.0.join(&done.folder).join("01.jpg");
    let outside = fixture.0.join("alias.jpg");
    let verify = || {
        done.pin
            .open(&fixture.0, &done.anchor.run, &AtomicBool::new(false))
    };
    fs::hard_link(&original, &outside).unwrap();
    assert!(verify().is_err());
    fs::remove_file(&original).unwrap();
    assert!(verify().is_err());
    if std::os::windows::fs::symlink_file(&outside, &original).is_ok() {
        assert!(verify().is_err());
    }
}
