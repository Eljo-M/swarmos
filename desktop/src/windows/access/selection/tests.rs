// SPDX-License-Identifier: MIT
use super::*;
fn window(id: &str, name: &str, title: &str) -> Target {
    Target {
        id: hash(id),
        app: name.into(),
        image: format!("{name}.exe"),
        title: title.into(),
        pid: 42,
        started: "53100".into(),
        hwnd: id.into(),
    }
}
fn list() -> Catalog {
    let display: Display = serde_json::from_str(
        r#"{"id":"\\\\.\\DISPLAY1","x":0,"y":0,"width":1280,"height":720,"primary":true,"dpi":96}"#,
    )
    .unwrap();
    Catalog {
        display: display.clone(),
        inventory: vec![display],
        listing: hash("test"),
        lifetime: Lifetime::new(READ_TTL).unwrap(),
        targets: vec![
            ("a".into(), window("101", "Notepad", "First")),
            ("b".into(), window("102", "Notepad++", "Second")),
        ],
    }
}
fn fixture(w: &Target, body: &str) -> Fingerprint {
    Fingerprint {
        id: w.id.clone(),
        mac: hash(body),
        bytes: body.len(),
        lines: 1,
    }
}
#[test]
fn two_distinct_approved_editor_windows_only() {
    let mut c = list();
    assert!(pair(&c, "a", "b").is_ok());
    assert!(pair(&c, "a", "a").is_err());
    assert!(pair(&c, "a", "other").is_err());
    for app in ["notepad2", "Word", "pwsh", "Code", "Editor"] {
        c.targets[1].1 = window("102", app, "Second");
        assert!(pair(&c, "a", "b").is_err());
    }
    c.targets[1].1 = window("102", "Notepad", "First");
    assert!(pair(&c, "a", "b").is_err());
    c.targets[1].1 = window("102", "Notepad", "Second");
    assert!(pair(&c, "a", "b").is_ok());
    c.targets[1].1.hwnd = "101".into();
    assert!(pair(&c, "a", "b").is_err());
}
#[test]
fn reject_stale_or_unbounded_ranges() {
    let c = list();
    let [a, b] = pair(&c, "a", "b").unwrap();
    let mut f = fixture(a, "test");
    assert!(summary(b, "b", &f).is_err());
    for (bytes, lines) in [(0, 1), (4097, 1), (5, 0), (10, 11), (4096, 33)] {
        f.bytes = bytes;
        f.lines = lines;
        assert!(summary(a, "a", &f).is_err());
    }
    f.bytes = 4096;
    f.lines = 32;
    assert!(summary(a, "a", &f).is_ok());
    f.mac = "not a key".into();
    assert!(summary(a, "a", &f).is_err());
    assert!(
        decode::<Fingerprint>(br#"{"id":"a","mac":"x","bytes":3,"lines":1,"text":"raw"}"#).is_err()
    );
}
#[test]
fn exact_bytes_only_no_selected_text_or_mac_in_report() {
    let c = list();
    let [a, b] = pair(&c, "a", "b").unwrap();
    let fa = fixture(a, "Café");
    for (s, equal) in [
        ("Café", true),
        ("café", false),
        ("Cafe\u{301}", false),
        ("Café ", false),
    ] {
        let fb = fixture(b, s);
        let comparison = compare(
            summary(a, "a", &fa).unwrap(),
            summary(b, "b", &fb).unwrap(),
            &fa,
            &fb,
        )
        .unwrap();
        assert_eq!(comparison.equal, equal);
        let encoded = String::from_utf8(bytes(&comparison).unwrap()).unwrap();
        for denied in ["Café", &fa.mac, &fb.mac, "mac", "text", "First", "Second"] {
            assert!(!encoded.contains(denied));
        }
    }
    let mut fb = fixture(b, "Café");
    fb.bytes += 1;
    assert!(compare(
        summary(a, "a", &fa).unwrap(),
        summary(b, "b", &fb).unwrap(),
        &fa,
        &fb
    )
    .is_err());
}
