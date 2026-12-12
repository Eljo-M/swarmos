// SPDX-License-Identifier: MIT
//! Compare only assertions with an explicit surface form. Never rewrite a
//! document, evaluate expressions or infer intent from generated content.
mod values;
use super::words;
use crate::dispatch::Lane;
use std::collections::BTreeSet;

fn document(word: &str) -> Option<&'static str> {
    match word {
        "email" | "mail" => Some("mail"),
        "checklist" => Some("checklist"),
        "page" | "webpage" => Some("page"),
        "report" => Some("report"),
        _ => None,
    }
}

pub(super) struct Scope {
    pub reference: String,
    pub instructions: Vec<String>,
}

// A clause explicitly naming only another requested format cannot supply a
// measurement for this one. Ambiguous clauses remain available as context,
// but impose no omission checks. Repeated same-format jobs have no reliable
// English selector, so keep those comparisons conservative too.
pub(super) fn scope(brief: &str, tool: &str, jobs: &[Lane]) -> Scope {
    let active: Vec<_> = jobs
        .iter()
        .filter(|j| j.inference())
        .map(|j| j.tool.as_str())
        .collect();
    let single = active.len() <= 1;
    let unique = single || active.iter().filter(|&&v| v == tool).count() == 1;
    let mut reference = String::new();
    let mut instructions = Vec::new();
    let latest = brief
        .rsplit_once("\n\nrevision feedback:\n")
        .map(|(_, s)| s);
    for section in brief.split(['\n', ';']) {
        for line in section.split(". ") {
            let line = line.trim();
            if line.is_empty() {
                continue;
            }
            let tokens = words(line);
            let kinds: BTreeSet<_> = tokens
                .iter()
                .filter_map(|w| document(w))
                .filter(|d| active.contains(d))
                .collect();
            let named = kinds.contains(tool);
            let universal = tokens.windows(2).any(|pair| {
                matches!(
                    pair,
                    [
                        "each" | "both" | "all" | "every",
                        "document" | "documents" | "output" | "outputs" | "draft" | "drafts"
                    ]
                )
            });
            if !single && !universal && !kinds.is_empty() && !named {
                continue;
            }
            reference.push_str(line);
            reference.push('\n');
            if latest.is_none() && unique && (single || universal || (named && kinds.len() == 1)) {
                instructions.push(line.to_owned());
            }
        }
    }
    // Only the last revision can impose new editorial requirements.
    if let Some(revision) = latest {
        if unique {
            instructions.push(revision.to_owned());
        }
    }
    Scope {
        reference,
        instructions,
    }
}

pub(super) fn numbers_changed(allowed: &str, draft: &str) -> bool {
    values::changed(allowed, draft)
}

fn exact_phrase(line: &str) -> Option<&str> {
    let w = words(line);
    if w.iter().any(|s| {
        matches!(
            *s,
            "not"
                | "never"
                | "without"
                | "avoid"
                | "except"
                | "omit"
                | "optional"
                | "if"
                | "unless"
                | "either"
                | "or"
                | "example"
                | "don"
                | "shouldn"
                | "mustn"
        )
    }) {
        return None;
    }
    for marker in [
        "must include",
        "must contain",
        "include the exact phrase",
        "include the exact text",
        "include verbatim",
        "must say",
    ] {
        if let Some((prior, tail)) = line.split_once(marker) {
            if !prior.is_empty() && !prior.ends_with([' ', ':']) {
                continue;
            }
            let tail = tail.trim_start_matches([' ', ':']);
            let (phrase, suffix) = if let Some(s) = tail.strip_prefix('"') {
                s.split_once('"')?
            } else {
                tail.strip_prefix('“')?.split_once('”')?
            };
            if !suffix.trim_matches([' ', '.', '!']).is_empty() {
                continue;
            }
            if (2..=150).contains(&phrase.chars().count())
                && phrase.chars().any(char::is_alphabetic)
            {
                return Some(phrase);
            }
        }
    }
    None
}

fn plain(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

pub(super) fn missing_text(scope: &Scope, draft: &str) -> bool {
    let text = plain(draft);
    scope
        .instructions
        .iter()
        .filter_map(|s| exact_phrase(s))
        .any(|fragment| !text.contains(&plain(fragment)))
}

pub(super) fn missing_field(scope: &Scope, draft: &str) -> bool {
    // Require a direct demand and a single concrete value already supplied
    // by the operator. An altered but present value is a separate warning.
    scope.instructions.iter().any(|line| {
        let tokens = words(line);
        if tokens.iter().any(|w| {
            matches!(
                *w,
                "not"
                    | "never"
                    | "except"
                    | "omit"
                    | "example"
                    | "avoid"
                    | "unless"
                    | "if"
                    | "either"
                    | "or"
                    | "optional"
                    | "without"
                    | "don"
                    | "mustn"
            )
        }) {
            return false;
        }
        let Some(i) = tokens
            .windows(2)
            .position(|s| matches!(s, ["must", "include" | "contain"]))
        else {
            return false;
        };
        let field = tokens[i + 2..]
            .strip_prefix(&["the"])
            .unwrap_or(&tokens[i + 2..]);
        match field {
            ["start", "time"] | ["meeting", "time"] | ["event", "time"] | ["time"] => {
                values::one_clear_time(&scope.reference, draft)
            }
            ["contact", "email"] | ["email", "address"] | ["contact", "email", "address"] => {
                super::links(&scope.reference)
                    .iter()
                    .filter(|s| s.contains('@') && s.contains('.') && !s.contains("://"))
                    .count()
                    == 1
                    && !draft.contains('@')
            }
            ["link"] | ["url"] | ["registration", "link"] => {
                super::links(&scope.reference)
                    .iter()
                    .filter(|s| s.starts_with("https://") || s.starts_with("http://"))
                    .count()
                    == 1
                    && super::links(draft).is_empty()
            }
            _ => false,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    fn lane(tool: &str) -> Lane {
        Lane {
            role: "Writer".into(),
            task: "Title".into(),
            tool: tool.into(),
            after: None,
        }
    }
    #[test]
    fn quoted_requirements_are_explicit_scoped_and_conservative() {
        let jobs = [lane("mail"), lane("page")];
        let request="the page must include “doors open”. the email must say \"welcome back\". each document must contain \"free entry\".";
        let s = scope(request, "mail", &jobs);
        assert!(!missing_text(&s, "welcome\nback. free entry"));
        assert!(missing_text(&s, "free entry"));
        assert!(missing_text(&s, "welcome back"));
        assert!(!missing_text(
            &scope(request, "mail", &[lane("mail"), lane("mail")]),
            ""
        ));
        for brief in [
            "must not include \"hello\"",
            "must include \"here\" or \"there\"",
            "include an example",
            "must include \"here\" if possible",
            "never say \"hello\"",
            "include \"here\"",
        ] {
            assert!(
                !missing_text(&scope(brief, "mail", &[]), "alternate phrasing"),
                "{brief}"
            );
        }
    }
    #[test]
    fn concrete_required_fields_need_known_values_and_a_direct_request() {
        let check = |goal, draft| missing_field(&scope(goal, "mail", &[]), draft);
        assert!(check(
            "the event starts at 10 am. must include the start time.",
            "welcome"
        ));
        assert!(!check(
            "the event starts at 10 am. must include the start time.",
            "ten in the morning"
        ));
        assert!(!check(
            "choose 10 am or 11 am. must include the start time.",
            "welcome"
        ));
        assert!(!check("must include the start time.", "welcome"));
        assert!(!check(
            "starts at noon. include the start time if known.",
            "welcome"
        ));
        assert!(check(
            "contact editor@example.org. must include the contact email.",
            "hello"
        ));
        assert!(!check(
            "contact editor@example.org. must include the contact email.",
            "editor@example.org"
        ));
        assert!(check(
            "register at https://example.org. must include the registration link.",
            "hello"
        ));
        assert!(!check(
            "register at https://example.org. must not include the registration link.",
            "hello"
        ));
    }
    #[test]
    fn unrelated_sibling_cannot_mask_a_conflicting_value() {
        let jobs = [lane("mail"), lane("page")];
        let s = scope("meeting at 9 am. email: 5 kg; page: 8 kg.", "mail", &jobs);
        assert!(numbers_changed(&s.reference, "8 kg"));
        assert!(!numbers_changed(&s.reference, "09:00 and 5000 g"));
        let s = scope(
            "both documents must contain \"entry\". the email and page start at 1 pm.",
            "mail",
            &jobs,
        );
        assert!(!numbers_changed(&s.reference, "13:00"));
        assert!(missing_text(&s, "13:00"));
    }
}
