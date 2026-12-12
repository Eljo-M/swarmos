// SPDX-License-Identifier: MIT
use super::*;
struct Lab(PathBuf);
const INPUT: &str = "\u{feff}const City = 'Oslo';\r\n// City + city\r\n";
impl Lab {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("swarmos-code-{}", token()));
        fs::create_dir(&root).unwrap();
        fs::write(root.join("City.js"), INPUT).unwrap();
        Self(root)
    }
    fn source(&self) -> source_tool::Plan {
        source_tool::prepare(self.0.join("City.js"), Some(("Oslo", "Zürich"))).unwrap()
    }
    fn plan(&self) -> Plan {
        prepare(&self.0, &self.source(), false).unwrap()
    }
    fn handoff(&self) -> Handoff {
        let p = self.plan();
        let approval = p.preview.approval.clone();
        run(&self.0, p, &approval, &AtomicBool::new(false)).unwrap()
    }
}
impl Drop for Lab {
    fn drop(&mut self) {
        // Only the fresh token directory created by this fixture.
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .is_some_and(|n| n.to_string_lossy().starts_with("swarmos-code-"))
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
#[test]
fn preserves_case_crlf_unicode_and_original() {
    let lab = Lab::new();
    let h = lab.handoff();
    let dir = path(&lab.0, &h.run).unwrap();
    assert_eq!(h.status, "copies_verified");
    assert_eq!(fs::read_to_string(dir.join(BEFORE)).unwrap(), INPUT);
    assert_eq!(
        fs::read_to_string(dir.join(PROPOSED)).unwrap(),
        INPUT.replace("Oslo", "Zürich")
    );
    assert!(!dir.join("Profile").exists());
    let json = serde_json::to_string(&h).unwrap();
    assert!(!json.contains("City.js") && !json.contains("Oslo") && !json.contains("Zürich"));
    let first = collect(&lab.0, &h, &AtomicBool::new(false)).unwrap();
    assert!(!first.changed);
    fs::write(dir.join(PROPOSED), "A revised line\n").unwrap();
    let revised = collect(&lab.0, &h, &AtomicBool::new(false)).unwrap();
    assert!(revised.changed);
    assert_ne!(first.run, revised.run);
    assert_eq!(revised.content, "A revised line\n");
    assert_eq!(fs::read_to_string(lab.0.join("City.js")).unwrap(), INPUT);
    for r in [first, revised] {
        let folder = path(&lab.0, &r.run).unwrap();
        let file = read_output(&folder.join(SAVED), LIMIT).unwrap();
        assert_eq!(hash(&file), r.digest);
        assert_eq!(file, r.content.as_bytes());
        assert_eq!(
            verify(&fs::read(folder.join("receipts.jsonl")).unwrap(), &r.anchor)
                .unwrap()
                .len(),
            2
        );
    }
}
#[test]
fn rejects_changed_or_expired_approval_before_creation() {
    let lab = Lab::new();
    for mode in 0..5 {
        let mut p = lab.plan();
        let mut approval = p.preview.approval.clone();
        match mode {
            0 => p.preview.open = true,
            1 => p.preview.name = "other".into(),
            2 => approval = hash("different"),
            3 => p.start = Instant::now() - MAX_AGE,
            _ => {}
        }
        let dir = path(&lab.0, &p.preview.run).unwrap();
        assert!(run(&lab.0, p, &approval, &AtomicBool::new(mode == 4)).is_err());
        assert!(!dir.exists())
    }
}
#[test]
fn rejects_unedited_or_stale_source() {
    let lab = Lab::new();
    assert!(prepare(&lab.0, &lab.source().with_edit(None).unwrap(), false).is_err());
    let p = lab.plan();
    let approval = p.preview.approval.clone();
    fs::write(lab.0.join("City.js"), "Different").unwrap();
    assert!(run(&lab.0, p, &approval, &AtomicBool::new(false)).is_err())
}
#[test]
fn rejects_replaced_files_and_receipts() {
    let lab = Lab::new();
    for filename in [BEFORE, "plan.json", "receipts.jsonl", "anchor.json"] {
        let h = lab.handoff();
        fs::write(path(&lab.0, &h.run).unwrap().join(filename), "unverified").unwrap();
        assert!(collect(&lab.0, &h, &AtomicBool::new(false)).is_err())
    }
}
#[test]
fn refuses_linked_binary_or_redirected_return() {
    let lab = Lab::new();
    let h = lab.handoff();
    let f = path(&lab.0, &h.run).unwrap().join(PROPOSED);
    for invalid in [&b"\xff"[..], b"abc\0xyz", "\u{202E}hidden".as_bytes()] {
        fs::write(&f, invalid).unwrap();
        assert!(collect(&lab.0, &h, &AtomicBool::new(false)).is_err())
    }
    fs::remove_file(&f).unwrap();
    fs::hard_link(lab.0.join("City.js"), &f).unwrap();
    assert!(collect(&lab.0, &h, &AtomicBool::new(false)).is_err())
}
#[test]
fn rejects_untrusted_or_portable_code() {
    let lab = Lab::new();
    let file = lab.0.join("Code.exe");
    fs::write(&file, vec![0x41; 8192]).unwrap();
    assert!(editor::inspect(file.clone()).is_err());
    fs::create_dir(lab.0.join("data")).unwrap();
    assert!(editor::inspect(file).is_err());
}
