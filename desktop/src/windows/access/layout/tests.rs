// SPDX-License-Identifier: MIT
//! Synthetic inputs only. No desktop enumeration or companion invocation.
use super::*;
fn fixture(count: usize) -> (Catalog, Vec<String>, Vec<Position>) {
    let display:Display=serde_json::from_str(r#"{"id":"\\\\.\\DISPLAY1","x":-1920,"y":-290,"width":1920,"height":1080,"primary":true,"dpi":120}"#).unwrap();
    let mut positions = Vec::new();
    let mut ids = Vec::new();
    let mut targets = Vec::new();
    for i in 0..count {
        let id = format!("opaque-{i}");
        let w = Target {
            id: hash(&id),
            app: format!("Editor{i}"),
            image: format!("Editor{i}.exe"),
            pid: 8971000 + i as u32,
            hwnd: (138700 + i).to_string(),
            started: "11876549".into(),
            title: "Sample document".into(),
        };
        positions.push(Position {
            id: w.id.clone(),
            before: [-1400, 0, 480, 390],
            after: [-1920 + i as i32 * 480, -280, 470, 1060],
            next: hash(format!("next-{i}")),
        });
        ids.push(id.clone());
        targets.push((id, w));
    }
    (
        Catalog {
            listing: hash("listing"),
            lifetime: Lifetime::new(READ_TTL).unwrap(),
            inventory: vec![display.clone()],
            display,
            targets,
        },
        ids,
        positions,
    )
}
fn review(s: Selection, positions: Vec<Position>) -> Pending {
    let mut p = Pending {
        selection: s,
        positions,
        probe: hash("trusted probe"),
        lifetime: Lifetime::new(ACTION_TTL).unwrap(),
        run: token(),
        approval: String::new(),
    };
    p.approval = hash(p.manifest().unwrap());
    p
}

#[test]
fn measured_tiles_and_explicit_overlap_restore_invert_once() {
    for n in 2..=4 {
        let (c, ids, rows) = fixture(n);
        let selection = Selection::arrange(&c, ids.clone()).unwrap();
        let p = review(selection.clone(), rows.clone());
        let approved = p.confirm(&p.approval).unwrap();
        let disk = String::from_utf8(approved).unwrap();
        let ipc = serde_json::to_string(&p.preview()).unwrap();
        for private in [
            "Sample document",
            "opaque-0",
            "Editor0.exe",
            "11876549",
            "138700",
            "8971000",
            "hwnd",
        ] {
            assert!(!disk.contains(private));
        }
        assert!(!ipc.contains("hwnd") && !ipc.contains("11876549"));
        assert!(p.prompt().contains("Editor0.exe") && p.prompt().contains("Sample document"));
        assert_eq!(p.preview().windows[0].window.id, ids[0]);
        let raw = selection.input(Some(&rows)).unwrap();
        assert!(
            raw.starts_with("arrange\n")
                && raw.len() <= 1024
                && raw.contains(&hash(bytes(&rows).unwrap()))
        );
        assert!(!raw.contains("Sample document"));
        let undo = selection.inverse(&rows, hash("prior-anchor")).unwrap();
        let back: Vec<_> = rows.iter().map(Position::reverse).collect();
        let r = review(undo.clone(), back.clone());
        assert!(r.preview().restore && r.prompt().starts_with("Restore"));
        assert!(r.confirm(&p.approval).is_err());
        let request = undo.input(Some(&back)).unwrap();
        assert!(
            request.starts_with("restore\n")
                && request.contains("-1400,0,480,390")
                && request.len() <= 1024
        );
        let mut modified = back.clone();
        modified[0].after[0] += 1;
        assert!(undo.input(Some(&modified)).is_err());
        let restored = undo.inverse(&back, hash("restored")).unwrap();
        restored.geometry(&rows).unwrap();
        assert!(restored.restore.is_none());
    }
}

#[test]
fn stale_or_ambiguous_windows_never_enter_a_batch() {
    for n in [0, 1, 5] {
        let (c, ids, _) = fixture(n);
        assert!(Selection::arrange(&c, ids).is_err());
    }
    for variation in 0..8 {
        let (mut c, mut ids, _) = fixture(2);
        let other = c.targets[0].1.clone();
        let target = &mut c.targets[1].1;
        match variation {
            0 => ids[1] = "missing".into(),
            1 => ids[1] = ids[0].clone(),
            2 => target.hwnd = other.hwnd,
            3 => target.pid = other.pid,
            4 => target.id = other.id,
            5 => {
                target.app = "node".into();
                target.image = "node.exe".into();
            }
            6 => c.inventory.clear(),
            _ => c.lifetime.start -= Duration::from_secs(300),
        }
        assert!(Selection::arrange(&c, ids).is_err());
    }
}

#[test]
fn every_rectangle_identity_and_expiry_is_bound_to_approval() {
    let (c, ids, rows) = fixture(3);
    let selection = Selection::arrange(&c, ids).unwrap();
    for change in 0..=12 {
        let mut p = review(selection.clone(), rows.clone());
        match change {
            0 => p.positions[0].after[0] = i32::MAX,
            1 => p.positions[1].after[0] = p.positions[0].after[0],
            2 => p.positions[0].after[2] = 0,
            3 => p.positions[0].before[1] = i32::MIN,
            4 => p.positions[0].id = hash("wrong window"),
            5 => p.positions[0].next = p.positions[2].next.clone(),
            6 => p.positions.reverse(),
            7 => p.selection.targets[0].1.title = "Other document".into(),
            8 => p.lifetime.start -= Duration::from_secs(120),
            9 => p.selection.lifetime.start -= Duration::from_secs(250),
            10 => p.positions[0].after[2] -= 1,
            11 => p.probe = hash("changed probe"),
            _ => p.selection.source = hash("new listing"),
        }
        assert!(p.confirm(&p.approval).is_err());
    }
}
