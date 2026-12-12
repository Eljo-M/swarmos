// SPDX-License-Identifier: MIT
//! Synthetic provider replies, no Windows enumeration or native process startup.
use super::*;

fn fixture() -> (Catalog, Pending, [Wire; 2]) {
    let display:Display=serde_json::from_value(json!({"id":r"\\.\DISPLAY1","x":-1800,"y":0,"width":1800,"height":900,"primary":true,"dpi":120})).unwrap();
    let targets = (0..2)
        .map(|slot| {
            (
                format!("test-{slot}"),
                Target {
                    id: hash(format!("target-{slot}")),
                    app: format!("Table{slot}"),
                    image: format!("Table{slot}.exe"),
                    title: format!("Board {slot}"),
                    pid: 100 + slot,
                    hwnd: (22 + slot).to_string(),
                    started: "1".into(),
                },
            )
        })
        .collect();
    let c = Catalog {
        listing: hash("list"),
        lifetime: Lifetime::new(180000).unwrap(),
        inventory: vec![display.clone()],
        display,
        targets,
    };
    let pair = Pair {
        ranges: std::array::from_fn(|i| Range {
            window: c.targets[i].0.clone(),
            label: "Sales".into(),
            row: 3,
            column: 1,
        }),
        rows: 2,
        overlay: true,
    };
    let pins: [Probe; 2] = std::array::from_fn(|i| {
        let x = -1450 + i as i32 * 700;
        Probe {
            target: c.targets[i].1.id.clone(),
            slot: i,
            pin: hash(format!("pin-{i}")),
            cells: vec![[x, 10, 140, 22], [x, 32, 140, 22]],
        }
    });
    let wires = std::array::from_fn(|i| {
        let p = &pins[i];
        Wire {
            target: p.target.clone(),
            slot: i,
            pin: p.pin.clone(),
            cells: p.cells.clone(),
            overlay: true,
            macs: vec![hash("mark1"), hash(format!("mark2-{i}"))],
            total: 200 + (i as i64) * 15,
            marked: vec![Marker {
                offset: 1,
                x: p.cells[0][0] + 70,
                y: 21,
                elapsed_ms: 60,
            }],
            start_tick: 100 + 20 * i as u64,
            end_tick: 150 + 20 * i as u64,
            hz: 1000,
        }
    });
    let p = Pending {
        pair,
        pins,
        run: token(),
        lifetime: Lifetime::new(60000).unwrap(),
        anchor: Anchor {
            v: 1,
            run: token(),
            nonce: hash("nonce"),
            public_key: hash("fixture"),
            final_hash: hash("chain"),
            count: 2,
        },
    };
    (c, p, wires)
}

#[test]
fn signed_projection_is_bounded_and_contains_no_raw_cells_or_names() {
    let (c, p, w) = fixture();
    let manifest = String::from_utf8(p.manifest(&c).unwrap()).unwrap();
    for value in [
        "Sales",
        "Board 1",
        "test-0",
        "Table0.exe",
        "hwnd",
        "macs",
        "total",
    ] {
        assert!(!manifest.contains(value));
    }
    let m = w[0].macs[0].clone();
    let result = compare(&p, w, 90, 270, 1000).unwrap();
    assert_eq!(result.overlap_us, 30000);
    assert_eq!(result.delta_minor, "-15");
    assert_eq!(result.differences, vec![2]);
    let doc = String::from_utf8(bytes(&result).unwrap()).unwrap();
    for value in ["macs", "total", "pid", "Sales", &m] {
        assert!(!doc.contains(value));
    }
}

#[test]
fn nonoverlap_and_equal_totals_do_not_fabricate_overlap_or_equal_rows() {
    let (_, p, mut w) = fixture();
    w[1].start_tick = 150;
    w[1].total = w[0].total;
    w[1].macs[0] = hash("other");
    let result = compare(&p, w, 90, 270, 1000).unwrap();
    assert_eq!(result.overlap_us, 0);
    assert!(!result.equal);
    assert_eq!(result.delta_minor, "0");
    let (_, p, mut w) = fixture();
    w[1].macs = w[0].macs.clone();
    w[1].total = w[0].total;
    assert!(compare(&p, w, 90, 270, 1000).unwrap().equal);
}

#[test]
fn rejects_hidden_extensions_or_inconsistent_observations() {
    for case in 0..19 {
        let (_, p, mut w) = fixture();
        match case {
            0 => w[1].target = w[0].target.clone(),
            1 => w[0].slot = 1,
            2 => w[1].pin = hash("drift"),
            3 => w[1].cells[0][0] += 1,
            4 => w[1].overlay = false,
            5 => w[1].macs.clear(),
            6 => w[0].macs[1] = hash("mark1"),
            7 => w[1].total = i64::MIN,
            8 => w[1].marked[0].offset = 0,
            9 => w[1].marked[0].x += 1,
            10 => w[1].marked[0].elapsed_ms = 1,
            11 => w[1].start_tick = 1,
            12 => w[1].start_tick = 211,
            13 => w[1].end_tick = 350,
            14 => w[1].hz = 0,
            15 => w[1].total = w[0].total,
            16 => w[1].macs = w[0].macs.clone(),
            17 => w[1].marked[0].elapsed_ms = 300,
            _ => w[0].macs[1] = "123.00".into(),
        }
        assert!(compare(&p, w, 90, 270, 1000).is_err(), "case {case}");
    }
    let mut raw = json!({"window":"test-0","row":1,"column":1,"label":"Orders"});
    for key in [
        "hwnd", "value", "action", "scroll", "invoke", "pid", "keys", "path",
    ] {
        raw[key] = json!("false");
        assert!(serde_json::from_value::<Range>(raw.clone()).is_err());
        raw.as_object_mut().unwrap().remove(key);
    }
}

#[test]
fn refuses_out_of_scope_selection_and_link_reuse() {
    for case in 0..19 {
        let (mut c, mut p, _) = fixture();
        match case {
            0 => p.pair.ranges[1].window = "test-0".into(),
            1 => c.targets[1].1.pid = c.targets[0].1.pid,
            2 => c.targets[1].1.hwnd = c.targets[0].1.hwnd.clone(),
            3 => p.pair.rows = 0,
            4 => p.pair.rows = 13,
            5 => p.pair.ranges[1].label = "A\u{200b}B".into(),
            6 => p.pair.ranges[1].row = 100000,
            7 => p.pair.ranges[0].column = 513,
            8 => p.pair.ranges[0].label = "Password".into(),
            9 => p.pins[0].cells[1] = p.pins[0].cells[0],
            10 => p.pins[1].cells[1][1] = i32::MAX,
            11 => p.pins[0].cells[0][0] = -1900,
            12 => p.pins[0].cells[1][2] = 0,
            13 => p.pins[0].pin = p.pins[1].pin.clone(),
            14 => p.pins[0].cells = p.pins[1].cells.clone(),
            15 => p.pins[0].cells.truncate(1),
            16 => {
                c.targets[1].1.app = "dotnet".into();
                c.targets[1].1.image = "dotnet.exe".into();
            }
            17 => p.lifetime.start = Instant::now() - Duration::from_secs(120),
            _ => p.pair.ranges[0].row = 0,
        }
        assert!(p.manifest(&c).is_err(), "case {case}");
    }
}

#[test]
fn independent_workers_are_bounded_and_cancel_together() {
    let stop = AtomicBool::new(false);
    let barrier = std::sync::Barrier::new(2);
    assert_eq!(
        parallel(&stop, |i| {
            barrier.wait();
            Ok(i)
        })
        .unwrap(),
        [0, 1]
    );
    assert!(parallel(&stop, |i| if i == 1 { Err(STOP.into()) } else { Ok(0) }).is_err());
    assert!(stop.load(Ordering::SeqCst));
    assert!(parallel::<usize>(&stop, |_| panic!()).is_err());
}
