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
    let token = |c: char| c.is_alphanumeric() || c == '_';
    let folded = s.to_ascii_lowercase();
    let Some((i, _)) = folded
        .match_indices(&needle.to_ascii_lowercase())
        .find(|(i, _)| !s[..*i].ends_with(token) && !s[*i + needle.len()..].starts_with(token))
    else {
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
fn media_count(words: &[&str]) -> Option<usize> {
    let i = words.iter().position(|w| {
        matches!(
            *w,
            "photo"
                | "photos"
                | "pictures"
                | "picture"
                | "image"
                | "images"
                | "photographs"
                | "pics"
                | "fotos"
        )
    })?;
    // Numbers inside the subject cannot authorize additional downloads.
    let prefix = &words[..i];
    let count = quantity(prefix);
    if prefix.iter().any(|w| {
        matches!(
            *w,
            "thirteen"
                | "fourteen"
                | "fifteen"
                | "sixteen"
                | "seventeen"
                | "eighteen"
                | "nineteen"
                | "twenty"
                | "thirty"
                | "hundred"
                | "thousand"
                | "dozens"
                | "or"
                | "to"
        ) || (count.is_none()
            && (w.chars().any(|c| c.is_ascii_digit()) || quantity(&[w]).is_some()))
    }) {
        return None;
    }
    count.or_else(|| {
        Some(if prefix.ends_with(&["a", "few"]) {
            3
        } else if matches!(words[i], "photo" | "picture" | "image") {
            1
        } else {
            4
        })
    })
}
const PUBLICATIONS: &[&str] = &[
    "paper",
    "papers",
    "study",
    "studies",
    "abstract",
    "abstracts",
    "publication",
    "publications",
    "article",
    "articles",
];
// Only an exact quantity in front of a publication noun is a budget.
// Neither the model's chosen count nor a number inside a topic is one.
fn research_number(quantity: &[&str]) -> Option<usize> {
    const SMALL: [&str; 20] = [
        "zero",
        "one",
        "two",
        "three",
        "four",
        "five",
        "six",
        "seven",
        "eight",
        "nine",
        "ten",
        "eleven",
        "twelve",
        "thirteen",
        "fourteen",
        "fifteen",
        "sixteen",
        "seventeen",
        "eighteen",
        "nineteen",
    ];
    let tens = |word: &str| {
        ["twenty", "thirty", "forty", "fifty", "sixty"]
            .iter()
            .position(|v| *v == word)
            .map(|i| (i + 2) * 10)
    };
    let n = match quantity {
        [d] if d.bytes().all(|b| b.is_ascii_digit()) && !d.starts_with('0') => d.parse().ok()?,
        ["a" | "an"] => 1,
        [word] if word.contains('-') => {
            let (t, unit) = word.split_once('-')?;
            return research_number(&[t, unit]);
        }
        [word] => SMALL
            .iter()
            .position(|n| n == word)
            .or_else(|| tens(word))?,
        [t, unit] => {
            let u = SMALL.iter().position(|n| n == unit)?;
            if !(1..=9).contains(&u) {
                return None;
            }
            tens(t)? + u
        }
        _ => return None,
    };
    (1..=60).contains(&n).then_some(n)
}

fn research_scope<'a>(instruction: &'a str, folded: &str) -> Option<(usize, &'a str)> {
    let source = instruction.trim_end_matches(['.', '!', '?']);
    let text = &folded[..source.len()];
    let plain = text
        .strip_prefix("deep research ")
        .or_else(|| text.strip_prefix("research "));
    if let Some(topic) = plain.and_then(|s| {
        ["on ", "into ", "about ", "for "]
            .iter()
            .find_map(|p| s.strip_prefix(p))
    }) {
        return Some((30, &source[source.len() - topic.trim_start().len()..]));
    }
    let phrase = plain
        .or_else(|| {
            [
                "search for ",
                "look up ",
                "show me ",
                "find ",
                "collect ",
                "review ",
                "compare ",
                "fetch ",
                "retrieve ",
                "get ",
                "show ",
                "search ",
                "check ",
            ]
            .iter()
            .find_map(|v| text.strip_prefix(v))
        })?
        .trim_start();
    let (prefix, tail) = [
        " on ",
        " about ",
        " for ",
        " related to ",
        " into ",
        " regarding ",
    ]
    .iter()
    .filter_map(|s| phrase.find(s).map(|i| (i, s.len())))
    .min()
    .map(|(i, n)| (&phrase[..i], phrase[i + n..].trim_start()))
    .unwrap_or((phrase, ""));
    let mut head: Vec<_> = prefix.split_whitespace().collect();
    let noun = head.pop()?;
    let (count, topic) = if PUBLICATIONS.contains(&noun) {
        while head.last().is_some_and(|v| {
            matches!(
                *v,
                "recent"
                    | "distinct"
                    | "new"
                    | "academic"
                    | "research"
                    | "scientific"
                    | "scholarly"
                    | "journal"
                    | "indexed"
                    | "peer-reviewed"
            )
        }) {
            head.pop();
        }
        let singular = matches!(
            noun,
            "article" | "paper" | "study" | "publication" | "abstract"
        );
        let count = if head.is_empty() {
            if singular {
                1
            } else {
                30
            }
        } else {
            research_number(&head)?
        };
        if singular && count != 1 {
            return None;
        }
        (count, tail)
    } else if matches!(prefix, "openalex" | "crossref") {
        (30, tail)
    } else if let Some(plain) = plain {
        if plain.split_whitespace().any(|w| PUBLICATIONS.contains(&w)) {
            return None;
        }
        (30, plain.trim_start())
    } else {
        return None;
    };
    if topic
        .split_whitespace()
        .any(|w| matches!(w, "and" | "or" | "plus" | "another" | "also"))
        && topic.split_whitespace().any(|w| PUBLICATIONS.contains(&w))
    {
        return None;
    }
    Some((count, &source[source.len() - topic.len()..]))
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
fn typed(s: &str) -> Option<(String, bool)> {
    // Preserve capitalization, Unicode and internal spacing from the user's
    // exact span. The verb can occur before or after the application name.
    let lower = format!(" {}", s.to_ascii_lowercase());
    let marker = [
        " type ", " write ", " add ", " enter ", " type: ", " write: ", " enter: ", " put ",
        " paste ", " record ", " copy ",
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
            "into microsoft notepad",
            "to windows notepad",
            "to microsoft notepad",
        ];
        let end = folded.trim_end_matches(['.', '!', '?']);
        if let Some(suffix) = prefix
            .iter()
            .find(|term| end.ends_with(&format!(" {term}")))
        {
            value = value[..end.len() - suffix.len()].trim_end();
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
            return Some((text.to_owned(), true));
        }
    }
    Some((value.into(), false))
}
// A bare reference is never text to type. Only a single, adjacent and
// unambiguous calculator can be recommended. The optional input binding
// belongs to an operator revision and cannot come from this model call.
fn reference(value: &str) -> (bool, bool) {
    let v = value.to_ascii_lowercase();
    let terms = v
        .split(|c: char| !c.is_alphanumeric() && !matches!(c, '\'' | '’'))
        .filter(|s| !s.is_empty())
        .collect::<Vec<_>>();
    let terms = terms.strip_suffix(&["please"]).unwrap_or(&terms);
    let nouns = [
        "result",
        "answer",
        "output",
        "value",
        "number",
        "total",
        "sum",
        "product",
        "difference",
    ];
    let simple = matches!(terms, ["it" | "that" | "this"])
        || terms.last().is_some_and(|last| nouns.contains(last))
            && terms[..terms.len() - 1].iter().all(|v| {
                matches!(
                    *v,
                    "the"
                        | "that"
                        | "this"
                        | "its"
                        | "your"
                        | "previous"
                        | "last"
                        | "calculated"
                        | "final"
                        | "calculator"
                        | "calculation"
                        | "calculator's"
                        | "calculator’s"
                )
            });
    let ambiguous = terms.iter().any(|w| {
        matches!(
            *w,
            "it" | "them"
                | "these"
                | "those"
                | "this"
                | "that"
                | "above"
                | "earlier"
                | "previous"
                | "results"
                | "outputs"
                | "answers"
                | "clipboard"
                | "answer"
                | "result"
                | "output"
        )
    }) || matches!(
        terms,
        [
            "the" | "your" | "its",
            "sources" | "findings" | "response" | "text" | "summary"
        ]
    );
    (simple || ambiguous, simple)
}
pub(super) fn bind(
    part: &clauses::Part<'_>,
    p: Pick,
    mut after: Option<usize>,
    prior: &[Job],
) -> Job {
    let task = part.text;
    let instruction = clauses::instruction(task);
    let t = instruction.to_ascii_lowercase();
    let words = t
        .split(|c: char| !c.is_alphanumeric())
        .filter(|v| !v.is_empty())
        .collect::<Vec<_>>();
    let has = |terms: &[&str]| words.iter().any(|v| terms.contains(v));
    let starts = |verbs: &[&str]| words.first().is_some_and(|w| verbs.contains(w));
    let mut tool = p.tool.as_str();
    let mut subject = fragment(task, &p.subject);
    let mut count = 1;
    let unresolved = || Job {
        tool: "unsupported".into(),
        subject: String::new(),
        task: task.into(),
        count: 1,
        after,
    };
    let note = has(&["notepad"])
        && has(&[
            "type", "write", "add", "enter", "put", "paste", "record", "copy",
        ]);
    let typed = note.then(|| typed(instruction)).flatten();
    let quoted = matches!(&typed, Some((_, true)))
        && starts(&[
            "open", "launch", "start", "use", "in", "type", "write", "add", "enter", "put",
            "paste", "record", "copy",
        ]);
    if !quoted
        && (has(&[
            "never",
            "pretend",
            "imagine",
            "translate",
            "avoid",
            "instead",
            "without",
            "not",
        ]) || t.contains("don't")
            || t.contains("don’t")
            || t.contains("ignore previous")
            || starts(&["why", "how", "explain", "what", "suppose", "if"]))
    {
        return unresolved();
    }
    let opens = starts(&["open", "launch", "start", "run"]);
    let control = has(&[
        "change", "edit", "click", "inspect", "toggle", "select", "press", "set", "switch",
        "enable", "disable", "choose", "check",
    ]);
    let seek = starts(&[
        "find", "look", "show", "get", "pull", "fetch", "retrieve", "collect", "search", "compare",
        "review", "research", "deep", "check", "bring", "dig", "grab", "display",
    ]);
    let media = has(&[
        "photos",
        "photo",
        "pictures",
        "picture",
        "images",
        "image",
        "photographs",
        "pics",
        "fotos",
    ]);
    let papers =
        has(PUBLICATIONS) || has(&["openalex", "crossref"]) || starts(&["research", "deep"]);
    let written = starts(&[
        "draft", "write", "create", "prepare", "make", "produce", "build", "compose", "generate",
    ]);
    let depends = has(&[
        "those", "these", "it", "them", "results", "previous", "above", "their", "findings",
    ]);
    if !quoted
        && has(&[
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
        ])
    {
        tool = "approval";
    } else if note {
        let Some((value, literal)) = typed else {
            return unresolved();
        };
        let (reference, simple) = reference(&value);
        if !literal && reference {
            let Some(source) = prior.len().checked_sub(1) else {
                return unresolved();
            };
            if !simple
                || prior[source].tool != "calculator"
                || prior[source].subject.is_empty()
                || prior.iter().filter(|j| j.tool == "calculator").count() != 1
                || after.is_some_and(|n| n != source)
            {
                return unresolved();
            }
            after = Some(source);
            return Job {
                tool: "notepad".into(),
                subject: String::new(),
                task: task.into(),
                count: 1,
                after,
            };
        }
        if !literal && has(&["put", "paste", "record", "copy"]) {
            return unresolved();
        }
        tool = "notepad";
        subject = value
    } else if has(&["calculator", "calc"])
        && has(&["calculate", "compute", "add", "multiply", "subtract"])
    {
        tool = "calculator"
    } else if has(&[
        "files",
        "folder",
        "directory",
        "folders",
        "documents",
        "duplicates",
    ]) && starts(&[
        "find", "look", "search", "locate", "list", "scan", "identify",
    ]) {
        // The queue's local adapter currently verifies name matches only.
        if has(&[
            "contents",
            "inside",
            "containing",
            "duplicates",
            "duplicate",
        ]) {
            return unresolved();
        }
        tool = "local";
        if let Some((i, n)) = [" named ", " called ", " for ", " matching "]
            .iter()
            .filter_map(|mark| t.find(mark).map(|i| (i, mark.len())))
            .min()
        {
            let value = instruction[i + n..].trim().trim_matches(['"', '“', '”']);
            if !value.is_empty() && !value.contains(['/', '\\', ':', '@']) {
                subject = value.to_owned();
            }
        }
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
        } else if let Some((_, name)) = instruction.split_once(' ') {
            subject = name.trim().trim_end_matches(['.', '?', '!']).to_owned()
        }
    } else if (written || starts(&["save", "export", "assemble", "compile", "turn", "convert"]))
        && has(&[
            "slides",
            "deck",
            "presentation",
            "pptx",
            "pdf",
            "workbook",
            "xlsx",
            "bundle",
            "report",
            "paper",
            "spreadsheet",
        ])
        && (part.sequential
            || depends
            || has(&[
                "cited",
                "citations",
                "research",
                "sources",
                "references",
                "studies",
                "papers",
            ]))
        && prior.iter().any(|j| j.tool == "research")
    {
        // A suggestion may advertise the existing fixed export. Only an
        // operator can bind it to an accepted collection at review time.
        let source = prior.len() - 1;
        if prior[source].tool != "research"
            || prior[source].subject.is_empty()
            || prior.iter().filter(|j| j.tool == "research").count() != 1
            || after.is_some_and(|i| i != source)
            || has(&[
                "only",
                "just",
                "existing",
                "custom",
                "template",
                "overwrite",
                "replace",
                "update",
                "edit",
                "email",
                "print",
                "open",
                "launch",
                "run",
            ])
        {
            return unresolved();
        }
        return Job {
            tool: "research_export".into(),
            subject: task.into(),
            task: task.into(),
            count: 1,
            after: Some(source),
        };
    } else if (written && depends) || has(&["wikipedia", "reconcile", "reconciliation"]) {
        // No source material silently passes between reviews. Neither a
        // Wikipedia lookup nor reconciliation is an academic search.
        return unresolved();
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
    } else if seek && (media || papers) {
        if depends || (media && papers) {
            return unresolved();
        }
        tool = if media { "photos" } else { "research" };
        if tool == "research" {
            let Some((budget, topic)) = research_scope(instruction, &t) else {
                return unresolved();
            };
            count = budget;
            subject = topic.to_owned();
        } else if p.subject.trim().is_empty() {
            // Recover an omitted subject only at an explicit topic boundary.
            let markers: &[&str] = &[" of ", " showing ", " depicting "];
            if let Some((i, n)) = markers
                .iter()
                .filter_map(|m| t.find(m).map(|i| (i, m.len())))
                .min()
            {
                subject = instruction[i + n..]
                    .trim()
                    .trim_end_matches(['.', '?', '!'])
                    .to_owned();
            }
        }
    } else if written
        && has(&[
            "checklist",
            "report",
            "brief",
            "summary",
            "note",
            "page",
            "webpage",
            "markdown",
            "outline",
        ])
        && !has(&[
            "those", "these", "it", "them", "results", "sources", "papers",
        ])
    {
        tool = "files"
    } else if !(tool == "control" && control
        || tool == "files"
            && written
            && has(&[
                "files", "file", "email", "html", "document", "plan", "notes",
            ])
        || tool == "approval"
            && has(&[
                "connect",
                "connector",
                "connected",
                "service",
                "integration",
                "tool",
            ]))
    {
        return unresolved();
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
                || (tool == "research" && crate::research::validate(&subject, count).is_err())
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
                count = media_count(&words).unwrap_or(0);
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
