// SPDX-License-Identifier: MIT
use super::*;
use crate::research;
use serde_json::json;
use std::cell::RefCell;
use std::path::PathBuf;
use std::sync::atomic::AtomicUsize;

struct Workspace(PathBuf);
impl Workspace {
    fn new() -> Self {
        let p = std::env::temp_dir().join(format!("swarm-export-test-{}", token()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
}
impl Drop for Workspace {
    fn drop(&mut self) {
        if self.0.parent() == Some(std::env::temp_dir().as_path())
            && self
                .0
                .file_name()
                .is_some_and(|s| s.to_string_lossy().starts_with("swarm-export-test-"))
        {
            let _ = fs::remove_dir_all(&self.0);
        }
    }
}
fn sample(base: &Path, n: usize) -> Collection {
    let run = token();
    let mut log = Chain::new(
        &base.join("synthetic.jsonl"),
        &run,
        &hash(token()),
        identity(base).unwrap(),
    )
    .unwrap();
    let h = hash("synthetic research fixture");
    for _ in 0..5 {
        log.record(&h, &h, &h, &h, "fixture.generated", "observed", "none")
            .unwrap();
    }
    let sources=(1..=n).map(|id|{
        let doi=format!("10.0000/fixture.{id}");
        research::Source{
            id,year:2010+(id%17)as u16,
            title:format!("Solar power in a regional grid, synthetic example {id}"),
            authors:"Fixture group".into(),
            venue:format!("Example publication {}",1+id%3),
            url:format!("https://doi.org/{doi}"),provider:"Crossref",kind:"abstract",
            excerpt:"The group investigated seasonal variation in solar power and its relationship with daily forecast errors.".into(),
            locator:format!("/message/items/{}",id-1),digest:hash(&doi),doi,
        }
    }).collect();
    Collection {
        run,
        anchor: log.anchor,
        query: "Solar photovoltaic energy".into(),
        requested: n,
        complete: true,
        abstracts: n,
        metadata_only: 0,
        retrieved_utc_ms: 1797060000000,
        providers: vec![],
        sources,
    }
}
fn render_bundle(base: &Path, count: usize) -> Result<Done> {
    let c = sample(base, count);
    let ids = (1..=count).collect::<Vec<_>>();
    let p = Pending::prepare(&c, &ids)?;
    let preview = p.preview();
    p.check(&c, &ids, &preview.hash)?;
    let events = RefCell::new(vec![]);
    let result = execute(
        base,
        p,
        &AtomicBool::new(false),
        |s| events.borrow_mut().push((s.slot, s.stage)),
        RENDERERS,
    )?;
    assert_eq!(result.plan_hash, preview.hash);
    assert_eq!(result.anchor.count, 11);
    assert_eq!(result.files.len(), 3);
    let path = base.join(&result.folder);
    assert_eq!(fs::read_dir(&path).unwrap().count(), 7);
    let proof = verify(
        &read_output(&path.join("receipts.jsonl"), 65536)?,
        &result.anchor,
    )?;
    assert_eq!(proof[0].pre_state_hash, c.anchor.final_hash);
    assert_eq!(proof[0].post_state_hash, preview.hash);
    assert!(proof
        .windows(2)
        .all(|w| w[0].post_state_hash == w[1].pre_state_hash));
    assert_eq!(proof[10].post_state_hash, hash(bytes(&result.files)?));
    for (i, info) in result.files.iter().enumerate() {
        assert_eq!(info.name, NAMES[i]);
        let data = read_output(&path.join(info.name), LIMIT)?;
        assert_eq!(data.len(), info.bytes);
        assert!(data.starts_with(if i == 0 { b"%PDF-" } else { b"PK\x03\x04" }));
        assert_eq!(info.hash, hash(data));
        assert!(events.borrow().contains(&(i, "verified")));
    }
    let pin = json!({"anchor":result.anchor,"source_anchor":c.anchor,"plan_hash":preview.hash});
    create(&base.join("pin.json"), &bytes(&pin)?)?;
    Ok(result)
}
#[test]
fn compose_three_documents_and_check_all_eleven_records() {
    let dir = Workspace::new();
    render_bundle(&dir.0, 5).unwrap();
}
#[test]
fn powerpoint_rejects_stale_pins_source_edits_and_other_runs() {
    let dir = Workspace::new();
    let result = render_bundle(&dir.0, 3).unwrap();
    let run = result.anchor.run.as_str();
    let (_, hash, count) = powerpoint_source(&dir.0, &result, run).unwrap();
    assert_eq!(hash, result.files[1].hash);
    assert!((3..=20).contains(&count));
    assert!(powerpoint_source(&dir.0, &result, &token()).is_err());
    let mut different = result.clone();
    different.rendered.topic = "Unrelated source".into();
    assert!(powerpoint_source(&dir.0, &different, run).is_err());
    assert!(serde_json::to_value(&result).unwrap().get("rendered").is_none());
    for name in NAMES.into_iter().chain(["files.json", "anchor.json", "receipts.jsonl", "plan.json"]) {
        let path = dir.0.join(&result.folder).join(name);
        let old = fs::read(&path).unwrap();
        fs::write(&path, b"changed").unwrap();
        assert!(powerpoint_source(&dir.0, &result, run).is_err());
        fs::write(&path, old).unwrap();
    }
    powerpoint_source(&dir.0, &result, run).unwrap();
}
#[test]
fn only_approved_identifiers_and_matching_source_evidence_are_usable() {
    let dir = Workspace::new();
    let mut c = sample(&dir.0, 4);
    for ids in [
        vec![],
        vec![0],
        vec![3, 1],
        vec![1, 1],
        vec![5],
        vec![1, 61],
    ] {
        assert!(Pending::prepare(&c, &ids).is_err());
    }
    let mut p = Pending::prepare(&c, &[2, 4]).unwrap();
    let approval = p.preview().hash;
    assert!(p.check(&c, &[1, 2], &approval).is_err());
    assert!(p.check(&c, &[2, 4], "").is_err());
    assert!(p.check(&c, &[2, 4], &approval).is_ok());
    c.sources[1].title.push('!');
    assert!(p.check(&c, &[2, 4], &approval).is_err());
    c.sources[1].title.pop();
    p.plan.brief.cautions.clear();
    assert!(p.check(&c, &[2, 4], &approval).is_err());
}
#[test]
fn no_receipt_of_success_after_stop_or_broken_renderer() {
    let dir = Workspace::new();
    let c = sample(&dir.0, 2);
    let make = || Pending::prepare(&c, &[1, 2]).unwrap();
    let stop = AtomicBool::new(true);
    let p = make();
    let path = dir.0.join(format!("research-{}", p.plan.run));
    assert!(execute(
        &dir.0,
        p,
        &stop,
        |_| panic!("event after cancellation"),
        RENDERERS
    )
    .is_err());
    assert!(!path.exists());
    stop.store(false, Ordering::SeqCst);
    let p = make();
    let path = dir.0.join(format!("research-{}", p.plan.run));
    assert!(execute(&dir.0, p, &stop, |_| {}, [|_| Err("fixture".into()); 3]).is_err());
    let anchor =
        serde_json::from_slice(&read_output(&path.join("anchor.json"), 4096).unwrap()).unwrap();
    let rows = verify(
        &read_output(&path.join("receipts.jsonl"), 65536).unwrap(),
        &anchor,
    )
    .unwrap();
    assert_eq!(rows.last().unwrap().status, "failed");
    assert!(!path.join("files.json").exists());
    let stages = AtomicUsize::new(0);
    let p = make();
    assert!(execute(
        &dir.0,
        p,
        &stop,
        |s| if s.stage == "render" {
            stages.fetch_add(1, Ordering::SeqCst);
            stop.store(true, Ordering::SeqCst)
        },
        [|_| Ok(vec![1]); 3]
    )
    .is_err());
    assert_eq!(stages.load(Ordering::SeqCst), 1);
}
#[test]
fn date_is_utc_and_leap_year_aware() {
    for (ms, day) in [
        (0, "1970-01-01"),
        (951782400000, "2000-02-29"),
        (1709251199999, "2024-02-29"),
        (1709251200000, "2024-03-01"),
    ] {
        assert_eq!(utc_date(ms).unwrap(), day)
    }
    assert!(utc_date(u64::MAX).is_err())
}
#[test]
#[ignore = "Saves only synthetic research outputs in a fresh local QA folder"]
fn export_sample() {
    let base = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("work")
        .join(format!("research-check-{}", token()));
    fs::create_dir(&base).unwrap();
    let result = render_bundle(&base, 30).unwrap();
    println!("Synthetic bundle {} / {}", base.display(), result.folder);
}
