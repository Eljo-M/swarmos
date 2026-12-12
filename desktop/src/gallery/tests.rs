// SPDX-License-Identifier: MIT
use super::*;
use std::{collections::HashSet, path::PathBuf};
fn query(n: usize) -> Request {
    Request {
        query: "bunnies".into(),
        count: 7,
        workers: n,
    }
}
fn folder() -> PathBuf {
    let base = std::env::temp_dir().join(format!("swarmos-gallery-{}", audit::token()));
    fs::create_dir(&base).unwrap();
    base
}
struct Sandbox(PathBuf);
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
#[test]
fn request_has_no_arbitrary_network_or_paths() {
    for q in [
        "",
        "https://a.test",
        "abc&def",
        "access token",
        "dog OR cat:secret",
        "send@home.com",
        "cat\ncat",
        "C:\\One",
        "123456 dogs",
    ] {
        let mut r = query(7);
        r.query = q.into();
        assert!(commons::check(&r).is_err(), "{q}")
    }
    for q in [
        "small dogs",
        "bunnies",
        "red pandas",
        "猫",
        "Europa's surface",
        "black-and-white cats",
    ] {
        let mut r = query(1);
        r.query = q.into();
        commons::check(&r).unwrap()
    }
    for workers in [0, 8, 999] {
        assert!(commons::check(&query(workers)).is_err())
    }
    assert!(serde_json::from_str::<Request>(
        r#"{"query":"cats","count":1,"workers":1,"url":"file:///private"}"#
    )
    .is_err())
}
#[test]
fn sources_are_pinned_and_metadata_has_no_authority() {
    assert!(commons::allowed(
        "https://commons.wikimedia.org/wiki/File:An_example.jpg",
        true
    ));
    assert!(commons::allowed(
        "https://thumb.wikimedia.org/wikipedia/commons/thumb/foo.jpg",
        false
    ));
    for s in [
        "file:///Windows",
        "https://commons.wikimedia.org.evil.test/wiki/File:foo",
        "https://commons.wikimedia.org/wiki/File:abc?to=example",
        "https://localhost/wiki/File:x",
        "https://thumb.wikimedia.org@host/wikipedia/commons/x.jpg",
        "https://evil@commons.wikimedia.org/wiki/File:foo",
        "https://commons.wikimedia.org/wiki/File:%00test",
        "http://upload.wikimedia.org/wikipedia/commons/x.jpg",
        "https://upload.wikimedia.org/wikipedia/commons/../x.jpg",
        "https://upload.wikimedia.org/wikipedia/commons/x.svg",
        "https://thumb.wikimedia.org/wikipedia/commons/foo.png#link",
    ] {
        assert!(
            !commons::allowed(s, true) && !commons::allowed(s, false),
            "{s}"
        )
    }
}
#[test]
fn pick_is_single_use_bound_and_removed_on_error() {
    let picks = Picks::default();
    let stop = AtomicBool::new(false);
    let step = Step {
        run: audit::token(),
        slot: 2,
        agent: 0,
        stage: "target",
        message: "a".into(),
        photo: None,
        ticket: None,
    };
    picks
        .wait(&step, &stop, &|s| {
            let ticket = s.ticket.unwrap();
            assert!(picks.pick(s.run.clone(), s.slot, "wrong".into()).is_err());
            assert!(picks.pick(audit::token(), s.slot, ticket.clone()).is_err());
            assert!(picks.pick(s.run.clone(), 3, ticket.clone()).is_err());
            picks.pick(s.run.clone(), s.slot, ticket.clone())?;
            assert!(picks.pick(s.run, s.slot, ticket).is_err());
            Ok(())
        })
        .unwrap();
    assert!(picks.wait(&step, &stop, &|_| Err("gone".into())).is_err());
    assert!(picks
        .wait(&step, &stop, &|_| {
            stop.store(true, Ordering::SeqCst);
            Ok(())
        })
        .is_err());
    assert!(picks.0.lock().unwrap().is_empty());
}
fn synthetic(n: usize) -> Vec<Candidate> {
    (0..n)
        .map(|i| Candidate {
            title: format!("Example {i}"),
            source: format!("https://commons.wikimedia.org/wiki/File:Synthetic{i}.jpg"),
            thumbnail: format!("{i}"),
            author: "Test".into(),
            license: "Example".into(),
        })
        .collect()
}
fn picture(i: usize) -> commons::Picture {
    let data = format!("synthetic only {i}").into_bytes();
    commons::Picture {
        input_hash: hash(&data),
        finger: 0xff << (i % 8 * 8),
        data,
        width: 150,
        height: 140,
    }
}
#[test]
fn one_target_per_worker_and_declared_manual_count() {
    for workers in [1, 3, 7] {
        let temp = Sandbox(folder());
        let picks = Picks::default();
        let targeted = Mutex::new(HashSet::new());
        let result = execute(
            &temp.0,
            &query(workers),
            &picks,
            &AtomicBool::new(false),
            |s| {
                if let Some(t) = s.ticket {
                    assert_eq!(s.agent, s.slot % workers);
                    assert!(targeted.lock().unwrap().insert(s.slot));
                    picks.pick(s.run, s.slot, t)?
                }
                Ok(())
            },
            || Ok(synthetic(7)),
            |url| {
                let i = url.parse().unwrap();
                assert!(targeted.lock().unwrap().contains(&i));
                Ok(picture(i))
            },
        )
        .unwrap();
        assert_eq!(result.anchor.count, 23);
        assert_eq!(result.photos.len(), 7);
        assert_eq!(
            result
                .photos
                .iter()
                .map(|p| p.meta.agent)
                .collect::<HashSet<_>>()
                .len(),
            workers
        );
        let dir = temp.0.join(result.folder);
        for m in result.photos {
            assert_eq!(hash(fs::read(dir.join(m.meta.file)).unwrap()), m.meta.hash)
        }
    }
}
#[test]
fn failed_search_or_duplicate_never_raises_completion() {
    for fail in [true, false] {
        let temp = Sandbox(folder());
        let picks = Picks::default();
        let done = execute(
            &temp.0,
            &query(3),
            &picks,
            &AtomicBool::new(false),
            |s| {
                if let Some(t) = s.ticket {
                    picks.pick(s.run, s.slot, t)?
                }
                Ok(())
            },
            || {
                if fail {
                    Err("No index".into())
                } else {
                    Ok(synthetic(7))
                }
            },
            |_| Ok(picture(0)),
        )
        .unwrap();
        assert_eq!(done.photos.len(), usize::from(!fail));
        let events = proof::verify(
            &fs::read(temp.0.join(done.folder).join("receipts.jsonl")).unwrap(),
            &done.anchor,
        )
        .unwrap();
        assert_eq!(events.last().unwrap().status, "failed");
    }
}

#[test]
#[ignore = "Explicit live Commons test using one public subject. No remote inference."]
fn public_gallery() {
    let temp = Sandbox(folder());
    let picks = Picks::default();
    let stop = AtomicBool::new(false);
    let client = commons::client().unwrap();
    let result = execute(
        &temp.0,
        &query(7),
        &picks,
        &stop,
        |s| {
            eprintln!("{} {} {}", s.slot, s.stage, s.message);
            if let Some(t) = s.ticket {
                picks.pick(s.run, s.slot, t)?
            }
            Ok(())
        },
        || commons::lookup(&client, "bunnies", &stop),
        |url| commons::fetch(&client, url, &stop),
    )
    .unwrap();
    eprintln!("{} {} records", result.message, result.anchor.count);
    assert_eq!(result.photos.len(), 7);
    assert_eq!(
        result
            .photos
            .iter()
            .map(|p| &p.meta.source)
            .collect::<HashSet<_>>()
            .len(),
        7
    );
    assert_eq!(
        result
            .photos
            .iter()
            .map(|p| &p.meta.hash)
            .collect::<HashSet<_>>()
            .len(),
        7
    );
    for p in result.photos {
        let file = temp.0.join(&result.folder).join(p.meta.file);
        let data = fs::read(file).unwrap();
        assert_eq!(hash(&data), p.meta.hash);
        image::load_from_memory_with_format(&data, image::ImageFormat::Jpeg).unwrap();
    }
}
