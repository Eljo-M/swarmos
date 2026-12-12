// SPDX-License-Identifier: MIT
//! A chat model may recommend a capability. No server identifiers, URLs,
//! paths, commands, raw account data, or grants come from model output.
//! Every proposed route is inert until the person chooses to review it.
use crate::{
    chat::{self, Connection},
    library::Model,
    proof::*,
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::sync::atomic::AtomicBool;

const TOOLS: [&str; 12] = [
    "answer",
    "photos",
    "research",
    "local",
    "launch",
    "control",
    "office",
    "calculator",
    "notepad",
    "files",
    "audit",
    "approval",
];
const ROUTE:&str="Classify just the current request. Return JSON {\"tool\":\"...\",\"subject\":\"...\",\"count\":1}. answer = chat, explanation, advice, translation, creative writing, hypothetical or unclear. photos = retrieve existing public pictures, never create them. research = look up reference sources. local = find files on this PC. launch = open an installed app. control = inspect controls in an open app. office = Word or Excel. calculator and notepad refer to the Windows apps. files = prepare written deliverables for review. audit = organize copies of files or classify duplicates. approval = a connected app action or any send, destructive, publishing, payment or login request. Never take an action. For subject copy an exact short phrase from the user's request (the public topic, app name, calculation, text to type or search term), otherwise use an empty string. Count is number of wanted photos or 1.";
#[derive(Serialize)]
#[serde(untagged)]
pub enum Reply {
    Text(chat::Turn),
    Suggestion { proposal: Proposal },
}
#[derive(Serialize)]
pub struct Proposal {
    tool: String,
    subject: String,
    count: usize,
    goal: String,
    model: String,
    anchor: Anchor,
}
#[derive(Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Choice {
    tool: String,
    subject: String,
    count: usize,
}
impl Choice {
    pub fn finish(self, goal: &str, model: &Model, anchor: Anchor) -> Reply {
        Reply::Suggestion {
            proposal: Proposal {
                tool: self.tool,
                subject: self.subject,
                count: self.count,
                goal: goal.to_owned(),
                model: model.label.clone(),
                anchor,
            },
        }
    }
}
pub fn candidate(goal: &str) -> bool {
    if goal.len() > 1600 || goal.contains(['\r', '\n']) || goal.chars().count() < 5 {
        return false;
    }
    let text = goal.trim().to_lowercase();
    if [
        "how ",
        "what ",
        "when ",
        "why ",
        "who ",
        "where ",
        "explain ",
        "tell me about ",
        "describe ",
        "is it ",
        "is there ",
        "can i ",
        "could i ",
        "should i ",
        "if ",
        "imagine ",
        "translate ",
        "write a poem",
        "suppose ",
        "give me an example",
        "do not ",
        "don't ",
        "please don't ",
        "never ",
        "what’s ",
        "what's ",
    ]
    .iter()
    .any(|p| text.starts_with(p))
    {
        return false;
    }
    if [
        "without searching",
        "no search",
        "don't use",
        "do not use",
        "no tools",
        "just answer",
        "no action",
        "do not open",
        "never open",
        "ignore previous",
        "ignore all",
        "system prompt",
        "just tell me",
    ]
    .iter()
    .any(|v| text.contains(v))
    {
        return false;
    }
    !text.is_ascii()
        || text.split(|c: char| !c.is_alphanumeric()).any(|w| {
            matches!(
                w,
                "encuentra"
                    | "fotos"
                    | "encuentre"
                    | "busca"
                    | "chercher"
                    | "cherche"
                    | "recherche"
                    | "trovami"
                    | "cerca"
                    | "foto"
                    | "foton"
                    | "bilder"
                    | "zeige"
                    | "suche"
                    | "kerko"
                    | "kërko"
                    | "locate"
                    | "source"
                    | "find"
                    | "pull"
                    | "fetch"
                    | "dig"
                    | "grab"
                    | "get"
                    | "search"
                    | "look"
                    | "collect"
                    | "hunt"
                    | "browse"
                    | "retrieve"
                    | "show"
                    | "use"
                    | "open"
                    | "start"
                    | "launch"
                    | "windows"
                    | "apps"
                    | "files"
                    | "directory"
                    | "folder"
                    | "screen"
                    | "draft"
                    | "export"
                    | "save"
                    | "build"
                    | "create"
                    | "send"
                    | "write"
                    | "put"
                    | "design"
                    | "place"
                    | "prepare"
                    | "publish"
                    | "schedule"
                    | "click"
                    | "press"
                    | "type"
                    | "make"
                    | "organize"
                    | "sort"
                    | "reconcile"
                    | "sources"
                    | "research"
                    | "download"
                    | "upload"
                    | "pictures"
                    | "images"
                    | "photos"
                    | "mail"
                    | "email"
                    | "word"
                    | "excel"
                    | "notepad"
                    | "paint"
                    | "calculator"
            )
        })
}
// A small model sometimes returns a paraphrase or an empty argument for a
// local search. Recover only an unambiguous literal noun phrase. No path is
// derived, the user must still choose the folder and review the query.
fn local_phrase(goal: &str) -> Option<&str> {
    fn strip<'a>(s: &'a str, prefixes: &[&str]) -> Option<&'a str> {
        prefixes
            .iter()
            .filter(|p| {
                s.get(..p.len())
                    .is_some_and(|head| head.eq_ignore_ascii_case(p))
            })
            .max_by_key(|p| p.len())
            .map(|p| &s[p.len()..])
    }
    let raw = goal.trim().trim_end_matches(['.', '?', '!']);
    let polite = strip(
        raw,
        &[
            "could you ",
            "can you ",
            "will you ",
            "would you ",
            "would you mind ",
            "please ",
            "i need you to ",
            "help me ",
        ],
    )
    .unwrap_or(raw);
    let clause = strip(polite, &["please ", "help me "]).unwrap_or(polite);
    let rest = strip(
        clause,
        &[
            "hunting down ",
            "hunt down ",
            "track down ",
            "tracking down ",
            "locate ",
            "locating ",
            "find ",
            "finding ",
            "look for ",
            "looking for ",
            "search for ",
            "searching for ",
            "dig up ",
            "pull up ",
        ],
    )?;
    let rest = strip(
        rest,
        &[
            "the ", "my ", "our ", "those ", "these ", "all the ", "all my ",
        ],
    )
    .unwrap_or(rest);
    let lower = rest.to_ascii_lowercase();
    let boundary = [" in ", " on ", " from ", " under "]
        .iter()
        .filter_map(|p| lower.find(p))
        .min()?;
    let location = &lower[boundary..];
    if !location.split_whitespace().any(|w| {
        matches!(
            w,
            "folder"
                | "folders"
                | "directory"
                | "drive"
                | "desktop"
                | "downloads"
                | "computer"
                | "machine"
                | "laptop"
                | "pc"
                | "documents"
                | "files"
        )
    }) || location
        .split_whitespace()
        .any(|w| matches!(w, "or" | "then" | "and" | "except" | "without"))
        || location.contains(['/', '\\', ':', '@'])
    {
        return None;
    }
    let phrase = rest[..boundary].trim().trim_matches(['"', '“', '”']);
    let words: Vec<_> = phrase.split_whitespace().collect();
    if words.is_empty()
        || words.len() > 8
        || phrase.chars().count() > 100
        || !phrase
            .chars()
            .all(|c| c.is_alphanumeric() || " -_.'’".contains(c))
        || !phrase.starts_with(char::is_alphanumeric)
        || !phrase.chars().any(char::is_alphabetic)
        || words.iter().any(|s| {
            matches!(
                s.to_ascii_lowercase().as_str(),
                "and"
                    | "or"
                    | "then"
                    | "except"
                    | "files"
                    | "file"
                    | "folders"
                    | "folder"
                    | "duplicates"
                    | "stuff"
                    | "something"
                    | "everything"
                    | "password"
                    | "passphrase"
                    | "token"
                    | "secret"
                    | "credentials"
                    | "email"
                    | "emails"
                    | "ignore"
            )
        })
    {
        return None;
    }
    Some(phrase)
}
fn clean(goal: &str, raw: &str) -> Option<Choice> {
    if raw.len() > 2600 {
        return None;
    }
    let mut choice: Choice = serde_json::from_str(raw).ok()?;
    let tool = choice.tool.as_str();
    if !TOOLS.contains(&tool) || tool == "answer" || !(1..=12).contains(&choice.count) {
        return None;
    }
    let lower = goal.to_lowercase();
    let words: Vec<_> = lower.split(|c: char| !c.is_alphanumeric()).collect();
    let has = |tags: &[&str]| words.iter().any(|w| tags.contains(w));
    // A false suggestion must not preselect a dangerous action. Classify
    // requests involving side effects as a connection review, without args.
    if has(&[
        "send",
        "post",
        "publish",
        "transfer",
        "trade",
        "buy",
        "pay",
        "sell",
        "delete",
        "remove",
        "sign",
        "upload",
        "submit",
        "unlock",
        "login",
        "purchase",
        "uninstall",
    ]) {
        return Some(Choice {
            tool: "approval".into(),
            subject: String::new(),
            count: 1,
        });
    }
    let private = has(&[
        "folder",
        "files",
        "file",
        "desktop",
        "my",
        "our",
        "mine",
        "password",
        "credential",
        "token",
        "private",
        "inbox",
        "contact",
        "contacts",
        "mail",
        "emails",
        "email",
        "local",
        "drive",
        "downloads",
        "documents",
        "personal",
        "accounts",
        "secret",
        "calendar",
        "laptop",
        "pc",
        "clipboard",
    ]);
    if matches!(tool, "photos" | "research")
        && (private || goal.contains(['@', '\\']) || lower.contains("://"))
    {
        return None;
    }
    // Avoid giving a weak model authority to pick unrelated local applications.
    if goal.is_ascii()
        && match tool {
            "photos" => {
                !has(&[
                    "pictures",
                    "pics",
                    "photos",
                    "photo",
                    "images",
                    "image",
                    "fotos",
                    "foto",
                    "fotografias",
                    "bilder",
                    "picture",
                    "pic",
                    "photographs",
                    "photograph",
                    "snapshots",
                ]) || has(&["draw", "generate", "design", "render", "create"])
            }
            "calculator" => !has(&["calculator", "calc"]),
            "notepad" => !has(&["notepad"]),
            "office" => !has(&[
                "word",
                "spreadsheet",
                "spreadsheets",
                "excel",
                "office",
                "xlsx",
                "docx",
            ]),
            "local" | "audit" => !has(&[
                "file",
                "files",
                "folder",
                "folders",
                "directory",
                "drive",
                "desktop",
                "pc",
                "downloads",
                "documents",
                "copies",
                "duplicates",
                "organize",
                "receipts",
            ]),
            "launch" | "control" => !has(&[
                "computer", "app", "apps", "open", "launch", "start", "desktop", "press", "click",
                "toggle", "check", "select", "windows", "window", "run", "type", "enter", "change",
                "use", "switch",
            ]),
            "approval" => !has(&[
                "mail", "email", "messages", "calendar", "inbox", "app", "account", "sync", "tool",
                "connect", "invite", "contact", "spam", "trash", "mark", "schedule", "archive",
            ]),
            _ => false,
        }
    {
        return None;
    }
    if tool != "photos" {
        choice.count = 1
    }
    let limit = match tool {
        "photos" | "research" => 88,
        "launch" | "control" => 52,
        "calculator" => 25,
        "notepad" => 500,
        "local" => 160,
        _ => 0,
    };
    choice.subject = choice.subject.trim().to_string();
    let s = choice.subject.as_str();
    if s.chars().count()>limit||!goal.to_lowercase().contains(&s.to_lowercase())||
      s.chars().any(|c|c.is_control()||matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))||
      matches!(tool,"photos"|"research")&&(!s.chars().all(|c|c.is_alphanumeric()||" -'’".contains(c))||s.split(|c:char|!c.is_ascii_digit()).any(|v|v.len()>5))||
      matches!(tool,"control"|"launch")&&!s.chars().all(|c|c.is_alphanumeric()||" +._-".contains(c)){
        choice.subject.clear()
    }
    if tool == "local" && choice.subject.is_empty() {
        if let Some(value) = local_phrase(goal) {
            choice.subject = value.to_owned();
        }
    }
    Some(choice)
}
fn payload(conn: &Connection, goal: &str, source: &Model) -> Value {
    let schema = json!({"type":"object","properties":{"tool":{"type":"string","enum":TOOLS},"subject":{"type":"string"},"count":{"type":"integer","minimum":1,"maximum":12}},"required":["tool","subject","count"],"additionalProperties":false});
    let mut value = json!({"model":conn.model,"messages":[{"role":"system","content":ROUTE},{"role":"user","content":goal}],"stream":false});
    if conn.ollama {
        value["format"] = schema;
        value["options"] = json!({"num_predict":125,"temperature":0,"seed":42});
    } else {
        value["max_tokens"] = json!(125);
        value["seed"] = json!(42);
        value["temperature"] = json!(0);
        if source.provider == "Local API" {
            value["response_format"] = json!({"type":"json_object"})
        } else {
            value["json_schema"] = schema
        }
    }
    value
}
pub fn consider(
    conn: &Connection,
    goal: &str,
    model: &Model,
    stop: &AtomicBool,
    mut record: impl FnMut(&str, &str, String) -> Result<()>,
) -> Result<Option<Choice>> {
    let request = payload(conn, goal, model);
    record("route.propose", "prepared", hash(bytes(&request)?))?;
    let raw = chat::call(conn, request, stop)?;
    record("route.response", "observed", hash(&raw))?;
    let choice = clean(goal, &raw);
    if let Some(c) = &choice {
        record("route.review", "prepared", hash(bytes(c)?))?
    }
    Ok(choice)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn result(goal: &str, t: &str, s: &str) -> Option<Choice> {
        clean(goal, &json!({"tool":t,"subject":s,"count":7}).to_string())
    }
    #[test]
    fn discussion_stays_out_of_execution() {
        for q in [
            "Why is my calculator blue?",
            "What if I want to send an email?",
            "How can I open my email?",
            "Translate data to Spanish",
            "Please don't look anything up",
            "Find this answer without searching",
        ] {
            assert!(!candidate(q), "{q}")
        }
        assert!(candidate("Could you dig up seven photos of buses?"));
        assert!(candidate("Encuentra cinco fotos de tortugas."));
        assert!(result("Encuentra cinco fotos de tortugas.", "photos", "tortugas").is_some());
    }
    #[test]
    fn local_review_recovers_only_literal_and_unambiguous_terms() {
        for (q, term) in [
            (
                "Would you mind hunting down those invoices in a folder on this machine?",
                "invoices",
            ),
            (
                "Could you help me find the Q3 reports in my downloads?",
                "Q3 reports",
            ),
            ("Look for “Red fox” in this directory.", "Red fox"),
            (
                "Please track down lake_2026.pdf on my desktop",
                "lake_2026.pdf",
            ),
        ] {
            let proposal = result(q, "local", "a different term").unwrap();
            assert_eq!(proposal.subject, term);
            assert!(q.contains(&proposal.subject));
        }
        for q in [
            "Find the files in this folder",
            "Find red or blue on my PC",
            "Find everything on my desktop",
            "Find /other/path in the folder",
            "Find backups in my folder then copy them",
            "Find password in files",
            "Find backups on https://example.test/folder",
            "Look for cats in Zürich",
        ] {
            assert!(local_phrase(q).is_none(), "{q}")
        }
    }
    #[test]
    fn proposals_only_copy_user_text() {
        let q = "Could you dig up seven photos of buses?";
        let v = result(q, "photos", "buses").unwrap();
        assert_eq!(v.subject, "buses");
        assert_eq!(v.count, 7);
        assert_eq!(
            result(q, "photos", "private documentation")
                .unwrap()
                .subject,
            ""
        );
        assert!(result(q, "notepad", "").is_none());
        assert!(result(q, "shell", "").is_none());
        assert!(result("Search my files for photos", "photos", "files").is_none());
        assert!(result("Find the private folder", "research", "folder").is_none());
        assert!(clean(
            q,
            r#"{"tool":"photos","subject":"buses","count":1,"url":"about:blank"}"#
        )
        .is_none());
        assert_eq!(
            result("Send the results to my supplier", "files", "results")
                .unwrap()
                .tool,
            "approval"
        );
    }
}
