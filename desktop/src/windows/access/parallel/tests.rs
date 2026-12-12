// SPDX-License-Identifier: MIT
use super::*;

pub(super) fn catalog() -> State {
    let d:Display=serde_json::from_str(r#"{"id":"\\\\.\\DISPLAY1","x":-1440,"y":-180,"width":1440,"height":900,"primary":true,"dpi":120}"#).unwrap();
    let targets = (0..5)
        .map(|n| {
            let id = format!("synthetic-{n}");
            (
                id.clone(),
                Target {
                    id: hash(&id),
                    app: format!("Reader{n}"),
                    image: format!("Reader{n}.exe"),
                    pid: 100 + n,
                    hwnd: (200 + n).to_string(),
                    started: "9812734".into(),
                    title: "Sample title".into(),
                },
            )
        })
        .collect();
    State {
        catalog: Some(Catalog {
            listing: hash("listing"),
            lifetime: Lifetime::new(READ_TTL).unwrap(),
            display: d.clone(),
            inventory: vec![d],
            targets,
        }),
        ..Default::default()
    }
}
fn ids() -> Vec<String> {
    vec!["synthetic-0".into(), "synthetic-1".into()]
}

#[test]
fn preview_excludes_private_titles_and_handles_from_disk_and_ipc() {
    let mut s = catalog();
    s.catalog.as_mut().unwrap().targets[0].1.title = "private title".into();
    let preview = prepare(&mut s, ids(), true).unwrap();
    let ipc = serde_json::to_string(&preview).unwrap();
    let (c, p) = consume(&mut s, &preview.approval).unwrap();
    let plan = String::from_utf8(p.manifest(&c).unwrap()).unwrap();
    for secret in [
        "Sample title",
        "private title",
        "synthetic-0",
        "9812734",
        "Reader0.exe",
        "hwnd",
    ] {
        assert!(!plan.contains(secret));
    }
    for secret in ["private title", "9812734", "Reader0.exe", "hwnd", "started"] {
        assert!(!ipc.contains(secret));
    }
    let prompt = p.prompt(&c).unwrap();
    assert!(
        prompt.contains("Reader0.exe")
            && prompt.contains("Reader1.exe")
            && prompt.contains("coordinates")
    );
    assert!(!prompt.contains("private title"));
    assert!(consume(&mut s, &preview.approval).is_err());
}

#[test]
fn duplicate_alias_process_expired_and_unknown_refused() {
    for n in [0, 1, 5] {
        let v = (0..n).map(|i| format!("synthetic-{i}")).collect();
        assert!(prepare(&mut catalog(), v, false).is_err());
    }
    for target in ["synthetic-0", "200", "fake", ""] {
        assert!(prepare(
            &mut catalog(),
            vec!["synthetic-0".into(), target.into()],
            false
        )
        .is_err());
    }
    for kind in 0..4 {
        let mut s = catalog();
        let cat = s.catalog.as_mut().unwrap();
        let target = &mut cat.targets[1].1;
        match kind {
            0 => target.pid = 100,
            1 => target.hwnd = "200".into(),
            2 => target.id = hash("synthetic-0"),
            _ => cat.lifetime.expires = now().unwrap(),
        }
        assert!(prepare(&mut s, ids(), true).is_err());
    }
}

#[test]
fn changed_grant_consumed_even_if_invalid() {
    for change in 0..8 {
        let mut s = catalog();
        let mut preview = prepare(&mut s, ids(), true).unwrap();
        let p = s.readers.as_mut().unwrap();
        let cat = s.catalog.as_mut().unwrap();
        match change {
            0 => p.overlay = false,
            1 => p.ids.reverse(),
            2 => cat.targets[1].1.started = "2024".into(),
            3 => cat.targets[1].1.title = "another".into(),
            4 => preview.approval = hash("different"),
            5 => cat.inventory.clear(),
            6 => cat.listing = hash("other listing"),
            _ => p.lifetime.expires = now().unwrap(),
        }
        assert!(consume(&mut s, &preview.approval).is_err());
        assert!(s.readers.is_none() && s.catalog.is_none());
    }
}
#[test]
fn no_dispatch_if_target_was_replaced_or_headroom_is_missing() {
    let mut s = catalog();
    let grant = prepare(&mut s, ids(), false).unwrap();
    let (cat, p) = consume(&mut s, &grant.approval).unwrap();
    let leases = p.leases(&cat).unwrap();
    let mut refreshed: Vec<_> = leases.iter().map(|v| (*v).clone()).collect();
    refreshed.reverse();
    current(&leases, &refreshed).unwrap();
    refreshed[0].id = hash("moved");
    assert!(current(&leases, &refreshed).is_err());
    assert!(headroom(4, 3071, 4000).is_err());
    assert!(headroom(4, 4000, 3071).is_err());
    assert!(headroom(4, 3072, 3072).is_ok());
}
