// SPDX-License-Identifier: MIT
//! A local editorial lint pass. This is deliberately outside the execution
//! receipt. A clean pass is never evidence that a statement is true.
use std::collections::BTreeSet;

fn words(input: &str) -> Vec<&str> {
    input
        .split(|c: char| !c.is_alphanumeric())
        .filter(|s| !s.is_empty())
        .collect()
}
fn numbers(text: &str) -> BTreeSet<&str> {
    // Compare numeric runs, including clock values and units, without counting
    // leading list numbering or Markdown level markers.
    text.lines()
        .map(|line| {
            let line = line.trim_start();
            let n = line.trim_start_matches(|c: char| c.is_ascii_digit());
            if n.len() < line.len() && (n.starts_with(". ") || n.starts_with(") ")) {
                &n[2..]
            } else {
                line
            }
        })
        .flat_map(|s| s.split(|c: char| !c.is_ascii_digit() && c != ':' && c != '.'))
        .map(|s| s.trim_matches([':', '.']))
        .filter(|s| !s.is_empty())
        .collect()
}
fn links(s: &str) -> BTreeSet<&str> {
    s.split_whitespace()
        .map(|s| s.trim_matches(['(', ')', '[', ']', '<', '>', ',', '.', '!', '"', ':', '*']))
        .filter(|s| s.contains('@') || s.contains("://") || s.starts_with("www."))
        .collect()
}

pub(super) fn scan(brief: &str, tool: &str, draft: &str) -> Vec<&'static str> {
    let mut flags = Vec::new();
    let brief = brief.to_lowercase();
    let draft = draft.to_lowercase();
    let before = words(&brief);
    let after = words(&draft);
    if !numbers(&draft).is_subset(&numbers(&brief)) {
        flags.push("Check numbers and times that differ from the brief.");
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
        "noon",
        "midnight",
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
