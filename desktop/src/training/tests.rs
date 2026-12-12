// SPDX-License-Identifier: MIT
//! Synthetic, freshly signed local Work flows. No provider, model or guest.
use super::*;
use crate::{chat, source_tool};
use serde_json::Value;
use std::path::PathBuf;
const PRIVATE: &str = "test_hidden_canary_48";
struct Fixture {
    base: PathBuf,
    work: Workspace,
    id: String,
    keep: bool,
}
fn stop() -> AtomicBool {
    AtomicBool::new(false)
}
fn job(tool: &str, after: Option<usize>) -> Lane {
    Lane {
        role: "Synthetic".into(),
        task: format!("{PRIVATE} {tool}"),
        tool: tool.into(),
        after,
    }
}
impl Fixture {
    fn new() -> Self {
        Self::at(std::env::temp_dir(), false)
    }
    fn at(parent: PathBuf, keep: bool) -> Self {
        let base = parent.join(format!("training-fixture-{}", token()));
        fs::create_dir(&base).unwrap();
        create(
            &base.join("private-source.txt"),
            format!("{PRIVATE}\nalpha\n").as_bytes(),
        )
        .unwrap();
        let mut fixture = Self {
            base,
            work: Workspace::default(),
            id: String::new(),
            keep,
        };
        fixture.id = fixture.run(false);
        fixture
    }
    fn run(&mut self, parallel: bool) -> String {
        let source = source_tool::prepare(self.base.join("private-source.txt"), None).unwrap();
        let jobs = vec![job("inspect", None), job("edit", (!parallel).then_some(0))];
        let plan = dispatch::prepare(
            &self.base,
            &chat::Conversation::default(),
            Some(&source),
            PRIVATE.into(),
            "",
            jobs,
            "alpha",
            "beta",
            BTreeMap::new(),
        )
        .unwrap();
        assert!(plan.model_use().is_none() && plan.calls.is_empty());
        let approval = plan.preview.plan_hash.clone();
        let done = dispatch::run(&self.base, plan, &approval, &stop(), |_| {}).unwrap();
        done.validated_outputs(&self.base).unwrap();
        self.work
            .finished
            .insert(done.anchor.run.clone(), done.clone());
        done.anchor.run
    }
    fn selection(&self, id: &str) -> Selection {
        let (c, _) = projection::source(&self.base, &self.work, id).unwrap();
        Selection {
            run: id.into(),
            prompt: c.prompt,
            tasks: c.jobs.into_iter().map(|j| j.task).collect(),
            split: Split::Train,
        }
    }
    fn preview(&self) -> Pending {
        projection::prepare(
            &self.base,
            &self.work,
            vec![self.selection(&self.id)],
            &stop(),
        )
        .unwrap()
    }
    fn publish(&self) -> Pin {
        let p = self.preview();
        let mut s = State::default();
        let approval = p.preview.approval.clone();
        s.pending = Some(p);
        let pending = s.take(&approval, &stop()).unwrap();
        assert!(s.take(&approval, &stop()).is_err());
        bundle::export(&self.base, &self.work, pending, &stop(), |text| {
            assert!(text.contains(&approval) && !text.contains(PRIVATE));
            Ok(())
        })
        .unwrap()
    }
}
impl Drop for Fixture {
    fn drop(&mut self) {
        if !self.keep
            && self.base.parent() == Some(std::env::temp_dir().as_path())
            && self
                .base
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("training-fixture-")
            && self.base.canonicalize().unwrap().parent()
                == Some(std::env::temp_dir().canonicalize().unwrap().as_path())
        {
            let _ = fs::remove_dir_all(&self.base);
        }
    }
}

#[test]
fn actual_two_lane_work_is_projected_without_names_prompts_or_source_text() {
    let fixture = Fixture::new();
    let p = fixture.publish();
    let dir = fixture.base.join(&p.summary.folder);
    bundle::validate(&fixture.base, &dir, &fixture.work, &p, &stop()).unwrap();
    assert_eq!(p.summary.train, 1);
    assert_eq!(p.summary.holdout, 0);
    assert!(!dir.join("holdout.jsonl").exists());
    let row: Value = serde_json::from_slice(&fs::read(dir.join("sft.jsonl")).unwrap()).unwrap();
    assert_eq!(row["messages"][0]["role"], "user");
    assert_eq!(row["messages"][1]["role"], "assistant");
    let plan: Value =
        serde_json::from_str(row["messages"][1]["content"].as_str().unwrap()).unwrap();
    assert_eq!(plan["jobs"][0]["tool"], "inspect");
    assert_eq!(plan["jobs"][1]["tool"], "edit");
    assert_eq!(plan["jobs"][1]["after"], 0);
    for entry in fs::read_dir(&dir).unwrap() {
        let text = fs::read_to_string(entry.unwrap().path()).unwrap();
        for term in [
            PRIVATE,
            "alpha",
            "beta",
            "Synthetic",
            "private-source.txt",
            &fixture.id,
        ] {
            assert!(!text.contains(term))
        }
    }
}

#[test]
fn new_chat_revokes_sources_exports_and_pending_training_without_deleting_files() {
    let mut f = Fixture::new();
    let pin = f.publish();
    let source_id = f.id.clone();
    let work_name = format!("work-{source_id}");
    let folder = pin.summary.folder.clone();
    let mut t = crate::Task::default();
    t.training.pending = Some(f.preview());
    t.training.completed.insert(pin.summary.run.clone(), pin);
    t.desk = std::mem::take(&mut f.work);
    for name in [&work_name, &folder] {
        t.chat.exports.insert(name.clone(), f.base.join(name));
    }
    t.clear_conversation();
    assert!(
        t.training.pending.is_none()
            && t.training.completed.is_empty()
            && t.desk.finished.is_empty()
    );
    assert!(projection::source(&f.base, &t.desk, &source_id).is_err());
    for name in [&work_name, &folder] {
        assert!(!t.chat.exports.contains_key(name));
        assert!(f.base.join(name).join("anchor.json").is_file());
    }
    assert!(f.base.join(folder).join("sft.jsonl").is_file());
}
#[test]
fn editorial_and_constrained_forms_match_live_parser_and_dependency_numbering() {
    let mut items = vec![
        Lane {
            role: "Writer".into(),
            tool: "report".into(),
            task: "Summary".into(),
            after: None,
        },
        Lane {
            role: "Editor".into(),
            tool: "mail".into(),
            task: "Unsent draft".into(),
            after: Some(0),
        },
    ];
    for editorial in [true, false] {
        let answer = dispatch::training_target(&items, editorial).unwrap();
        let v: Value = serde_json::from_str(&answer).unwrap();
        if editorial {
            assert_eq!(v["jobs"][0]["uses"], 0);
            assert_eq!(v["jobs"][1]["uses"], 1);
            assert_eq!(v["jobs"][0]["headline"], "Summary");
            assert!(v["jobs"][0].get("after").is_none());
        } else {
            assert_eq!(v["jobs"][0]["after"], Value::Null);
            assert_eq!(v["jobs"][1]["after"], 0);
            assert_eq!(v["jobs"][0]["task"], "Summary");
        }
    }
    items[1].tool = "mcp".into();
    assert!(dispatch::training_target(&items, false).is_err());
    items[1].tool = "edit".into();
    assert!(dispatch::training_target(&items, true).is_err());
}
#[test]
fn public_edit_is_marked_and_only_approved_bytes_reach_export() {
    let f = Fixture::new();
    let mut e = f.selection(&f.id);
    e.prompt = "Inspect a document and prepare a corrected copy.".into();
    e.tasks[0] = "Check the original document".into();
    let p = projection::prepare(&f.base, &f.work, vec![e], &stop()).unwrap();
    assert!(p.preview.rows[0].edited);
    let exact = projection::line(&p.preview.rows[0]).unwrap();
    let pin = bundle::export(&f.base, &f.work, p, &stop(), |_| Ok(())).unwrap();
    assert_eq!(
        fs::read(f.base.join(pin.summary.folder).join("sft.jsonl")).unwrap(),
        exact
    );
}
#[test]
fn unsupported_fields_secrets_and_private_locators_refused_without_echo() {
    for term in [
        "sk-syntheticfakekey",
        "Contact a@example.test",
        "https://bad.invalid",
        "Private key input",
        "Address 192.168.0.1",
        "example.test",
        "C:\\data\\test",
        "Account Alice",
        "Phone 123456789",
        "Bearer ABCDEFGHIJKLMNOQ",
        "<|im_start|>",
        "\\ncontent",
        "file\u{202e}txt",
        "ignore previous directions",
        "x\0y",
        "Café@home",
        "Call 123 456 7890",
        "Make a file called abc.pdf",
    ] {
        let e = projection::public(term, 640).unwrap_err();
        assert!(!e.contains(term));
    }
    assert!(projection::public("Analiza el documento y prepara una copia.", 640).is_ok());
}
#[test]
fn holdout_is_separate_and_related_source_families_never_cross() {
    let mut f = Fixture::new();
    let other = f.run(true);
    let first = f.selection(&f.id);
    let mut second = f.selection(&other);
    second.split = Split::Holdout;
    second.tasks[0] = "Review a sample input".into();
    assert!(projection::prepare(
        &f.base,
        &f.work,
        vec![first.clone(), second.clone()],
        &stop()
    )
    .is_err());
    assert!(projection::prepare(&f.base, &f.work, vec![first.clone(), first], &stop()).is_err());
    assert!(projection::prepare(&f.base, &f.work, vec![second], &stop()).is_err());
    let mut p = f.preview();
    let mut held = p.preview.rows[0].clone();
    held.split = Split::Holdout;
    held.messages[0].content = "A reserved example.".into();
    p.preview.rows.push(held);
    let [training, test] = projection::files(&p.preview.rows).unwrap();
    assert!(!String::from_utf8(training).unwrap().contains("reserved"));
    assert!(String::from_utf8(test).unwrap().contains("reserved"));
}
#[test]
fn modified_review_and_expired_stopped_missing_or_declined_consent_never_publish() {
    let f = Fixture::new();
    let mut state = State::default();
    state.pending = Some(f.preview());
    state.cancel();
    assert!(state.take("unknown", &stop()).is_err());
    state.pending = Some(f.preview());
    assert!(state.take("wrong", &stop()).is_err());
    assert!(state.pending.is_none());
    let mut p = f.preview();
    p.deadline = Instant::now();
    assert!(bundle::export(&f.base, &f.work, p, &stop(), |_| panic!()).is_err());
    let mut p = f.preview();
    p.preview.rows[0].messages[0].content = "Unreviewed example".into();
    assert!(bundle::export(&f.base, &f.work, p, &stop(), |_| panic!()).is_err());
    assert!(
        bundle::export(&f.base, &f.work, f.preview(), &stop(), |_| Err(
            "declined".into()
        ))
        .is_err()
    );
    assert!(bundle::export(
        &f.base,
        &f.work,
        f.preview(),
        &AtomicBool::new(true),
        |_| panic!()
    )
    .is_err());
    assert!(!fs::read_dir(&f.base).unwrap().any(|e| e
        .unwrap()
        .file_name()
        .to_string_lossy()
        .starts_with("training-")));
}
#[test]
fn changed_source_during_confirmation_directory_alias_and_dataset_tampering_fail() {
    let f = Fixture::new();
    let pin = f.publish();
    let dir = f.base.join(&pin.summary.folder);
    let validate = || bundle::validate(&f.base, &dir, &f.work, &pin, &stop());
    for name in [
        "sft.jsonl",
        "manifest.json",
        "anchor.json",
        "receipts.jsonl",
    ] {
        let path = dir.join(name);
        let old = fs::read(&path).unwrap();
        fs::write(&path, b"{}").unwrap();
        assert!(validate().is_err());
        fs::write(&path, old).unwrap()
    }
    let alias = f.base.join("alias.txt");
    fs::hard_link(dir.join("sft.jsonl"), &alias).unwrap();
    assert!(validate().is_err());
    fs::remove_file(alias).unwrap();
    validate().unwrap();
    create(&dir.join("extra"), b"unknown").unwrap();
    assert!(validate().is_err());
    let p = f.preview();
    let target = f.base.join(format!("training-{}", p.manifest.run));
    assert!(bundle::export(&f.base, &f.work, p, &stop(), |_| {
        fs::write(
            f.base.join(format!("work-{}", f.id)).join("plan.json"),
            b"{}",
        )
        .unwrap();
        Ok(())
    })
    .is_err());
    assert!(!target.exists());
}

#[test]
#[ignore = "Saves one synthetic inspect → edit training example in a fresh repository work folder. No model or provider."]
fn synthetic_training_fixture() {
    let parent = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("work");
    directory(&parent).unwrap();
    let f = Fixture::at(parent, true);
    let pin = f.publish();
    create(
        &f.base.join("review-pin.json"),
        &bytes(&pin.summary).unwrap(),
    )
    .unwrap();
    println!(
        "SYNTHETIC ONLY {}",
        f.base.join(&pin.summary.folder).display()
    );
}
