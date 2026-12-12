// SPDX-License-Identifier: MIT
//! Resolve draft selectors before an operator reviews the proposed tests.
//! This is a planning aid on inert fragments. Only the isolated browser can
//! confirm an actual target, control state or readback after the app loads.
use super::*;
use dom_query::Document;
use std::collections::BTreeMap;

#[derive(Serialize, Clone, Debug, PartialEq)]
pub(super) struct Notice {
    pub step: usize,
    pub from: String,
    pub to: Option<String>,
}
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Field,
    Button,
    Output,
    Text,
    Other,
}
fn compatible(op: &str, k: Kind) -> bool {
    match op {
        "fill" | "value" => k == Kind::Field,
        "click" => k == Kind::Button,
        "text" => k != Kind::Field,
        _ => false,
    }
}

pub(super) fn bind(markup: &str, list: &mut [Step]) -> Result<Vec<Notice>> {
    let page = Document::fragment(markup);
    let mut ids = BTreeMap::new();
    for element in page.select("*").nodes() {
        let tag = element.node_name().ok_or(INVALID)?;
        if matches!(
            tag.as_ref(),
            "script"
                | "template"
                | "form"
                | "iframe"
                | "embed"
                | "object"
                | "base"
                | "style"
                | "link"
                | "meta"
                | "svg"
                | "math"
                | "noscript"
        ) || element.attrs().iter().any(|a| {
            let key: &str = a.name.local.as_ref();
            key.starts_with("on")
                || matches!(
                    key,
                    "src"
                        | "srcset"
                        | "href"
                        | "poster"
                        | "action"
                        | "formaction"
                        | "style"
                        | "srcdoc"
                )
        }) {
            return Err("Use only offline controls and put event handlers in app.js.".into());
        }
        let Some(name) = element.attr("id") else {
            continue;
        };
        let kind = match tag.as_ref() {
            "input"
                if matches!(
                    element
                        .attr_or("type", "text")
                        .to_ascii_lowercase()
                        .as_str(),
                    "text" | "number"
                ) =>
            {
                Kind::Field
            }
            "textarea" => Kind::Field,
            "button" => Kind::Button,
            "output" => Kind::Output,
            "p" | "span" | "ol" | "ul" | "li" | "pre" | "strong" => Kind::Text,
            _ => Kind::Other,
        };
        if !target(&name) || ids.insert(name.to_string(), kind).is_some() {
            return Err(
                "The model did not provide usable controls. Give each element a unique, short ID."
                    .into(),
            );
        }
    }
    let mut notices = vec![];
    for (i, step) in list.iter_mut().enumerate() {
        let op = step.op.as_str();
        if ids.get(&step.id).is_some_and(|&k| compatible(op, k)) {
            continue;
        }
        // Wrong type, ambiguous matches and unresolved targets stay explicit
        // for editing. Never guess by document order or change a test value.
        let candidates = ids
            .iter()
            .filter(|(_, k)| compatible(op, **k))
            .collect::<Vec<_>>();
        let exact = candidates
            .iter()
            .filter(|(id, _)| id.eq_ignore_ascii_case(&step.id))
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        let semantic = candidates
            .iter()
            .filter(|(_, k)| op != "text" || matches!(k, Kind::Output | Kind::Text))
            .map(|(id, _)| *id)
            .collect::<Vec<_>>();
        let resolved = if ids.contains_key(&step.id) {
            None
        } else if let [id] = exact.as_slice() {
            Some((*id).clone())
        } else if let [id] = semantic.as_slice() {
            Some((*id).clone())
        } else {
            None
        };
        notices.push(Notice {
            step: i,
            from: step.id.clone(),
            to: resolved.clone(),
        });
        if let Some(name) = resolved {
            step.id = name;
        }
    }
    Ok(notices)
}
#[cfg(test)]
mod tests {
    use super::*;
    fn s(op: &str, id: &str, text: &str) -> Step {
        Step {
            op: op.into(),
            id: id.into(),
            text: text.into(),
        }
    }
    #[test]
    fn mismatched_model_labels_bind_only_to_unambiguous_controls() {
        let code = r#"<section id="app"><label for="degrees">Degrees</label>
        <input id="degrees" type="number"><button id="go">Go</button><output id="answer"></output></section>"#;
        let mut steps = [
            s("fill", "step1", "20"),
            s("click", "step2", ""),
            s("text", "step3", "68"),
        ];
        let result = bind(code, &mut steps).unwrap();
        assert_eq!(result.len(), 3);
        assert_eq!(
            steps,
            [
                s("fill", "degrees", "20"),
                s("click", "go", ""),
                s("text", "answer", "68")
            ]
        );
        assert!(bind(code, &mut steps).unwrap().is_empty());
        let mut steps = [
            s("fill", "button", "12"),
            s("fill", "HEIGHT", "3"),
            s("click", "height", ""),
            s("text", "read", "36"),
        ];
        let multi = r#"<input id="height"><input id="width"><button id="ok"></button><p id="info"></p><output id="result"></output>"#;
        let result = bind(multi, &mut steps).unwrap();
        assert_eq!(
            result.iter().map(|r| r.to.as_deref()).collect::<Vec<_>>(),
            vec![None, Some("height"), None, None]
        );
        assert_eq!(steps[0], s("fill", "button", "12"));
        assert_eq!(steps[3], s("text", "read", "36"));
    }
    #[test]
    fn reject_inert_fragment_with_active_attributes_or_duplicate_ids() {
        for html in [
            r#"<p id="a"></p><label id="&#97;"></label>"#,
            r#"<a href="data:text/plain,x">Read</a>"#,
            r#"<button oNClick="doIt()">Go</button>"#,
            r#"<input id="wrong type">"#,
            "<script>go()</script>",
            "<svg></svg>",
        ] {
            assert!(bind(html, &mut []).is_err(), "{html}");
        }
    }
}
