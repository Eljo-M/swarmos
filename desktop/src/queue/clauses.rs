// SPDX-License-Identifier: MIT
//! Preserve literal spans and ordering before consulting a model. The model
//! cannot silently append text to a draft or drop a sibling request.
use super::*;
#[derive(Clone, Debug, Serialize)]
pub(super) struct Part<'a> {
    pub text: &'a str,
    pub sequential: bool,
    // Shared verb, e.g. the last two names in "Open Paint, Clock and Calculator".
    pub launch_name: bool,
}
const SEPARATORS: [&str; 9] = [
    "and",
    "then",
    "while",
    "next",
    "also",
    "plus",
    "&",
    "afterwards",
    "finally",
];
fn clean_word(s: &str) -> &str {
    s.trim_matches(|c: char| matches!(c, ',' | ';' | '.' | '?' | '!' | ':'))
}
// Match the operation after a polite introduction. Keep the reviewed task
// byte-for-byte, including that introduction, in the signed proposal.
pub(super) fn instruction(mut s: &str) -> &str {
    for prefix in [
        "please ",
        "can you ",
        "could you ",
        "will you ",
        "would you mind ",
        "would you ",
        "i want you to ",
        "i need you to ",
        "i would like you to ",
        "help me ",
        "please ",
    ] {
        if s.get(..prefix.len())
            .is_some_and(|head| head.eq_ignore_ascii_case(prefix))
        {
            s = s[prefix.len()..].trim_start()
        }
    }
    s
}
fn starts(s: &str) -> bool {
    matches!(
        s,
        "open"
            | "start"
            | "launch"
            | "use"
            | "control"
            | "inspect"
            | "check"
            | "read"
            | "search"
            | "find"
            | "look"
            | "calculate"
            | "compute"
            | "send"
            | "post"
            | "share"
            | "summarize"
            | "research"
            | "collect"
            | "pull"
            | "show"
            | "create"
            | "prepare"
            | "draft"
            | "write"
            | "type"
            | "enter"
            | "switch"
            | "review"
            | "update"
            | "get"
            | "run"
            | "download"
            | "upload"
            | "delete"
            | "pay"
            | "buy"
            | "in"
            | "make"
            | "copy"
            | "paste"
            | "put"
            | "record"
            | "save"
            | "rename"
            | "remove"
            | "move"
            | "export"
            | "publish"
            | "submit"
            | "stage"
            | "scan"
            | "locate"
            | "list"
            | "identify"
            | "compare"
            | "fetch"
            | "retrieve"
            | "deep"
            | "reconcile"
            | "organize"
            | "summarise"
            | "describe"
            | "build"
            | "generate"
            | "print"
            | "draw"
            | "arrange"
            | "attach"
            | "convert"
            | "bring"
            | "dig"
            | "grab"
            | "display"
            | "produce"
            | "design"
            | "compose"
            | "develop"
            | "edit"
            | "amend"
            | "revise"
            | "correct"
            | "refactor"
            | "fix"
            | "debug"
            | "assemble"
            | "compile"
            | "turn"
    )
}
fn launch(s: &str) -> bool {
    ["open ", "launch ", "start ", "run "]
        .iter()
        .any(|v| s.starts_with(v))
}
// Whitespace separated input tokens. A quoted string stays one token, even
// when it contains punctuation and another imperative sentence.
fn tokens(s: &str) -> Result<Vec<(usize, usize)>> {
    let mut out = vec![];
    let mut start = None;
    let mut quote = None;
    for (i, c) in s.char_indices() {
        if let Some(q) = quote {
            if c == q {
                quote = None
            }
            continue;
        }
        if c.is_whitespace() || matches!(c, ',' | ';') {
            if let Some(a) = start.take() {
                out.push((a, i))
            }
            if matches!(c, ',' | ';') {
                out.push((i, i + 1))
            }
        } else {
            if start.is_none() || c == '"' || matches!(c, '“' | '‘') {
                quote = match c {
                    '"' | '\'' => Some(c),
                    '“' => Some('”'),
                    '‘' => Some('’'),
                    _ => None,
                };
            }
            start.get_or_insert(i);
        }
    }
    if let Some(a) = start {
        out.push((a, s.len()))
    }
    if quote.is_some() {
        return Err("Close each quotation mark before making a plan.".into());
    }
    Ok(out)
}

pub(super) fn parts(goal: &str) -> Result<Vec<Part<'_>>> {
    let loose = goal.trim();
    let lower = loose.to_ascii_lowercase();
    if loose.is_empty() || goal.chars().count()>2400 || goal.chars().any(|c|
       (c.is_control()&&!matches!(c,'\n'|'\r'|'\t')) || matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')) ||
       loose.contains(['\\','@']) || ["https:","http:","file:","api key","password","secret","credential","bearer ","token=","~/"].iter().any(|v|lower.contains(v)) {
        return Err("Leave out paths, links, credentials and private addresses. Select them in the matching review step.".into())
    }
    let spans = tokens(loose)?;
    let mut groups = Vec::new();
    let piece = |idx: usize| &lower[spans[idx].0..spans[idx].1];
    fn push<'a>(
        loose: &'a str,
        parts: &mut Vec<Part<'a>>,
        start: usize,
        end: usize,
        sequential: bool,
        launch_name: bool,
    ) -> Result<()> {
        let text = loose[start..end].trim();
        if text.is_empty() || text.chars().count() > 240 || text.chars().any(char::is_control) {
            return Err("Use one line and up to 240 characters for each step.".into());
        }
        parts.push(Part {
            text,
            sequential,
            launch_name,
        });
        Ok(())
    }
    let mut i = 1;
    let mut start = 0;
    let mut sequential = false;
    let mut launch_name = false;
    while i < spans.len() {
        let sep = |s: &str| matches!(s, "," | ";") || SEPARATORS.contains(&clean_word(s));
        let sentence = piece(i - 1).ends_with(['.', '?', '!'])
            || loose[spans[i - 1].1..spans[i].0].contains('\n');
        if !sentence && !sep(piece(i)) {
            i += 1;
            continue;
        }
        let at = i;
        let mut ordered = false;
        while i < spans.len() && (sep(piece(i)) || piece(i) == "please") {
            if matches!(
                clean_word(piece(i)),
                "then" | "next" | "afterwards" | "finally"
            ) {
                ordered = true
            }
            i += 1;
        }
        if i >= spans.len() {
            break;
        }
        let word = clean_word(piece(i));
        let prior = instruction(lower[start..spans[at].0].trim());
        let note = prior.contains("notepad");
        let this_verb = prior.split_whitespace().next().unwrap_or_default();
        let same_app = (note
            && matches!(word, "type" | "write" | "enter" | "add" | "paste" | "put")
            && !prior
                .split_whitespace()
                .any(|v| matches!(v, "type" | "write" | "enter" | "add" | "paste" | "put")))
            || (prior.contains("calculator")
                && matches!(word, "compute" | "calculate")
                && !prior
                    .split_whitespace()
                    .any(|v| matches!(v, "calculate" | "compute")))
            || (matches!(this_verb, "open" | "use" | "inspect" | "in")
                && matches!(
                    word,
                    "read" | "check" | "type" | "enter" | "switch" | "inspect"
                )
                && !ordered
                && !loose[spans[i].0..]
                    .split([',', ';', '\n'])
                    .next()
                    .is_some_and(|s| {
                        s.to_ascii_lowercase().split_whitespace().any(|w| {
                            matches!(clean_word(w), "notepad" | "calculator" | "excel" | "word")
                        })
                    })
                && !prior.contains(" and "));
        let app_list = !ordered
            && (launch(prior) || launch_name)
            && !prior.contains(" type ")
            && !prior.contains(" write ")
            && (loose[spans[i].0..spans[i].1].starts_with(char::is_uppercase)
                || matches!(
                    word,
                    "calculator"
                        | "notepad"
                        | "paint"
                        | "excel"
                        | "word"
                        | "settings"
                        | "outlook"
                        | "chrome"
                        | "firefox"
                        | "edge"
                        | "vs"
                        | "powerpoint"
                        | "teams"
                        | "blender"
                ));
        let split = !prior.is_empty()
            && !same_app
            && (starts(word) || app_list || ordered || piece(at) == ";");
        if split {
            push(
                loose,
                &mut groups,
                start,
                spans[at].0,
                sequential,
                launch_name,
            )?;
            start = spans[i].0;
            sequential = ordered;
            launch_name = app_list && !starts(word);
        }
        if at == i {
            i += 1
        }
    }
    push(
        loose,
        &mut groups,
        start,
        loose.len(),
        sequential,
        launch_name,
    )?;
    if !(2..=6).contains(&groups.len()) {
        return Err("Separate two to six actions using commas or “then”.".into());
    }
    Ok(groups)
}
