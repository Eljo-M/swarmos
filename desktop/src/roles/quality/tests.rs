// SPDX-License-Identifier: MIT
use super::*;

fn draft(text: &str) -> Agent {
    Agent {
        role: "Writer".into(),
        task: "Draft the requested part".into(),
        output: text.into(),
        draft: None,
    }
}

#[test]
fn complete_and_incomplete_drafts_stay_attributed() {
    let agents = [
        draft("First worker fragment"),
        draft("Second worker finished."),
        draft("Third worker fragment"),
    ];
    let screened = prepare("Describe the results", &agents, &[true, false, true]);
    assert_eq!(screened.omitted, 2);
    assert!(screened.extra.contains("Second worker finished."));
    assert!(!screened.extra.contains("fragment"));
    assert_eq!(agents[0].output, "First worker fragment");
    assert!(screened
        .note("Request", "Response.", false)
        .unwrap()
        .contains("some drafts"));
}

#[test]
fn no_omitted_draft_is_forwarded_or_presented_as_reviewed() {
    let goal = "An exhibition runs on Friday. Draft an invitation and a checklist without names.";
    let agents = [
        draft("Select a Friday for the exhibition."),
        draft("Dear [Recipient's Name], please confirm your attendance."),
    ];
    let screened = prepare(goal, &agents, &[false, false]);
    assert!(screened.extra.is_empty());
    let message = screened
        .note(goal, "Please RSVP by this week.", false)
        .unwrap();
    assert!(message.contains("request alone"));
    assert!(message.contains("requirement"));
    assert!(message.len() < 240);
    assert!(!message.contains("exhibition"));
    assert_eq!(concern(goal, &agents[0].output), Some(Concern::Schedule));
    assert_eq!(concern(goal, &agents[1].output), Some(Concern::Placeholder));
}

#[test]
fn never_clip_a_worker_statement_for_handoff() {
    let exact = "🧭".repeat(800);
    let longer = format!("{exact}!");
    let screened = prepare("Compass", &[draft(&exact), draft(&longer)], &[false, false]);
    assert!(screened.extra.contains(&exact));
    assert_eq!(screened.omitted, 1);
    assert!(prepare("Compass", &[draft("unexpected")], &[])
        .extra
        .is_empty());
    assert!(prepare("Compass", &[], &[])
        .note("Compass", "Complete.", false)
        .is_none());
}

#[test]
fn explicit_requirements_and_supported_contacts_are_retained() {
    let goal = "Write an invitation for Tuesday. RSVP by Wednesday at rsvp@example.invalid.";
    for good in [
        "Tuesday is confirmed.",
        "Please confirm attendance by Wednesday.",
        "Send an RSVP to rsvp@example.invalid.",
    ] {
        assert_eq!(concern(goal, good), None, "{good}");
    }
    for (bad, issue) in [
        ("Join us on Thursday.", Concern::Schedule),
        ("Registration is required.", Concern::Requirement),
        ("A photo ID is required.", Concern::Requirement),
        ("Please contact other@example.invalid.", Concern::Contact),
        ("Register on https://example.invalid.", Concern::Contact),
    ] {
        assert_eq!(concern(goal, bad), Some(issue), "{bad}");
    }
}

#[test]
fn illustrative_and_unrelated_material_is_left_alone() {
    for (goal, text) in [
        (
            "Give me a template invitation",
            "Dear [Name], please RSVP by [Date].",
        ),
        (
            "Write a fictional email",
            "I have sent a letter to my future self.",
        ),
        ("Explain a Markdown link", "See [Name](#reference)."),
        (
            "Describe an operating system",
            "A deadline is a scheduling constraint.",
        ),
        (
            "Give me three options for our Monday meeting",
            "We could choose a day or move to Friday.",
        ),
        (
            "Plan an event and suggest an alternative to Monday.",
            "Try Tuesday.",
        ),
        ("Write a checklist", "- [ ] Review the list."),
        ("Write a code sample", "```rs\nfn main(){}\n```"),
    ] {
        assert_eq!(concern(goal, text), None, "{goal}");
    }
}

#[test]
fn local_review_preserves_quotes_and_language() {
    let goal = "Një njoftim për një panair.";
    let text = "Mirë se vini në panairin e «librit»!\n“Весна”";
    let proposal = prepare(goal, &[draft(text)], &[false]);
    let body: serde_json::Value =
        serde_json::from_str(proposal.extra.lines().last().unwrap()).unwrap();
    assert_eq!(body[0]["contribution"], text);
    assert!(proposal.note(goal, text, false).is_none());
    assert_eq!(
        concern(
            "Escribe una invitación para el sábado.",
            "La reunión será el viernes."
        ),
        Some(Concern::Schedule)
    );
}

#[test]
fn caution_never_echoes_an_untrusted_answer() {
    let review = prepare("Tell me what to do", &[], &[]);
    for sample in [
        "I have published private-snippet",
        "I saved the file private-snippet",
        "private-snippet [",
        "```rust\nprivate-snippet",
        "Dear [Name] private-snippet",
    ] {
        let caution = review.note("Tell me what to do", sample, false).unwrap();
        assert!(!caution.contains("private-snippet"));
        assert!(caution.len() < 240);
        assert!(review.note("Tell me what to do", sample, true).is_none());
    }
}
