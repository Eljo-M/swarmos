// SPDX-License-Identifier: MIT
//! Repair format labels in an unapproved model proposal only. The user's
//! explicit output and the assignment must independently identify the format.
use super::*;

#[derive(Clone, Copy, PartialEq, Eq)]
enum Format {
    Report,
    Checklist,
    Mail,
    Page,
}

impl Format {
    fn tool(self) -> &'static str {
        match self {
            Self::Report => "report",
            Self::Checklist => "checklist",
            Self::Mail => "mail",
            Self::Page => "page",
        }
    }

    fn noun(s: &str) -> Option<Self> {
        match s {
            "report" | "reports" | "rapport" | "informe" | "relatório" | "bericht" | "raport" => {
                Some(Self::Report)
            }
            "checklist" | "checklists" | "checkliste" => Some(Self::Checklist),
            "email" | "emails" | "eml" | "courriel" | "correo" => Some(Self::Mail),
            "page" | "webpage" | "webseite" | "página" | "faqe" => Some(Self::Page),
            _ => None,
        }
    }
}

// Small, deliberately incomplete phrase set. Unknown requests keep the
// model's proposal. An English noun embedded in an unfamiliar sentence
// never suffices to select a tool.
fn requested(text: &str) -> Vec<Format> {
    let mut result = Vec::new();
    if text.contains(['"', '`', '“', '”', '«', '»']) {
        return result;
    }
    let lower = text
        .to_lowercase()
        .replace('’', "'")
        .replace("e-mail", "email")
        .replace("check-list", "checklist")
        .replace("lista de verificación", "checklist")
        .replace("liste de contrôle", "checklist")
        .replace("listë kontrolli", "checklist");
    let words = lower.split(|c: char| !c.is_alphanumeric() && c != '\'');
    if words.filter(|w| !w.is_empty()).any(|w| {
        w.ends_with("n't")
            || matches!(
                w,
                "no" | "not"
                    | "never"
                    | "without"
                    | "avoid"
                    | "except"
                    | "skip"
                    | "exclude"
                    | "instead"
                    | "rather"
                    | "or"
                    | "either"
                    | "ne"
                    | "pas"
                    | "sans"
                    | "ou"
                    | "ni"
                    | "sin"
                    | "nunca"
                    | "o"
                    | "não"
                    | "nicht"
                    | "kein"
                    | "keine"
                    | "ohne"
                    | "oder"
                    | "mos"
                    | "pa"
                    | "ose"
            )
    }) {
        return result;
    }
    for sentence in lower.split(['.', ';', '!', '?', '\n']) {
        let mut list = false;
        let sentence = sentence.replace([',', ':'], " , ");
        let words: Vec<_> = sentence.split_whitespace().collect();
        for part in
            words.split(|s| matches!(*s, "," | "and" | "plus" | "et" | "y" | "und" | "dhe" | "&"))
        {
            let mut words = part.iter().copied().skip_while(|w| {
                matches!(
                    *w,
                    "please"
                        | "can"
                        | "could"
                        | "you"
                        | "i"
                        | "a"
                        | "an"
                        | "the"
                        | "un"
                        | "une"
                        | "una"
                        | "ein"
                        | "eine"
                        | "një"
                )
            });
            let Some(first) = words.next() else { continue };
            let action = matches!(
                first,
                "create"
                    | "write"
                    | "draft"
                    | "prepare"
                    | "produce"
                    | "generate"
                    | "build"
                    | "make"
                    | "need"
                    | "want"
                    | "crée"
                    | "rédige"
                    | "écris"
                    | "crea"
                    | "escribe"
                    | "redacta"
                    | "crie"
                    | "escreva"
                    | "erstelle"
                    | "schreibe"
                    | "krijo"
                    | "shkruaj"
            );
            let terms: Vec<_> = std::iter::once(first).chain(words).collect();
            let mut target = None;
            for (i, &word) in terms.iter().enumerate() {
                if matches!(
                    word,
                    "about"
                        | "from"
                        | "using"
                        | "based"
                        | "for"
                        | "of"
                        | "in"
                        | "on"
                        | "with"
                        | "containing"
                        | "regarding"
                        | "review"
                        | "read"
                        | "copy"
                        | "explain"
                        | "analyze"
                        | "discuss"
                        | "fix"
                        | "check"
                        | "inspect"
                        | "send"
                        | "publish"
                        | "delete"
                        | "update"
                        | "edit"
                        | "translate"
                        | "summarize"
                ) {
                    list = false;
                    break;
                }
                let Some(kind) = Format::noun(word) else {
                    continue;
                };
                if target.is_some() || i > 8 || (!action && !list && (i != 0 || terms.len() != 1)) {
                    target = None;
                    break;
                }
                let next = terms.get(i + 1).copied().unwrap_or_default();
                if matches!(
                    next,
                    "address"
                        | "addresses"
                        | "template"
                        | "format"
                        | "examples"
                        | "settings"
                        | "account"
                        | "number"
                        | "policy"
                        | "link"
                        | "server"
                        | "client"
                ) || (kind == Format::Page
                    && i > 0
                    && matches!(terms[i - 1], "one" | "two" | "single"))
                {
                    target = None;
                    break;
                }
                target = Some(kind);
            }
            if let Some(kind) = target {
                list = true;
                if !result.contains(&kind) {
                    result.push(kind)
                }
            }
        }
    }
    result
}

pub(super) fn reconcile(goal: &str, jobs: &mut [Lane]) -> Result<Option<String>> {
    validate_goal(goal)?;
    validate_jobs(jobs)?;
    let wanted = requested(goal);
    if wanted.is_empty() {
        return Ok(None);
    }
    let mut proposed = jobs.to_vec();
    let mut fixes = Vec::new();
    for (i, lane) in proposed.iter_mut().enumerate() {
        if !lane.inference() {
            continue;
        }
        // A small model can combine the contradictory verbs "send" and
        // "unsent". Only rephrase that precise case for an explicit draft.
        let draft = lane.task.to_lowercase().starts_with("send an unsent ")
            && goal
                .split(|c: char| !c.is_alphanumeric())
                .any(|w| w.eq_ignore_ascii_case("unsent"));
        let task = if draft {
            format!("Draft {}", &lane.task[5..])
        } else {
            lane.task.clone()
        };
        let mut formats = requested(&task);
        // Models often copy a noun phrase from the requested list verbatim.
        // Anchor both ends so "email" cannot match "emailing".
        if formats.is_empty() && task.split_whitespace().count() <= 6 {
            let phrase = task.to_lowercase();
            let lower = goal.to_lowercase();
            if lower.match_indices(&phrase).any(|(at, _)| {
                let right = &lower[at + phrase.len()..];
                let lead = lower[..at].split_whitespace().next_back();
                matches!(
                    lead,
                    Some("a" | "an" | "the" | "un" | "une" | "una" | "ein" | "eine" | "një")
                ) && lower[..at].ends_with(char::is_whitespace)
                    && !right.starts_with(char::is_alphanumeric)
            }) {
                formats = requested(&format!("Create {task}"));
            }
        }
        let [kind] = formats.as_slice() else {
            continue;
        };
        if !wanted.contains(kind) || (draft && *kind != Format::Mail) {
            continue;
        }
        if kind.tool() == lane.tool && !draft {
            continue;
        }
        lane.tool = kind.tool().to_string();
        lane.task = task;
        fixes.push(format!(
            "{} · {}",
            i + 1,
            match kind {
                Format::Report => "report",
                Format::Page => "offline page",
                Format::Checklist => "checklist",
                Format::Mail => "unsent email",
            }
        ));
    }
    if fixes.is_empty() {
        return Ok(None);
    }
    validate_jobs(&proposed)?;
    jobs.clone_from_slice(&proposed);
    Ok(Some(format!(
        "Matched the requested outputs for tasks {}. Review before approving.",
        fixes.join(", ")
    )))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lane(tool: &str, task: &str) -> Lane {
        Lane {
            role: "Organizer".into(),
            task: task.into(),
            tool: tool.into(),
            after: None,
        }
    }

    #[test]
    fn fixes_distinct_outputs_without_changing_assignments_or_dependencies() {
        let goal="Prepare a volunteer litter cleanup at Riverside Park on Sunday at 10 AM. Create a short public announcement page, an organizer checklist, and an unsent invitation email asking volunteers to bring gloves.";
        let mut jobs = [
            lane("mail", "Create a short public announcement page"),
            lane("mail", "Create an organizer checklist"),
            lane("mail", "Send an unsent invitation email"),
        ];
        jobs[2].after = Some(0);
        let note = reconcile(goal, &mut jobs).unwrap().unwrap();
        assert_eq!(
            jobs.each_ref().map(|j| j.tool.as_str()),
            ["page", "checklist", "mail"]
        );
        assert_eq!(jobs[2].task, "Draft an unsent invitation email");
        assert_eq!(jobs[2].after, Some(0));
        assert!(jobs.iter().all(|j| j.role == "Organizer"));
        assert!(note.contains("unsent") && !note.contains("Riverside"));
        assert_eq!(reconcile(goal, &mut jobs).unwrap(), None);
    }

    #[test]
    fn each_result_requires_a_specific_request_and_assignment() {
        for (goal, task) in [
            ("Plan the week", "Write a report"),
            ("Create a checklist", "Write a report"),
            ("Write a report", "Think about the findings"),
            (
                "Write a report and a checklist",
                "Write a report and a checklist",
            ),
            ("Write a report or a checklist", "Write a report"),
            ("Don't create a report", "Create a report"),
            ("Write a report", "Do not draft a report"),
            ("Write a report, not an email", "Write a report"),
            ("Create a checklist without a report", "Create a report"),
            (
                "Read the report and summarize its structure",
                "Write a report",
            ),
            ("Create a summary of an existing report", "Write a report"),
            ("Create an email address", "Draft an email"),
            ("Write an email", "Send an email"),
            ("Publish this page", "Publish this page"),
            ("Create an HTML page", "Deploy this site"),
            ("Create a report", "Create a reported issue"),
            ("Write an e-mail", "Write an emailing service"),
            ("Create a report", "Create a report template"),
            ("Translate 'create a report'", "Create a report"),
            ("Create \"a report\"", "Create a report"),
            ("Расскажи про email", "Create an email"),
            ("No escribas un informe", "Escribe un informe"),
            ("Ne rédige pas de rapport", "Rédige un rapport"),
            ("Mos krijo një faqe", "Krijo një faqe"),
        ] {
            let mut jobs = [lane("checklist", task)];
            let original = jobs.clone();
            assert_eq!(reconcile(goal, &mut jobs).unwrap(), None, "{goal} / {task}");
            assert_eq!(jobs, original);
        }
    }

    #[test]
    fn matches_plain_format_words_in_supported_phrases() {
        for (goal, task, wanted) in [
            (
                "Create a report and an organizer checklist",
                "Organizer checklist",
                "checklist",
            ),
            ("Please draft an e-mail", "Draft an email", "mail"),
            ("Create a web page", "Create a page", "page"),
            ("Rédige un rapport", "Rédige un rapport", "report"),
            (
                "Crea una lista de verificación",
                "Crea una lista de verificación",
                "checklist",
            ),
            ("Erstelle eine Webseite", "Erstelle eine Webseite", "page"),
            ("Krijo një raport", "Shkruaj një raport", "report"),
        ] {
            let mut jobs = [lane(if wanted == "mail" { "report" } else { "mail" }, task)];
            assert!(reconcile(goal, &mut jobs).unwrap().is_some(), "{goal}");
            assert_eq!(jobs[0].tool, wanted);
            assert_eq!(jobs[0].task, task);
        }
    }

    #[test]
    fn fixed_operations_and_unavailable_tools_never_gain_authority() {
        let goal = "Create a report";
        for tool in ["inspect", "edit", "table"] {
            let mut jobs = [lane(tool, goal)];
            assert_eq!(reconcile(goal, &mut jobs).unwrap(), None);
            assert_eq!(jobs[0].tool, tool);
        }
        let mut bad = [lane("send", goal)];
        assert!(reconcile(goal, &mut bad).is_err());
        assert_eq!(bad[0].tool, "send");
    }

    #[test]
    fn a_collision_rolls_back_the_entire_proposal() {
        let mut jobs = [
            lane("page", "Write a report"),
            lane("mail", "Write a report"),
        ];
        let saved = jobs.clone();
        assert!(reconcile("Write a report", &mut jobs).is_err());
        assert_eq!(saved, jobs);
    }
}
