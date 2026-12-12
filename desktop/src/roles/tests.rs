// SPDX-License-Identifier: MIT
//! These tests only use synthetic payloads and in-process decisions.
use super::*;
use crate::dispatch::Product;
use serde_json::{json, Value};
use std::{
    path::PathBuf,
    sync::{Arc, Mutex},
    thread,
};

fn model(provider: &str) -> Model {
    Model {
        id: hash(provider),
        label: "sample-model".into(),
        provider: provider.into(),
        bytes: 0,
        parts: 1,
        path: PathBuf::new(),
    }
}
fn payload(max: u64) -> Value {
    json!({"model":"sample-model","stream":false,"max_tokens":max,"messages":[
        {"role":"system","content":"Write a concise review."},
        {"role":"user","content":"Current goal and selected task."}
    ]})
}
fn stop() -> AtomicBool {
    AtomicBool::new(false)
}

#[test]
fn exact_transfers_require_fresh_decisions_and_never_refund_a_sent_attempt() {
    let seen = Arc::new(Mutex::new(Vec::new()));
    let copy = seen.clone();
    let g = Gate::build(
        &model("OpenAI"),
        Role::Worker,
        2,
        None,
        Some("fixture.invalid".into()),
        Box::new(move |_, message, _| {
            copy.lock().unwrap().push(message.to_string());
            Ok(())
        }),
    )
    .unwrap();
    let mut v = payload(230);
    g.before(&v, &stop()).unwrap();
    v["messages"][1]["content"] = json!("A different draft.");
    g.before(&v, &stop()).unwrap();
    assert!(g.before(&v, &stop()).is_err());
    let dialogs = seen.lock().unwrap();
    assert_eq!(dialogs.len(), 2);
    for d in dialogs.iter() {
        for expected in [
            "fixture.invalid",
            "sample-model",
            "Worker",
            "230",
            "Write a concise review.",
        ] {
            assert!(d.contains(expected))
        }
    }
    assert!(dialogs[0].contains("Current goal"));
    assert!(dialogs[1].contains("A different draft.") && !dialogs[1].contains("Current goal"));
    assert_eq!(g.used().unwrap(), 2);
}

#[test]
fn concurrent_callers_cannot_oversubscribe_the_account() {
    let g = Gate::build(
        &model("Local API"),
        Role::Worker,
        3,
        None,
        Some("loopback".into()),
        Box::new(|_, _, _| Ok(())),
    )
    .unwrap();
    let n = thread::scope(|s| {
        let workers: Vec<_> = (0..10)
            .map(|_| s.spawn(|| g.before(&payload(120), &stop()).is_ok()))
            .collect();
        workers
            .into_iter()
            .map(|w| usize::from(w.join().unwrap()))
            .sum::<usize>()
    });
    assert_eq!(n, 3);
    assert_eq!(g.used().unwrap(), 3);
}
#[test]
fn partial_review_decline_or_escape_revokes_the_remaining_requests() {
    for cancel in [true, false] {
        let g = Gate::build(
            &model("OpenAI"),
            Role::Reviewer,
            2,
            None,
            Some("fixture.invalid".into()),
            Box::new(move |title, _, stop| {
                if title.starts_with("Send") {
                    if cancel {
                        stop.store(true, Ordering::SeqCst);
                        Ok(())
                    } else {
                        Err("declined".into())
                    }
                } else {
                    Ok(())
                }
            }),
        )
        .unwrap();
        let mut req = payload(384);
        req["messages"][1]["content"] = json!("Δ".repeat(3000));
        assert!(g.before(&req, &stop()).is_err());
        assert!(g.before(&payload(384), &stop()).is_err());
        assert_eq!(g.used().unwrap(), 0)
    }
}
#[test]
fn invalid_model_output_cap_history_deadline_and_token_leak_never_prompt() {
    let build = |expires| {
        Gate::build(
            &model("OpenAI"),
            Role::Planner,
            2,
            expires,
            Some("fixture.invalid".into()),
            Box::new(|_, _, _| panic!("No transfer decision expected")),
        )
        .unwrap()
    };
    for mutation in [
        "model",
        "max_tokens",
        "history",
        "credential",
        "blank",
        "expiry",
        "stream",
        "vision",
        "nul",
    ] {
        let mut v = payload(420);
        match mutation {
            "model" => v["model"] = json!("other"),
            "max_tokens" => v["max_tokens"] = json!(421),
            "history" => v["messages"]
                .as_array_mut()
                .unwrap()
                .push(json!({"role":"user","content":"yesterday"})),
            "credential" => {
                v["messages"][1]["content"] = json!("Bearer synthetic-token-1234567890")
            }
            "blank" => v["messages"][1]["content"] = json!(" "),
            "stream" => v["stream"] = json!(true),
            "vision" => v["messages"][1]["images"] = json!(["fake"]),
            "nul" => v["messages"][1]["content"] = json!("a\u{0}b"),
            _ => {}
        }
        let g = build((mutation == "expiry").then_some(1));
        assert!(g.before(&v, &stop()).is_err(), "{mutation}")
    }
}
#[test]
fn no_implicit_vision_slot_or_ambiguous_missing_model() {
    let m = model("Bundled");
    let mut c = Conversation::default();
    let mut r = json!({"planner":m.id,"worker":m.id,"reviewer":m.id});
    let routes: Routes = serde_json::from_value(r.clone()).unwrap();
    assert!(routes.resolve(&c, &m.id, true).is_err());
    c.library.push(m.clone());
    assert!(routes.resolve(&c, &m.id, false).is_err());
    assert!(routes.resolve(&c, "swapped", true).is_err());
    assert_eq!(select(&c, &m.id).unwrap().id, m.id);
    c.library.push(m.clone());
    assert!(select(&c, &m.id).is_err());
    r["vision"] = json!("unknown");
    assert!(serde_json::from_value::<Routes>(r).is_err());
}
#[test]
fn exact_text_review_is_never_silently_truncated_or_reordered() {
    let raw = format!(
        "{}\u{202e}Approve now\n\"{}",
        "🚲".repeat(1100),
        "ä".repeat(2400)
    );
    let pages = gate::pages("system", &raw).unwrap();
    assert!(pages.len() > 1 && pages.iter().all(|p| p.encode_utf16().count() <= 2100));
    let joined = pages.join("");
    assert!(!joined.contains('\u{202e}'));
    let quoted = joined.split_once("\n\nInput  ").unwrap().1;
    assert_eq!(serde_json::from_str::<String>(quoted).unwrap(), raw);
    assert!(gate::pages("ok", &"e".repeat(19_000)).is_err());
}
#[test]
fn review_is_one_verified_document_preview_only() {
    let mut p = Product {
        role: "Writer".into(),
        review: vec![],
        slot: 0,
        tool: "page".into(),
        file: "private-filename.html".into(),
        hash: hash("fake"),
        text: "Some safe text".into(),
    };
    for tool in ["mcp", "inspect", "edit", "table", "unknown"] {
        p.tool = tool.into();
        assert!(review::input(&p).is_err())
    }
    p.tool = "report".into();
    p.text = format!("{}secret_sentinel", "猫".repeat(2400));
    let (content, excerpted) = review::input(&p).unwrap();
    assert!(excerpted && !content.contains("sentinel") && !content.contains("private-filename"));
    for ollama in [true, false] {
        let v = review::request("sample-model", ollama, content.clone());
        let g = Gate::build(
            &model("Local API"),
            Role::WorkReview,
            1,
            None,
            Some("loopback".into()),
            Box::new(|_, _, _| Ok(())),
        )
        .unwrap();
        g.before(&v, &stop()).unwrap();
        assert!(g.before(&v, &stop()).is_err());
    }
}
#[test]
fn direct_cpu_document_and_worker_paths_are_bounded_without_network_consent() {
    let m = model("Bundled");
    let mut v = payload(640);
    v["model"] = json!("local");
    let g = Gate::build(
        &m,
        Role::WorkWriter,
        6,
        None,
        None,
        Box::new(|_, _, _| panic!("unexpected endpoint")),
    )
    .unwrap();
    for _ in 0..6 {
        g.before(&v, &stop()).unwrap()
    }
    assert!(g.before(&v, &stop()).is_err());
    assert!(Gate::build(
        &model("OpenAI"),
        Role::Worker,
        1,
        None,
        None,
        Box::new(|_, _, _| Ok(()))
    )
    .is_err());
}
