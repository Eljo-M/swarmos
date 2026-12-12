// SPDX-License-Identifier: MIT
use super::*;
use serde_json::{json, Value};
use std::cell::RefCell;

struct Sandbox(PathBuf);
impl Sandbox {
    fn new() -> Self {
        let base = std::env::temp_dir().join(format!("swarmos-project-test-{}", token()));
        fs::create_dir(&base).unwrap();
        Self(base)
    }
}
impl Drop for Sandbox {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}
fn step(op: &str, id: &str, text: &str) -> Step {
    Step {
        op: op.into(),
        id: id.into(),
        text: text.into(),
    }
}
fn source() -> Draft {
    Draft {
        goal: "Local line total for three dollars per unit".into(),
        html:
            r#"<!doctype html><html lang="en"><head><meta charset="utf-8"><title>Line total</title>
<link rel="stylesheet" href="style.css"><script src="app.js" defer></script></head>
<body><h1>Line total</h1><input id="quantity" type="number" value="1">
<button id="calculate">Calculate</button><p id="total">Pending</p></body></html>"#
                .into(),
        css: "body{font:18px sans-serif;margin:24px}input{max-width:110px}p{color:teal}".into(),
        js: "document.getElementById('calculate').addEventListener('click', () => {
 const units=Number(document.getElementById('quantity').value);
 document.getElementById('total').textContent=String(units * 3);
});"
        .into(),
        steps: vec![
            step("fill", "quantity", "7"),
            step("value", "quantity", "7"),
            step("click", "calculate", ""),
            step("text", "total", "21"),
        ],
    }
}
fn observed(d: &Draft) -> Value {
    let rows=d.steps.iter().map(|s|
        json!({"op":s.op,"id":s.id,"ok":true,"actual_hash":(s.op!="click").then(||hash(&s.text)),"box":[6,9,10,11]})
    ).collect::<Vec<_>>();
    let replay = d
        .steps
        .iter()
        .enumerate()
        .map(|(i, s)| {
            json!({"elapsed_ms":10+i,
        "point":(s.op=="click").then_some([15,19]), "image":null})
        })
        .collect::<Vec<_>>();
    json!({"ok":true,"code":"pass","step":null,"assets":d.hashes(),"results":rows,"elapsed_ms":200,"image":null,"replay":replay})
}
fn decode(d: &Draft, o: &Value) -> Result<View> {
    View::decode(1, d, &bytes(o)?)
}
#[test]
fn recordings_require_ordered_samples_and_real_click_bounds() {
    let d = source();
    let o = observed(&d);
    assert!(decode(&d, &o).unwrap().has_recording());
    for (path, value) in [
        ("/replay", Value::Null),
        ("/replay", json!([])),
        ("/replay/1/elapsed_ms", json!(4)),
        ("/replay/3/elapsed_ms", json!(201)),
        ("/replay/2/point", json!([16, 19])),
        ("/replay/2/point", json!([15, 20])),
        ("/replay/2/point", json!([5, 9])),
        ("/replay/2/point", json!([6.5, 9])),
        ("/replay/2/point", json!([-1, 9])),
        ("/replay/1/point", json!([7, 9])),
        ("/replay/0/image", json!(STANDARD.encode("bad"))),
        ("/replay/0/image", json!("a".repeat(131_073))),
    ] {
        let mut bad = o.clone();
        *bad.pointer_mut(path).unwrap() = value;
        assert!(decode(&d, &bad).is_err(), "{path}");
    }
    let mut suppressed = o.clone();
    suppressed["code"] = json!("blocked");
    suppressed["ok"] = json!(false);
    assert!(decode(&d, &suppressed).is_err());
    suppressed["replay"] = json!([]);
    assert!(!decode(&d, &suppressed).unwrap().has_recording());
    let mut without_point = o;
    without_point["replay"][2]["point"] = Value::Null;
    assert!(decode(&d, &without_point).is_ok());
    without_point["replay"][2]
        .as_object_mut()
        .unwrap()
        .remove("point");
    assert!(decode(&d, &without_point).is_err());
}
#[test]
fn exact_preview_consumed_once() {
    let d = source();
    let mut state = State::default();
    let id = token();
    assert!(Pending::new(&d, None, "bad".into()).is_err());
    assert!(state.consume(&id).is_err());
    state.pending = Some(Pending::new(&d, None, id.clone()).unwrap());
    state.cancel();
    assert!(state.consume(&id).is_err());
    state.pending = Some(Pending::new(&d, None, id.clone()).unwrap());
    assert!(state.consume(&token()).is_err());
    assert!(state.pending.is_none());
    let mut old = Pending::new(&d, None, id.clone()).unwrap();
    old.since -= std::time::Duration::from_secs(901);
    state.pending = Some(old);
    assert!(state.consume(&id).is_err());
    state.pending = Some(Pending::new(&d, None, id.clone()).unwrap());
    let pending = state.consume(&id).unwrap();
    assert!(state.consume(&id).is_err());
    let p = pending.checked(&d, None).unwrap();
    assert_eq!(pending.preview.draft_hash, hash(bytes(&d).unwrap()));
    assert_eq!(pending.preview.plan_hash, hash(bytes(&p).unwrap()));
    assert!(p.review(d.steps.len()).contains(&pending.preview.plan_hash));
    assert!(pending.checked(&d, Some(&mock_pin().anchor)).is_err());
    for key in ["goal", "html", "css", "js"] {
        let mut changed = serde_json::to_value(&d).unwrap();
        changed[key] = json!("another value");
        assert!(pending
            .checked(&serde_json::from_value(changed).unwrap(), None)
            .is_err());
    }
    let mut changed = d.clone();
    changed.steps[3].text = "22".into();
    assert!(pending.checked(&changed, None).is_err());
}
#[test]
fn check_scope_and_payload() {
    let d = source();
    let raw = d.payload().unwrap();
    let data: Value = serde_json::from_slice(&raw).unwrap();
    assert_eq!(data.as_object().unwrap().len(), 3);
    assert!(data["capture"].as_bool().unwrap());
    assert!(!String::from_utf8(raw).unwrap().contains(&d.goal));
    for (i, item) in d.sources().iter().enumerate() {
        assert_eq!(
            STANDARD
                .decode(data["assets"][i].as_str().unwrap())
                .unwrap(),
            item.as_bytes()
        );
    }
    for id in [
        "",
        "*",
        "body > p",
        "#tag",
        "a.b",
        "../file",
        "a:focus",
        "a\0",
        "a\u{202a}",
        "01tag",
        &"a".repeat(65),
    ] {
        assert!(!target(id), "{id}");
    }
    assert!(target("an_ID-09"));
    assert!(!steps(&[step("click", "btn", "")]));
    assert!(!steps(&[
        step("click", "btn", "press"),
        step("text", "out", "1")
    ]));
    assert!(!steps(&[step("text", "out", "abc\u{2066}")]));
    assert!(!steps(&[]));
    let mut bad = d.clone();
    bad.js = "x".repeat(49153);
    assert!(bad.payload().is_err());
    bad.js = "x\u{feff}".into();
    assert!(bad.payload().is_err());
    assert!(guest::run_project(
        &AtomicBool::new(true),
        &d.payload().unwrap(),
        |_, _, _| panic!()
    )
    .is_err());
}
#[test]
fn test_source_model_and_markdown() {
    let mut m = crate::library::Model {
        id: token(),
        label: "Test".into(),
        provider: "Selected".into(),
        bytes: 1,
        parts: 1,
        path: "test".into(),
    };
    assert!(generate::allowed(&m));
    m.bytes = 0;
    assert!(!generate::allowed(&m));
    m.provider = "Online".into();
    m.bytes = 1;
    assert!(!generate::allowed(&m));
    let fence = "\x60\x60\x60";
    assert_eq!(
        generate::unquote("#app.js\nlet n=1;").unwrap(),
        "let n=1;\n"
    );
    assert_eq!(
        generate::unquote("app.js = true;").unwrap(),
        "app.js = true;\n"
    );
    assert_eq!(
        generate::unquote(&format!("{fence}javascript\nlet a=1;\n{fence}")).unwrap(),
        "let a=1;\n"
    );
    for invalid in [
        "".into(),
        "<script>alert(1)</script>".into(),
        format!("{fence}js\nlet a"),
        format!("{fence}css\nbody{{}}\n{fence}"),
        format!("intro\n{fence}js\npass\n{fence}"),
    ] {
        assert!(generate::unquote(&invalid).is_err());
    }
}
#[test]
fn exact_observations_or_refusal() {
    let d = source();
    let reply = observed(&d);
    assert!(decode(&d, &reply).unwrap().passed());
    for (path, value) in [
        ("/assets/1", json!(hash("edited"))),
        ("/results/0/box", json!([1, 1, 390, 1])),
        ("/results/2/id", json!("other")),
        ("/results/1/op", json!("click")),
        ("/results/3/actual_hash", json!(hash("wrong"))),
        ("/results/0/box", Value::Null),
        ("/results/2/actual_hash", json!(hash(""))),
        ("/results/0/ok", json!(false)),
        ("/results/3/box", json!([u32::MAX, 1, 2, 3])),
        ("/code", json!("script")),
        ("/step", json!(4)),
        ("/elapsed_ms", json!(25001)),
        ("/image", json!(STANDARD.encode(b"data"))),
    ] {
        let mut changed = reply.clone();
        *changed.pointer_mut(path).unwrap() = value;
        assert!(decode(&d, &changed).is_err(), "{path}");
    }
    let mut broken = reply.clone();
    broken["code"] = json!("mismatch");
    broken["ok"] = json!(false);
    broken["step"] = json!(3);
    broken["results"][3]["ok"] = json!(false);
    assert!(decode(&d, &broken).is_err());
    broken["results"][3]["actual_hash"] = json!(hash("10"));
    assert!(!decode(&d, &broken).unwrap().passed());
    broken["results"][3]["actual"] = json!("malicious readback");
    assert!(decode(&d, &broken).is_err());
}
fn mock_pin() -> Pin {
    Pin {
        anchor: Anchor {
            v: 1,
            run: token(),
            nonce: hash("nonce"),
            public_key: hash("public"),
            final_hash: hash("end"),
            count: 12,
        },
        parent: None,
        plan_hash: hash("plan"),
        passed: false,
        export_run: None,
        order: [1, 0],
        sealed: [hash("left"), hash("right")],
    }
}
#[test]
fn revision_changes_source_never_goal_or_check() {
    let d = source();
    let mut reply = observed(&d);
    reply["code"] = json!("script");
    reply["ok"] = json!(false);
    reply["replay"] = json!([]);
    let seat = decode(&d, &reply).unwrap();
    let pin = mock_pin();
    let mut state = State::default();
    assert!(state.pin(&pin.anchor.run).is_err());
    state.remember(pin.clone()).unwrap();
    assert!(state.remember(pin.clone()).is_err());
    let prior = Prior {
        draft: d.clone(),
        pin: &pin,
        seats: [seat.clone(), seat],
    };
    let req = generate::repair(&prior).unwrap().to_string();
    assert!(req.contains("failed_index") && !req.contains("actual_hash") && !req.contains("image"));
    assert!(check_revision(&d, Some(&prior)).is_err());
    let mut revised = d.clone();
    revised.js.push('\n');
    assert!(check_revision(&revised, Some(&prior)).is_ok());
    revised.steps[3].text = "10".into();
    assert!(check_revision(&revised, Some(&prior)).is_err());
    revised.steps = d.steps.clone();
    revised.goal.push('!');
    assert!(check_revision(&revised, Some(&prior)).is_err());
    let dir = Sandbox::new();
    assert!(journal::save(&dir.0, &pin, &AtomicBool::new(false), |_| panic!()).is_err());
    assert!(fs::read_dir(&dir.0).unwrap().next().is_none());
}
#[test]
#[ignore = "Desktop guest and NTFS required. Synthetic fixed project, no model or host execution."]
fn isolated_repair_and_marked_export() {
    let base = Sandbox::new();
    let stop = AtomicBool::new(false);
    let mut broken = source();
    broken.js = broken.js.replace("units * 3", "units + 3");
    let mut state = State::default();
    let failed = token();
    let p = Plan::new(&failed, &broken, None).unwrap();
    let (pin, report) =
        journal::execute(&base.0, &broken, &p, &stop, |_, _| {}).expect("isolated failed test");
    assert!(!pin.passed);
    assert_eq!(report.anchor.count, 12);
    for s in report.seats {
        assert_eq!(s.code, "mismatch");
        assert_eq!(s.step, Some(3));
        assert_eq!(s.results[3].actual_hash.as_ref(), Some(&hash("10")));
    }
    assert!(journal::save(&base.0, &pin, &stop, |_| panic!()).is_err());
    state.remember(pin).unwrap();
    assert!(previous(&base.0, &state, Some(&failed), "other goal").is_err());
    let prior = previous(&base.0, &state, Some(&failed), &broken.goal)
        .unwrap()
        .unwrap();
    let good = source();
    check_revision(&good, Some(&prior)).unwrap();
    let run = token();
    let p = Plan::new(&run, &good, Some(&prior.pin.anchor)).unwrap();
    let events = RefCell::new(Vec::new());
    let (pin, report) = journal::execute(&base.0, &good, &p, &stop, |a, b| {
        events.borrow_mut().push(format!("{a}.{b}"))
    })
    .expect("isolated repair");
    assert_eq!(events.into_inner().len(), 4);
    assert!(pin.passed && report.passed);
    assert_eq!(report.anchor.count, 12);
    assert_eq!(report.parent.as_deref(), Some(failed.as_str()));
    assert_eq!(report.replay_version, Some(1));
    let playback = serde_json::to_value(wire::recording(&base.0, &pin).unwrap()).unwrap();
    assert_eq!(playback["draft_hash"], report.draft_hash);
    assert_eq!(playback["policy"], report.policy);
    assert_eq!(playback["plan_hash"], report.plan_hash);
    for (idx, seat) in report.seats.iter().enumerate() {
        assert!(serde_json::to_value(seat).unwrap().get("replay").is_none());
        let events = playback["seats"][idx]["events"].as_array().unwrap();
        assert_eq!(events.len(), 4);
        for (i, event) in events.iter().enumerate() {
            assert_eq!(event["step"], i);
            assert_eq!(event["id"], good.steps[i].id);
            assert_eq!(event["op"], good.steps[i].op);
            assert_eq!(event["point"].is_array(), i == 2);
            assert!(event["image"].as_str().unwrap().len() > 500);
        }
    }
    for s in &report.seats {
        assert!(
            s.passed()
                && serde_json::to_value(s).unwrap()["image"]
                    .as_str()
                    .unwrap()
                    .len()
                    > 500
        );
    }
    let mut changed = pin.clone();
    changed.parent = None;
    assert!(journal::load(&base.0, &changed).is_err());
    assert!(journal::save(&base.0, &pin, &stop, |_| Err("denied".into())).is_err());
    assert!(journal::save(&base.0, &pin, &AtomicBool::new(true), |_| panic!()).is_err());
    let saved = journal::save(&base.0, &pin, &stop, |text| {
        assert!(text.contains(&p.draft_hash));
        Ok(())
    })
    .expect("marked files");
    assert_eq!(saved.anchor.count, 5);
    assert_eq!(Some(&saved.anchor.run), report.export_run.as_ref());
    assert!(journal::save(&base.0, &pin, &stop, |_| panic!()).is_err());
    for (name, input) in FILES.into_iter().zip(good.sources()) {
        let dir = base.0.join(&saved.folder);
        assert_eq!(fs::read(dir.join(name)).unwrap(), input.as_bytes());
        assert_eq!(
            fs::read(dir.join(format!("{name}:Zone.Identifier"))).unwrap(),
            b"[ZoneTransfer]\r\nZoneId=3\r\n"
        );
    }
    let folder = base.0.join(format!("lab-test-{run}"));
    for name in [
        "anchor.json",
        "plan.json",
        "seat-0.json",
        "seat-1.json",
        "receipts.jsonl",
        "draft.json",
    ] {
        let path = folder.join(name);
        let old = fs::read(&path).unwrap();
        fs::write(&path, b"altered").unwrap();
        assert!(journal::save(&base.0, &pin, &stop, |_| panic!()).is_err());
        fs::write(&path, old).unwrap();
    }
    journal::load(&base.0, &pin).unwrap();
    fs::write(folder.join("unexpected.json"), b"").unwrap();
    assert!(journal::load(&base.0, &pin).is_err());
}
