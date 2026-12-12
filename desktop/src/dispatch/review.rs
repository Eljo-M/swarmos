// SPDX-License-Identifier: MIT
//! A local editorial lint pass. This is deliberately outside the execution
//! receipt. A clean pass is never evidence that a statement is true.
mod constraints;
use super::Lane;
use std::collections::BTreeSet;

fn words(input: &str) -> Vec<&str> {
    input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect()
}
fn links(s: &str) -> BTreeSet<&str> {
    s.split_whitespace()
        .map(|s| s.trim_matches(['(', ')', '[', ']', '<', '>', ',', '.', '!', '"', ':', '*']))
        .filter(|s| s.contains('@') || s.contains("://") || s.starts_with("www."))
        .collect()
}

// Only infer an audience from a direct qualifier. Merely mentioning attendees
// elsewhere in a project does not make a checklist theirs. Ambiguity is left
// to the operator and never changes any approved title, file or permission.
pub(super) fn checklist_audience(text: &str) -> Option<&'static str> {
    fn role(word: &str) -> Option<&'static str> {
        match word.trim_end_matches('s') {
            "organizer" | "organiser" | "host" | "coordinator" => Some("organizers"),
            "guest" | "attendee" | "participant" | "visitor" => Some("participants"),
            _ => None,
        }
    }
    let lower = text.to_lowercase();
    let mut found = None;
    for phrase in lower.split(['.', ',', ';', '\n', ':']) {
        let tokens = words(phrase);
        for (i, token) in tokens.iter().enumerate() {
            if *token != "checklist" {
                continue;
            }
            let prior = tokens[..i]
                .iter()
                .rev()
                .find(|w| **w != "s")
                .and_then(|w| role(w));
            let next = match &tokens[i + 1..] {
                ["for", "the", who, ..] | ["for", who, ..] => role(who),
                _ => None,
            };
            for candidate in [prior, next].into_iter().flatten() {
                if found.is_some_and(|old| old != candidate) {
                    return None;
                }
                found = Some(candidate);
            }
        }
    }
    found
}
pub(super) fn audience_mismatch(brief: &str, title: &str) -> bool {
    matches!((checklist_audience(brief),checklist_audience(title)),(Some(a),Some(b)) if a!=b)
}

// High-confidence English limits only. Counting whitespace-delimited words
// avoids splitting contractions. These are warnings, never execution gates.
fn exceeds_limit(request: &str, body: &str) -> bool {
    let tokens = words(request);
    let n = body
        .split_whitespace()
        .filter(|s| s.chars().any(char::is_alphanumeric))
        .count();
    tokens.windows(2).enumerate().any(|(i, pair)| {
        let Ok(limit) = pair[0].parse::<usize>() else {
            return false;
        };
        if pair[1] != "words" || limit == 0 {
            return false;
        }
        let prefix = &tokens[..i];
        if prefix.ends_with(&["under"]) || prefix.ends_with(&["fewer", "than"]) {
            return n >= limit;
        }
        if prefix.ends_with(&["exactly"]) {
            return n != limit;
        }
        n > limit
            && (prefix.ends_with(&["at", "most"])
                || prefix.ends_with(&["no", "more", "than"])
                || prefix.ends_with(&["maximum", "of"])
                || prefix.ends_with(&["up", "to"])
                || matches!(
                    &tokens[i + 2..],
                    ["maximum" | "max", ..] | ["or", "fewer" | "less", ..]
                ))
    })
}

// A secondary check for a small writer that answered every request in a
// multi-document brief. Do not infer a second deliverable from prose alone.
fn mixed_outputs(tool: &str, brief: &str, body: &str) -> bool {
    let requested = words(brief);
    let mail = requested.iter().any(|w| matches!(*w, "email" | "mail"));
    let list = requested.contains(&"checklist");
    let page = requested
        .iter()
        .any(|w| matches!(*w, "page" | "webpage" | "announcement"));
    let mut email_header = false;
    let mut checklist_heading = false;
    let mut other_document_tasks = 0;
    for line in body.lines() {
        let line = line.trim_matches([' ', '\t', '#', '*', '_', ':']);
        let tokens = words(line);
        email_header |= line.starts_with("subject:") && tokens.len() > 1;
        checklist_heading |= tokens.len() <= 5
            && tokens.last() == Some(&"checklist")
            && !line.starts_with(['-', '['])
            && !line.ends_with('.');
        if matches!(
            tokens.first(),
            Some(&("draft" | "write" | "prepare" | "create" | "compose" | "generate"))
        ) && tokens.iter().take(8).any(|w| {
            matches!(*w, "mail" | "email") && mail
                || matches!(*w, "announcement" | "webpage" | "page") && page
        }) {
            other_document_tasks += 1;
        }
    }
    match tool {
        "page" | "report" => mail && email_header || list && checklist_heading,
        "mail" => list && checklist_heading,
        "checklist" => mail && email_header || other_document_tasks >= 2,
        _ => false,
    }
}

#[cfg(test)]
fn scan(brief: &str, tool: &str, draft: &str) -> Vec<&'static str> {
    scan_lane(brief, tool, draft, &[])
}

pub(super) fn scan_lane(brief: &str, tool: &str, draft: &str, jobs: &[Lane]) -> Vec<&'static str> {
    let mut flags = Vec::new();
    let brief = brief.to_lowercase();
    let draft = draft.to_lowercase();
    let before = words(&brief);
    let after = words(&draft);
    let revision = brief
        .rsplit_once("\n\nrevision feedback:\n")
        .map(|(_, s)| s);
    let body = if tool == "mail" && draft.starts_with("subject: ")
        || tool == "checklist" && draft.starts_with("# ")
    {
        draft
            .split_once('\n')
            .map_or(draft.as_str(), |(_, s)| s.trim())
    } else if tool == "page" {
        draft
            .split_once("\n\n")
            .map_or(draft.as_str(), |(_, s)| s.trim())
    } else {
        &draft
    };
    if mixed_outputs(tool, &brief, body) {
        flags.push(
            "This draft may include other assignments. Check for extra sections or writing tasks.",
        );
    }
    if [
        "took place",
        "was held",
        "were held",
        "successfully completed",
        "was completed",
        "has concluded",
        "went ahead",
        "was attended",
        "went as planned",
        "went according to plan",
        "took part",
    ]
    .iter()
    .any(|phrase| body.contains(phrase) && !brief.contains(phrase))
    {
        flags
            .push("Check that the event or task actually happened. The brief may describe a plan.");
    }
    if tool == "checklist" {
        let intent = revision
            .filter(|s| checklist_audience(s).is_some())
            .unwrap_or(&brief);
        if audience_mismatch(intent, draft.lines().next().unwrap_or_default()) {
            flags.push("Check who the checklist is for. The title names a different audience.");
        }
    }
    let scope = constraints::scope(&brief, tool, jobs);
    if scope
        .instructions
        .iter()
        .any(|request| exceeds_limit(request, body))
    {
        flags.push("Check the body against the requested word limit.");
    }
    if constraints::missing_text(&scope, &draft) {
        flags.push("Check for missing wording explicitly requested in the brief.");
    }
    if constraints::missing_field(&scope, &draft) {
        flags.push("A requested time, contact address or link may be missing. Check the brief.");
    }
    if let Some(request) = revision {
        for pattern in [
            "start with \"",
            "begin with \"",
            "open with \"",
            "start with “",
            "begin with “",
            "open with “",
        ] {
            if let Some((_, tail)) = request.split_once(pattern) {
                let end = if pattern.ends_with('“') { '”' } else { '"' };
                if let Some((opening, _)) = tail.split_once(end) {
                    if !opening.is_empty() && !body.starts_with(opening) {
                        flags.push("Check the opening against your requested wording.");
                        break;
                    }
                }
            }
        }
    }
    if constraints::numbers_changed(&scope.reference, &draft) {
        flags.push("Check numbers, signs, units, dimensions and times against the brief.");
    }
    let calendar = [
        "sunday",
        "monday",
        "tuesday",
        "wednesday",
        "thursday",
        "friday",
        "saturday",
        "january",
        "february",
        "march",
        "april",
        "june",
        "july",
        "august",
        "september",
        "october",
        "november",
        "december",
        "tomorrow",
        "today",
        "yesterday",
        "tonight",
    ];
    if calendar
        .iter()
        .any(|day| after.contains(day) && !before.contains(day))
    {
        flags.push("Check the added date or day.");
    }
    if !links(&draft).is_subset(&links(&brief)) {
        flags.push("Confirm new addresses or links before sharing.");
    }
    if draft.split('[').skip(1).any(|s| {
        s.split_once(']').is_some_and(|(a, _)| {
            a.trim().chars().count() > 1
                && a.chars().count() <= 80
                && !brief.contains(&format!("[{a}]"))
        })
    }) || [
        "<your ",
        "{name}",
        "insert name",
        "your name here",
        "tbd",
        "xxx-",
    ]
    .iter()
    .any(|v| draft.contains(v) && !brief.contains(v))
    {
        flags.push("Replace any placeholders before sharing.");
    }
    if [
        "main entrance",
        "meet at the",
        "meeting point",
        "parking lot",
        "registration desk",
        "room number",
        "designated ",
        "assigned seating",
        "your seat",
        "posted at",
        "posted rules",
        "will be provided",
        "will provide",
        "will supply",
        "will receive",
        "provided on site",
        "free of charge",
        "guaranteed",
        "we promise",
        "you can expect",
    ]
    .iter()
    .any(|v| draft.contains(v) && !brief.contains(v))
    {
        flags.push("Confirm any new meeting details or commitments.");
    }
    if ["required", "mandatory", "compulsory", "must", "obligatory"]
        .iter()
        .any(|v| after.contains(v) && !before.contains(v))
    {
        flags.push("Check whether the brief really requires this action.");
    }
    if draft.contains("unsent") && draft.lines().skip(1).any(|line| line.contains("unsent"))
        || [
            "create a ",
            "write a ",
            "draft a ",
            "generate a ",
            "prepare a ",
            "compose a ",
        ]
        .iter()
        .any(|intro| draft.trim_start_matches(['#', ' ']).starts_with(intro) && tool != "checklist")
    {
        flags.push("The draft may repeat instructions. Check the title and reader-facing text.");
    }
    if [
        "i have sent",
        "we have sent",
        "i have created",
        "i've sent",
        "i’ve sent",
        "we've sent",
        "i have attached",
        "we have attached",
        "i've attached",
        "i’ve attached",
        "attached is",
        "i scheduled",
        "i have scheduled",
    ]
    .iter()
    .any(|v| draft.contains(v) && !brief.contains(v))
    {
        flags.push("Confirm any claims about actions or attachments.");
    }
    if tool == "checklist"
        && (draft.contains("[x]") && !brief.contains("[x]")
            || draft.lines().skip(1).any(|line| {
                let action = words(line);
                action.first().is_some_and(|v| {
                    matches!(*v, "write" | "draft" | "create" | "make" | "prepare")
                }) && action.iter().take(6).any(|v| *v == "checklist")
            }))
    {
        flags.push("Review completed items and steps that repeat the brief.");
    }
    flags
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn flag_unconfirmed_completion_and_extra_report_sections() {
        let brief = "A workshop is planned for Thursday. Write a report and a checklist.";
        let flags = scan(
            brief,
            "report",
            "# Workshop\n\nIt took place.\n## Setup checklist\n- Register",
        );
        assert!(flags.iter().any(|s| s.contains("actually happened")));
        assert!(flags.iter().any(|s| s.contains("other assignments")));
        let notes = scan(
            "The workshop took place on Thursday.",
            "report",
            "# Workshop\n\nIt took place on Thursday.",
        );
        assert!(!notes.iter().any(|s| s.contains("actually happened")));
    }
    #[test]
    fn editorial_spill_requires_structured_signals_from_requested_outputs() {
        let brief = "Write an announcement page, host checklist and email.";
        let flag = |tool, draft| {
            scan(brief, tool, draft)
                .iter()
                .any(|note| note.contains("other assignments"))
        };
        assert!(flag(
            "page",
            "Workshop\n\nJoin us!\n**Host checklist**\n- Arrive early."
        ));
        assert!(flag(
            "page",
            "Workshop\n\nJoin us!\nSubject: Workshop invitation\nDear guest,"
        ));
        assert!(flag(
            "checklist",
            "# Host checklist\n- [ ] Write the announcement.\n- [ ] Draft an invitation email."
        ));
        assert!(!flag(
            "page",
            "Workshop\n\nBring a checklist. Check your email."
        ));
        assert!(!flag(
            "mail",
            "Subject: Workshop invitation\n\nBring your printed checklist."
        ));
        assert!(!flag(
            "checklist",
            "# Host checklist\n- [ ] Write down the agenda.\n- [ ] Check for email."
        ));
        assert!(!mixed_outputs(
            "page",
            "Explain message fields.",
            "subject: example"
        ));
    }
    #[test]
    fn checklist_flags_wrong_reader_and_unsupplied_arrangements() {
        let goal = "Invite participants to a community event. Prepare an organizer checklist.";
        let flags=scan(goal,"checklist","# Event attendee checklist\n- [ ] Find the designated area.\n- [ ] Read the rules posted at the entrance.");
        assert_eq!(flags.len(), 2);
        assert!(flags.iter().any(|s| s.contains("audience")));
        assert!(scan(
            goal,
            "checklist",
            "# Event checklist for the hosts\n- [ ] Welcome participants."
        )
        .is_empty());
        assert_eq!(
            checklist_audience("Send guests an invitation and a checklist."),
            None
        );
        assert_eq!(
            checklist_audience("Guest checklist and coordinator checklist."),
            None
        );
        assert_eq!(
            checklist_audience("An organiser’s checklist"),
            Some("organizers")
        );
        assert_eq!(
            checklist_audience("A checklist for visitors"),
            Some("participants")
        );
    }
    #[test]
    fn revision_limits_apply_to_message_body_and_use_latest_feedback() {
        let goal =
            "Write an invitation.\n\nRevision feedback:\nUse at most 3 words. Open with “Welcome”.";
        assert!(scan(
            goal,
            "mail",
            "Subject: An invitation to everybody\n\nWelcome to town!"
        )
        .is_empty());
        assert_eq!(
            scan(
                goal,
                "mail",
                "Subject: An invitation to everybody\n\nPlease join us here."
            )
            .len(),
            2
        );
        assert!(exceeds_limit("under 3 words", "a b c"));
        assert!(exceeds_limit("exactly 4 words", "a b c"));
        assert!(!exceeds_limit("no more than 3 words", "a b c"));
        assert!(!exceeds_limit("at least 2 words", "a b c"));
        let latest = format!("{goal}\n\nRevision feedback:\nUse 12 words or fewer.");
        assert!(scan(
            &latest,
            "mail",
            "Subject: Invitation\n\nPlease join us here."
        )
        .is_empty());
    }
    #[test]
    fn differences_are_warnings_not_proof() {
        let goal = "Meet Sunday at 10 AM at Riverside Park. Bring gloves.";
        assert!(scan(
            goal,
            "mail",
            "Please bring gloves to Riverside Park at 10 AM on Sunday."
        )
        .is_empty());
        let flags=scan(goal,"page","Meet at the main entrance at 9:45 on Saturday. Water will be provided. Email [name@example.com].");
        assert_eq!(flags.len(), 5);
        assert_eq!(scan(goal, "mail", "I've attached the agenda.").len(), 1);
        assert_eq!(scan(goal, "checklist", "- [x] Send invitations").len(), 1);
        assert_eq!(
            scan(
                goal,
                "mail",
                "Your participation is required. You must join."
            )
            .len(),
            1
        );
        assert_eq!(
            scan(goal, "page", "Cleanup\nPlease send an unsent draft.").len(),
            1
        );
        assert!(scan("A helmet is required.", "page", "A helmet is required.").is_empty());
    }
    #[test]
    fn ignore_numbered_lists_and_supplied_literals() {
        let goal = "Send the schedule to example@example.org. Price is $3.50 at 10:15.";
        assert!(scan(
            goal,
            "checklist",
            "1. Check $3.50.\n2) Confirm 10:15 with example@example.org."
        )
        .is_empty());
        assert_eq!(scan(goal, "page", "The price is $3.51.").len(), 1);
        assert_eq!(scan(goal, "mail", "Meet at 10:50.").len(), 1);
        assert!(scan("清单", "checklist", "- [ ] 准备纸张").is_empty());
    }
}
