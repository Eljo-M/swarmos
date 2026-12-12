// SPDX-License-Identifier: MIT
use super::*;

fn sample(start: u64, end: u64) -> Sample {
    Sample {
        start,
        end,
        hz: 1000,
        controls: vec![],
        markers: vec![],
    }
}
fn wire() -> Wire {
    let id = hash("field");
    let control = Item {
        id: id.clone(),
        label: "Show grid".into(),
        role: "CheckBox".into(),
        action: "toggle".into(),
        state: "off".into(),
        x: -125,
        y: 21,
    };
    Wire {
        target: hash("synthetic-0"),
        slot: 0,
        overlay: true,
        controls: vec![control],
        marked: vec![Marked { id, elapsed_ms: 25 }],
        start_tick: 8,
        end_tick: 27,
        hz: 1000,
    }
}
#[test]
fn markers_must_have_seen_the_same_control_inside_measured_window() {
    let c = super::super::tests::catalog().catalog.unwrap();
    let lease = (c.targets[0].1.id.as_str(), 0, true);
    let s = validate(wire(), &c.display, lease, 7, 34, 1000).unwrap();
    assert_eq!(s.markers[0].x, -125);
    assert_eq!(s.markers[0].index, 0);
    for change in 0..12 {
        let mut w = wire();
        match change {
            0 => w.marked[0].id = hash("wrong"),
            1 => w.marked[0].elapsed_ms = 1,
            2 => w.marked[0].elapsed_ms = 27,
            3 => w.start_tick = 6,
            4 => w.hz = 200,
            5 => w.end_tick = 35,
            6 => w.controls[0].label = "Send email".into(),
            8 => w.slot = 1,
            9 => w.target = hash("synthetic-1"),
            10 => w.overlay = false,
            7 => w.marked.push(Marked {
                id: hash("field"),
                elapsed_ms: 25,
            }),
            _ => (),
        }
        let authorized = if change == 11 {
            (lease.0, 0, false)
        } else {
            lease
        };
        assert!(validate(w, &c.display, authorized, 7, 34, 1000).is_err());
    }
}

#[test]
fn native_overlap_excludes_launch_and_markers() {
    let t = timeline(vec![
        Some(sample(100, 230)),
        Some(sample(500, 800)),
        None,
        Some(sample(225, 400)),
    ])
    .unwrap();
    assert_eq!(t.max_pair_overlap_us, 5000);
    assert_eq!(t.lanes[1].scan.as_ref().unwrap().start_us, 400000);
    let t = timeline(vec![Some(sample(200, 210)), Some(sample(190, 200))]).unwrap();
    assert_eq!(t.max_pair_overlap_us, 0);
    let mut skew = sample(2, 5);
    skew.hz = 90;
    assert!(timeline(vec![Some(skew), Some(sample(4, 99))]).is_err());
    assert!(timeline(vec![Some(sample(9, 4))]).is_err());
}

#[test]
fn real_worker_threads_overlap_even_if_one_fails() {
    let c = super::super::tests::catalog().catalog.unwrap();
    let leases = c.targets[..3].iter().map(|(_, w)| w).collect::<Vec<_>>();
    let stop = AtomicBool::new(false);
    let arrived = std::sync::atomic::AtomicUsize::new(0);
    let readings = run(
        "test",
        &leases,
        &stop,
        |slot, w| {
            assert_eq!(w.pid, 100 + slot as u32);
            arrived.fetch_add(1, Ordering::SeqCst);
            let timer = Instant::now();
            while arrived.load(Ordering::SeqCst) < 3 {
                assert!(timer.elapsed() < Duration::from_secs(3));
                thread::yield_now()
            }
            if slot == 1 {
                return Err(INVALID.into());
            }
            Ok(sample(10, 12))
        },
        |_| {},
    )
    .unwrap();
    assert!(readings.lanes[0].scan.is_some());
    assert!(readings.lanes[1].scan.is_none());
    assert!(readings.lanes[2].scan.is_some());
    assert_eq!(readings.max_pair_overlap_us, 2000);
}
#[test]
fn escape_in_one_worker_withholds_all_results() {
    let c = super::super::tests::catalog().catalog.unwrap();
    let leases = c.targets[..2].iter().map(|(_, w)| w).collect::<Vec<_>>();
    let stop = AtomicBool::new(false);
    assert!(run(
        "cancel",
        &leases,
        &stop,
        |slot, _| if slot == 0 {
            Err(STOP.into())
        } else {
            Ok(sample(20, 300))
        },
        |_| {}
    )
    .is_err());
    assert!(stop.load(Ordering::SeqCst));
}
#[test]
fn signed_timeline_readback_and_tamper() {
    let path = std::env::temp_dir().join(format!("swarmos-reader-test-{}", token()));
    fs::create_dir(&path).unwrap();
    let run = token();
    let mut audit = Audit::new(&path, &run, b"synthetic").unwrap();
    audit
        .step("access.readers.review", "prepared", hash("synthetic"))
        .unwrap();
    audit
        .step("access.readers.authorize", "verified", hash("synthetic"))
        .unwrap();
    let dir = audit.dir.clone();
    let report = record(
        audit,
        timeline(vec![Some(sample(5, 20)), Some(sample(10, 30))]).unwrap(),
    )
    .unwrap();
    let ledger = fs::read(dir.join("receipts.jsonl")).unwrap();
    let rows = verify(&ledger, &report.anchor).unwrap();
    assert_eq!(rows.len(), 5);
    let mut body = fs::read(dir.join("timeline.json")).unwrap();
    assert_eq!(body, bytes(&report.timeline).unwrap());
    assert_eq!(rows[4].post_state_hash, hash(&body));
    body[0] ^= 1;
    assert_ne!(rows[4].post_state_hash, hash(&body));
    fs::remove_dir_all(path).unwrap();
}
