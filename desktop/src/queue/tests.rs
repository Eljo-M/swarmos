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
fn suggestions(goal: &str) -> Vec<Job> {
    let p = parts(goal).unwrap();
    // Intentionally unrelated output. It cannot add a connection, supply
    // an argument, force extra downloads or silently skip any part.
    let picks = p
        .iter()
        .map(|_| json!({"tool":"approval", "subject":"", "uses":0, "count":12}))
        .collect::<Vec<_>>();
    let raw = json!({"workers":4,"jobs":picks}).to_string();
    read(&p, &raw, 0).unwrap().1
}
#[test]
fn references_offer_only_a_reviewable_dependency_in_both_planning_modes() {
    for goal in [
        "Please calculate 120 * 3 in Calculator then type the result in Notepad",
        "Open Calculator and calculate 120 * 3, then open Notepad and type it",
        "Use Calculator to compute 120 * 3 and paste its value into Notepad",
        "Compute 120 * 3 in Calculator; put that number in Notepad",
        "Compute 120 * 3 in Calculator then open Notepad and type the result, please.",
        "Calculate 120 * 3 in Calculator and write in Notepad: the calculated total",
    ] {
        let Review::Outline { outline, .. } = fallback(goal, &parts(goal).unwrap(), INVALID) else {
            panic!()
        };
        for j in [suggestions(goal), outline] {
            assert_eq!(j.len(), 2, "{goal}");
            assert_eq!(j[0].tool, "calculator", "{goal}");
            assert_eq!(j[0].subject, "120 * 3", "{goal}");
            assert_eq!(j[1].tool, "notepad", "{goal}");
            assert_eq!(j[1].after, Some(0), "{goal}");
            assert!(j[1].subject.is_empty(), "{goal}");
            assert!(serde_json::to_value(&j[1]).unwrap().get("input").is_none());
        }
    }
}
#[test]
fn ambiguous_references_never_turn_into_literal_text() {
    for goal in [
        "Open Paint then type the result in Notepad",
        "Type it in Notepad then launch Paint",
        "Calculate 3+7 in Calculator, calculate 4+5 in Calculator then type the result in Notepad",
        "Calculate 2+8 in Calculator then type the result and its units in Notepad",
        "Calculate 2+8 in Calculator then open Notepad and type the answer, rounded.",
        "Calculate 7/0 in Calculator then type the result in Notepad",
        "Search Wikipedia for ocelots then type the sources in Notepad",
        "Calculate 3-2 in Calculator then open Word then paste it into Notepad",
    ] {
        let jobs = suggestions(goal);
        let note = jobs.iter().find(|j| j.task.contains("Notepad")).unwrap();
        assert_eq!(note.tool, "unsupported", "{goal}");
        assert_eq!(note.subject, "", "{goal}");
    }
    for text in [
        "it",
        "the result",
        "the previous answer",
        "delete the file",
        "Réponse  7",
    ] {
        let goal = format!("Calculate 3+5 in Calculator then write “{text}” in Notepad.");
        let j = suggestions(&goal);
        assert_eq!(j[1].subject, text);
        assert_eq!(j[1].tool, "notepad");
    }
}
#[test]
fn mixed_scopes_keep_requested_unsupported_work_in_the_plan() {
    for (goal, first, second) in [
        (
            "Search my files for invoices and create a checklist",
            "local",
            "files",
        ),
        ("Open Paint and draw a tree", "launch", "unsupported"),
        ("Open Paint then sketch a cloud", "launch", "unsupported"),
        (
            "Find papers about seagrass, then create a cited slide deck",
            "research",
            "research_export",
        ),
        (
            "Find duplicates in my folder, then make a checklist",
            "unsupported",
            "files",
        ),
        (
            "Look up Arctic foxes on Wikipedia then open Paint",
            "unsupported",
            "launch",
        ),
        (
            "Find two images of skis and summarize them",
            "photos",
            "unsupported",
        ),
        (
            "Research tidal power and write a report",
            "research",
            "files",
        ),
        (
            "Find five photos of lakes then open Calculator",
            "photos",
            "launch",
        ),
        ("Open Paint and export a snapshot", "launch", "unsupported"),
        (
            "Dig up four photos of meadow flowers, then open Clock",
            "photos",
            "launch",
        ),
        (
            "Bring up five images of sea turtles, then launch Calculator",
            "photos",
            "launch",
        ),
        (
            "Find six papers about plants, then update the existing deck",
            "research",
            "unsupported",
        ),
        (
            "Collect three studies on reefs then save only a PDF",
            "research",
            "unsupported",
        ),
    ] {
        let jobs = suggestions(goal);
        assert_eq!(jobs.len(), 2, "{goal}");
        assert_eq!(jobs[0].tool, first, "{goal}");
        assert_eq!(jobs[1].tool, second, "{goal}");
        assert!(jobs
            .iter()
            .all(|r| goal.contains(&r.task) && r.task.contains(&r.subject)));
    }
    let goal = "Find local files named Été 2025, open Paint and fetch three photos of herons";
    let j = suggestions(goal);
    assert_eq!(j.len(), 3);
    assert_eq!(j[0].subject, "Été 2025");
    assert_eq!(j[1].subject, "Paint");
    assert_eq!(j[2].subject, "herons");
    assert_eq!(j[2].count, 3);
    let jobs = suggestions("Design a device, draft a schedule, and amend the manual");
    assert_eq!(jobs.len(), 3);
    assert_eq!(jobs[0].tool, "unsupported");
    assert_eq!(jobs[2].tool, "unsupported");
    let jobs = suggestions("Find five papers about grasses then compile a cited presentation");
    assert_eq!(jobs[1].tool, "research_export");
    assert_eq!(jobs[1].subject, jobs[1].task);
    assert_eq!(jobs[1].after, Some(0));
}
#[test]
fn a_model_cannot_expand_or_invent_picture_scope() {
    for (goal, expected) in [
        ("Find 1 photo of 2 cranes then open Paint", 1),
        ("Find two pictures of birds in 2024 then open Paint", 2),
        ("Find photos of beetles then open Paint", 4),
        ("Find 13 photos of rabbits then open Paint", 0),
        ("Get two or three photos of bison then open Paint", 0),
        ("Find photos of those then open Paint", 0),
    ] {
        let j = suggestions(goal);
        if expected == 0 {
            assert_eq!(j[0].tool, "unsupported", "{goal}");
        } else {
            assert_eq!(j[0].count, expected, "{goal}");
        }
    }
    let p = parts("Find 3 photos of notebooks then open Paint").unwrap();
    let mut v = pair("photos", "launch");
    v["jobs"][0]["subject"] = json!("book");
    assert!(read(&p, &v.to_string(), 0).unwrap().1[0].subject.is_empty());
}
#[test]
fn research_counts_are_literal_and_do_not_cross_the_topic_boundary() {
    for (task, count, topic) in [
        ("Collect one article on marine algae", 1, "marine algae"),
        ("Find 60 papers on 5G", 60, "5G"),
        (
            "Review thirteen studies about tropical forests",
            13,
            "tropical forests",
        ),
        (
            "Find twenty-one journal articles about climate in 2024",
            21,
            "climate in 2024",
        ),
        (
            "Collect fifty nine recent peer-reviewed papers on lakes",
            59,
            "lakes",
        ),
        ("Find sixty publications on snow", 60, "snow"),
        ("Look up an abstract on forests", 1, "forests"),
        (
            "Search for 8 academic papers on Three Sisters",
            8,
            "Three Sisters",
        ),
        ("Research tidal power", 30, "tidal power"),
        (
            "Deep research on five studies of heat",
            30,
            "five studies of heat",
        ),
        ("Search Crossref for 2019 emissions", 30, "2019 emissions"),
    ] {
        let goal = format!("{task} then open Paint");
        let p = parts(&goal).unwrap();
        let mut model = pair("research", "launch");
        model["jobs"][0]["count"] = json!(60);
        model["jobs"][0]["subject"] = json!("unrelated");
        let Review::Outline { outline, .. } = fallback(&goal, &p, INVALID) else {
            panic!()
        };
        for rows in [read(&p, &model.to_string(), 0).unwrap().1, outline] {
            assert_eq!(rows[0].tool, "research", "{task}");
            assert_eq!(rows[0].count, count, "{task}");
            assert_eq!(rows[0].subject, topic, "{task}");
            assert_eq!(rows[1].count, 1);
        }
    }
    for task in [
        "Find zero papers on lakes",
        "Find 61 studies on insects",
        "Find 3 or 5 papers on fish",
        "Collect 5-8 articles about marine biology",
        "Review sixty-two studies on space",
        "Find 2.5 papers on sand",
        "Review 3 papers on ozone and 2 studies on air",
        "Find 3 5 papers about ice",
        "Get several papers on mountains",
        "Find -5 papers on mushrooms",
        "Collect 4 paper about heat",
        "Find two dozen articles on soil",
    ] {
        let j = suggestions(&format!("{task} then open Paint"));
        assert_eq!(j[0].tool, "unsupported", "{task}");
        assert_eq!(j[0].subject, "");
        assert_eq!(j[0].count, 1);
    }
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
