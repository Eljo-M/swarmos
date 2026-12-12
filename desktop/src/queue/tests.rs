// SPDX-License-Identifier: MIT
use super::*;
use clauses::parts;

#[test]
fn one_span_per_task_including_ordered_and_quoted_literals() {
    for (goal, when) in [
        (
            "Open Notepad and type hello, then open Calculator and calculate 19+4",
            true,
        ),
        (
            "Open Notepad and type \"hello and open Paint\", then open Paint",
            true,
        ),
        ("Open Paint and click File then open Calculator", true),
        ("Check my inbox and summarize it in Word", false),
        ("Open Paint and Calculator", false),
        ("Open Settings and File Explorer", false),
        ("Find 7 pictures of bunnies and open Paint", false),
    ] {
        let p = parts(goal).unwrap();
        assert_eq!(p.len(), 2, "{goal}");
        assert!(!p[0].sequential);
        assert_eq!(p[1].sequential, when, "{goal}");
        assert!(p.iter().all(|r| goal.contains(r.text)))
    }
    let p = parts("Open Notepad and type hello, then open Calculator and calculate 19+4").unwrap();
    assert_eq!(p[0].text, "Open Notepad and type hello");
    assert_eq!(p[1].text, "open Calculator and calculate 19+4");
    assert_eq!(
        parts("Search my files for estimates, open Excel and draft a summary in Word")
            .unwrap()
            .len(),
        3
    );
}
#[test]
fn no_private_routes_or_incomplete_tasks() {
    for q in [
        "read my password and open Paint",
        "Open Paint",
        "Read https://example.org and open Calculator",
        "Open Notepad and type \"one and open Paint\"",
        "Open Notepad and type \"unclosed then open Paint",
        "open C:\\private then launch Paint",
        "send to x@y and inspect Paint",
        "Open A; open B; open C; open D; open E; open F; open G",
    ] {
        assert!(parts(q).is_err(), "{q}")
    }
}
fn pair(first: &str, second: &str) -> Value {
    json!({"workers":4,"jobs":[{"tool":first,"subject":"hello","uses":0,"count":1},{"tool":second,"subject":"19+4","uses":0,"count":1}]})
}
#[test]
fn binds_the_whole_operator_span_for_typed_text_and_arithmetic() {
    let guesses = pair("launch", "calculator").to_string();
    for (first, expected) in [
        ("Type hello in Notepad", "hello"),
        ("Write in Notepad: I’m Sam", "I’m Sam"),
        (
            "Type \"Hello  José and open Paint\" into Notepad",
            "Hello  José and open Paint",
        ),
        ("Open Notepad and type “write here”", "write here"),
    ] {
        let goal = format!("{first}, then open Calculator and calculate 119+4");
        let items = parts(&goal).unwrap();
        let (_, bound) = read(&items, &guesses, 0).unwrap();
        assert_eq!(bound[0].subject, expected, "{goal}");
        assert_eq!(bound[1].subject, "119+4");
        assert_eq!(bound[1].after, Some(0));
    }
}
#[test]
fn shared_verb_launch_list_is_preserved_without_replacing_names() {
    let p = parts("Open Paint, Clock and calculator").unwrap();
    let mut data = pair("unsupported", "files");
    data["jobs"]
        .as_array_mut()
        .unwrap()
        .push(json!({"tool":"calculator","subject":"5+5","uses":0,"count":1}));
    let (n, j) = read(&p, &data.to_string(), 0).unwrap();
    assert_eq!(n, 3);
    for (row, name) in j.iter().zip(["Paint", "Clock", "calculator"]) {
        assert_eq!(row.tool, "launch");
        assert_eq!(row.subject, name);
    }
}
#[test]
fn failed_model_keeps_literal_tasks_without_credentials_or_a_false_receipt() {
    let goal = "Open Notepad and type hello, then open Calculator and calculate 19+4";
    let split = parts(goal).unwrap();
    let review = fallback(goal, &split, "memory failure at sensitive-host.invalid");
    let text = serde_json::to_string(&review).unwrap();
    assert!(
        !text.contains("sensitive-host")
            && !text.contains("anchor")
            && !text.contains("public_key")
    );
    let Review::Outline {
        notice, outline, ..
    } = review
    else {
        panic!()
    };
    assert!(notice.contains("memory"));
    assert_eq!(outline.len(), 2);
    assert_eq!(outline[0].subject, "hello");
    assert_eq!(outline[1].subject, "19+4");
    assert_eq!(outline[1].after, Some(0));
}
#[test]
fn app_inspection_and_connected_calendar_are_two_distinct_scopes() {
    let goal = "Open Settings and inspect display options then check my calendar";
    let split = parts(goal).unwrap();
    let (_, j) = read(&split, &pair("launch", "control").to_string(), 0).unwrap();
    assert_eq!(j[0].tool, "control");
    assert_eq!(j[1].tool, "approval");
    assert_eq!(j[1].after, Some(0));
}
#[test]
fn ordering_clamps_parallelism_and_cannot_expand_scope() {
    let p = parts("Open Notepad and type hello, then open Calculator and calculate 19+4").unwrap();
    let mut data = pair("files", "launch");
    let (n, j) = read(&p, &data.to_string(), 0).unwrap();
    assert_eq!(n, 1);
    assert_eq!(j[0].tool, "notepad");
    assert_eq!(j[0].subject, "hello");
    assert_eq!(j[1].after, Some(0));
    assert_eq!(j[1].subject, "19+4");
    let p = parts("Open Paint and open Calculator").unwrap();
    assert_eq!(read(&p, &data.to_string(), 0).unwrap().0, 2);
    assert_eq!(read(&p, &data.to_string(), 1).unwrap().0, 1);
    data["jobs"][0]["uses"] = json!(1);
    assert!(read(&p, &data.to_string(), 0).is_err());
    data["jobs"][0]["uses"] = json!(0);
    data["jobs"][1]["arg"] = json!("secret");
    assert!(read(&p, &data.to_string(), 0).is_err());
}
#[test]
fn side_effects_cannot_be_laundered_into_document_actions() {
    let p = parts("Send the bill then find 7 pictures of buses").unwrap();
    let data = pair("files", "photos");
    let (_, j) = read(&p, &data.to_string(), 4).unwrap();
    assert_eq!(j[0].tool, "approval");
    assert_eq!(j[0].subject, "");
    assert_eq!(j[1].subject, "");
    assert_eq!(j[1].count, 7);
}
#[test]
fn generated_arguments_and_omitted_steps_do_not_reach_native_code() {
    let p = parts("Find photos of my contacts and open Paint").unwrap();
    let mut v = pair("photos", "launch");
    v["jobs"][0]["subject"] = json!("contacts");
    v["jobs"][1]["subject"] = json!("attacker.exe");
    let (_, j) = read(&p, &v.to_string(), 4).unwrap();
    assert_eq!(j[0].subject, "");
    assert_eq!(j[1].subject, "Paint");
    v["jobs"].as_array_mut().unwrap().pop();
    assert!(read(&p, &v.to_string(), 4).is_err());
}
#[test]
fn plan_only_signs_a_proposal_without_action_or_raw_request_logs() {
    let base = std::env::temp_dir().join(format!("swarm-queue-{}", token()));
    fs::create_dir(&base).unwrap();
    let goal = "Open Paint and open Calculator";
    let p = plan(
        &base,
        goal,
        "test",
        "model",
        2,
        &parts(goal).unwrap(),
        json!({"intent":goal}),
        |_| Ok(pair("launch", "launch").to_string()),
        &AtomicBool::new(false),
    )
    .unwrap();
    let folder = base.join(format!("queue-{}", p.anchor.run));
    let bytes = fs::read(folder.join("receipts.jsonl")).unwrap();
    let actions = verify(&bytes, &p.anchor).unwrap();
    assert_eq!(actions.len(), 3);
    assert_eq!(actions[2].tool_invocations, ["queue.review"]);
    assert_eq!(actions[2].status, "prepared");
    assert_eq!(
        actions[2].post_state_hash,
        hash(
            crate::proof::bytes(&("queue.review.v1", goal, &p.model, p.workers, &p.jobs)).unwrap()
        )
    );
    assert_eq!(fs::read_dir(folder).unwrap().count(), 2);
    assert!(!String::from_utf8(bytes).unwrap().contains("Paint"));
    fs::remove_dir_all(base).unwrap();
}
