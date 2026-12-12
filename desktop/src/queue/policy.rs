// SPDX-License-Identifier: MIT
//! Resolve proposed labels only within the associated operator text. Missing
//! or unsafe arguments stay empty. No path, executable or server ID is bound.
use super::*;

fn fragment(s: &str, candidate: &str) -> String {
    let needle = candidate.trim();
    if needle.is_empty() {
        return String::new();
    }
    // ASCII folding keeps byte offsets stable for Unicode literals.
    let Some(i) = s.to_ascii_lowercase().find(&needle.to_ascii_lowercase()) else {
        return String::new();
    };
    s[i..i + needle.len()].to_owned()
}
fn quantity(words: &[&str]) -> Option<usize> {
    let numerals = [
        "zero", "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten",
        "eleven", "twelve",
    ];
    let counts = words
        .iter()
        .filter_map(|s| {
            s.parse::<usize>()
                .ok()
                .or_else(|| numerals.iter().position(|n| n == s))
        })
        .collect::<Vec<_>>();
    (counts.len() == 1).then(|| counts[0])
}
fn public(term: &str) -> bool {
    !term.is_empty()
        && term
            .chars()
            .all(|c| c.is_alphanumeric() || " -'’".contains(c))
        && !term
            .split(|c: char| !c.is_ascii_digit())
            .any(|s| s.len() > 5)
}
fn formula(s: &str) -> bool {
    let mut parts = s.split(['+', '-', '*', '×', '−']);
    let operand = |v: &str| {
        let v = v.trim();
        (1..=6).contains(&v.len()) && v.bytes().all(|c| c.is_ascii_digit())
    };
    parts.next().is_some_and(operand) && parts.next().is_some_and(operand) && parts.next().is_none()
}
fn typed(s: &str) -> Option<String> {
    // Preserve capitalization, Unicode and internal spacing from the user's
    // exact span. The verb can occur before or after the application name.
    let lower = format!(" {}", s.to_ascii_lowercase());
    let marker = [
        " type ", " write ", " add ", " enter ", " type: ", " write: ", " enter: ",
    ]
    .iter()
    .filter_map(|m| lower.find(m).map(|i| (i, m.len())))
    .min_by_key(|e| e.0)?;
    let offset = marker.0 + marker.1 - 1;
    let mut value = s[offset..].trim();
    if !lower[..marker.0].contains("notepad") {
        let folded = value.to_ascii_lowercase();
        let prefix = [
            "in notepad",
            "into notepad",
            "to notepad",
            "in windows notepad",
            "into windows notepad",
            "in microsoft notepad",
        ];
        if let Some(suffix) = prefix
            .iter()
            .find(|term| folded.ends_with(&format!(" {term}")))
        {
            value = value[..value.len() - suffix.len()].trim_end();
        } else if let Some(head) = prefix.iter().find(|term| {
            folded
                .strip_prefix(**term)
                .is_some_and(|tail| tail.starts_with([' ', ':', ',', '-']))
        }) {
            value = value[head.len()..].trim_start_matches([' ', ':', ',', '-']);
        } else {
            return None;
        }
    }
    for (a, b) in [('"', '"'), ('“', '”'), ('‘', '’'), ('\'', '\'')] {
        if let Some(text) = value
            .strip_prefix(a)
            .and_then(|s| s.trim_end_matches(['.', '!', '?']).strip_suffix(b))
        {
            return Some(text.to_owned());
        }
    }
    Some(value.into())
}
pub(super) fn bind(part: &clauses::Part<'_>, p: Pick, after: Option<usize>) -> Job {
    let task = part.text;
    let t = task.to_ascii_lowercase();
    let words = t
        .split(|c: char| !c.is_alphanumeric())
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>();
    let has = |terms: &[&str]| words.iter().any(|v| terms.contains(v));
    let starts = |verbs: &[&str]| words.first().is_some_and(|w| verbs.contains(w));
    let mut tool = p.tool.as_str();
    let mut subject = fragment(task, &p.subject);
    let mut count = 1;
    let opens = starts(&["open", "launch", "start", "run"]);
    let control = has(&[
        "change", "edit", "click", "inspect", "toggle", "select", "press", "set", "switch",
        "enable", "disable", "choose", "check",
    ]);
    if has(&[
        "send",
        "mail",
        "post",
        "forward",
        "submit",
        "publish",
        "purchase",
        "pay",
        "wire",
        "buy",
        "charge",
        "transfer",
        "trade",
        "delete",
        "remove",
        "uninstall",
        "login",
        "sign",
        "message",
        "inbox",
        "calendar",
        "mailbox",
        "contacts",
        "emails",
        "messages",
        "gmail",
        "outlook",
        "slack",
        "share",
        "upload",
        "invite",
        "account",
        "password",
        "mcp",
    ]) {
        tool = "approval";
    } else if has(&["notepad"]) && has(&["type", "write", "add", "enter"]) {
        tool = "notepad";
        subject = typed(task).unwrap_or_default()
    } else if has(&["calculator", "calc"])
        && has(&["calculate", "compute", "add", "multiply", "subtract"])
    {
        tool = "calculator"
    } else if has(&["files", "folder", "directory", "folders", "documents"])
        && starts(&["find", "look", "search", "locate"])
    {
        tool = "local"
    } else if (opens || part.launch_name) && control {
        tool = "control"
    } else if (opens || part.launch_name)
        && !has(&[
            "type",
            "write",
            "create",
            "review",
            "use",
            "draft",
            "prepare",
            "summarize",
            "calculate",
            "compute",
            "openly",
            "build",
            "update",
        ])
    {
        tool = "launch";
        if part.launch_name {
            subject = task.trim_end_matches(['.', '?', '!']).to_owned()
        } else if let Some((_, name)) = task.split_once(' ') {
            subject = name.trim().trim_end_matches(['.', '?', '!']).to_owned()
        }
    } else if has(&["word", "excel"])
        && has(&[
            "prepare",
            "draft",
            "write",
            "summarize",
            "edit",
            "review",
            "update",
            "create",
            "make",
            "check",
            "reconcile",
        ])
    {
        tool = "office"
    }
    match tool {
        "launch" | "control" => {
            if subject.chars().count() > 52
                || !subject
                    .chars()
                    .all(|c| c.is_alphanumeric() || " +._-".contains(c))
                || subject.contains("..")
                || subject.to_ascii_lowercase().contains(".exe")
            {
                subject.clear()
            }
        }
        "office" => {
            subject = ["Word", "Excel"]
                .into_iter()
                .filter(|name| words.contains(&name.to_ascii_lowercase().as_str()))
                .map(|name| fragment(task, name))
                .next_back()
                .unwrap_or_default()
        }
        "calculator" => {
            // A valid substring such as "7+3" in "17+3" is not a match.
            // Accept only a single full expression from the operator.
            let first = task.find(|c: char| c.is_ascii_digit());
            let last = task.rfind(|c: char| c.is_ascii_digit());
            subject = first
                .zip(last)
                .map(|(a, b)| &task[a..=b])
                .filter(|s| s.len() <= 25 && formula(s))
                .filter(|_| {
                    first.is_some_and(|a| {
                        !task[..a]
                            .trim_end()
                            .ends_with(['.', ',', '-', '−', '+', '×', '*', '/'])
                    })
                })
                .unwrap_or_default()
                .to_owned();
        }
        "notepad" => {
            if !has(&["notepad"]) || subject.is_empty() {
                tool = "unsupported";
                subject.clear()
            }
        }
        "photos" | "research" => {
            if !public(&subject)
                || subject.chars().count() > if tool == "photos" { 88 } else { 120 }
                || has(&[
                    "clipboard",
                    "my",
                    "your",
                    "our",
                    "private",
                    "contacts",
                    "file",
                    "files",
                    "download",
                    "secret",
                    "documents",
                    "device",
                    "account",
                    "local",
                    "personal",
                    "computer",
                    "drive",
                ])
            {
                subject.clear()
            }
            if tool == "photos" {
                count = quantity(&words).unwrap_or(p.count);
                if !(1..=12).contains(&count)
                    || !has(&[
                        "pictures",
                        "picture",
                        "photo",
                        "photos",
                        "images",
                        "image",
                        "photographs",
                        "pics",
                        "fotos",
                    ])
                    || has(&["generate", "create", "draw", "render", "design"])
                {
                    tool = "unsupported";
                    subject.clear();
                    count = 1
                }
            }
        }
        "local" => {
            if subject.chars().count() > 160 {
                subject.clear()
            }
        }
        _ => subject.clear(),
    }
    Job {
        tool: tool.to_owned(),
        subject,
        task: task.to_owned(),
        count,
        after,
    }
}
