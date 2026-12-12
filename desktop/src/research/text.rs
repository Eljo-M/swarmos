// SPDX-License-Identifier: MIT
//! Deliberately small text projection, not HTML rendering. Reject active or
//! malformed markup. Only allow a fixed set of inline JATS formatting tags.
use std::collections::BTreeSet;
fn entity(code: &str) -> Option<char> {
    match code {
        "amp" => Some('&'),
        "quot" => Some('"'),
        "apos" => Some('\''),
        "nbsp" => Some(' '),
        "lt" => Some('‹'),
        "gt" => Some('›'),
        "ndash" => Some('–'),
        "mdash" => Some('—'),
        "times" => Some('×'),
        "plusmn" => Some('±'),
        "hellip" => Some('…'),
        _ if code.starts_with("#x") => char::from_u32(u32::from_str_radix(&code[2..], 16).ok()?),
        _ if code.starts_with('#') => char::from_u32(code[1..].parse().ok()?),
        _ => None,
    }
}
pub(super) fn plain(value: &str, max: usize) -> Option<String> {
    if value.len() > 64 * 1024 {
        return None;
    }
    let mut rest = value;
    let mut out = String::new();
    while let Some(mut ch) = rest.chars().next() {
        rest = &rest[ch.len_utf8()..];
        if ch == '<' && rest.starts_with(|c: char| c.is_ascii_alphabetic() || "/!?".contains(c)) {
            let (tag, tail) = rest.split_once('>')?;
            if tag.len() > 768 || tag.contains('<') {
                return None;
            }
            let name = tag
                .trim_matches('/')
                .split_ascii_whitespace()
                .next()?
                .rsplit(':')
                .next()?
                .to_ascii_lowercase();
            match name.as_str() {
                "abstract" | "section" | "sec" | "title" | "p" | "br" | "list" | "list-item"
                | "div" | "label" => out.push(' '),
                "i" | "italic" | "b" | "bold" | "em" | "strong" | "sub" | "sup" | "span" | "sc"
                | "inline-formula" | "styled-content" | "xref" | "ext-link" | "underline"
                | "monospace" | "a" | "small" | "u" | "code" => (),
                _ => return None,
            }
            rest = tail;
            continue;
        }
        if ch == '&' {
            if let Some(end) = rest.bytes().take(14).position(|b| b == b';') {
                if let Some(c) = entity(&rest[..end]) {
                    ch = c;
                    rest = &rest[end + 1..];
                }
            }
        }
        if ch.is_whitespace() {
            ch = ' ';
        } else if ch.is_control()
            || matches!(ch,'\u{ad}'|'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{202a}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')
        {
            return None;
        }
        out.push(match ch {
            '<' => '‹',
            '>' => '›',
            _ => ch,
        });
    }
    let s = out.split_whitespace().collect::<Vec<_>>().join(" ");
    if s.is_empty() || s.chars().count() > max || s.to_ascii_lowercase().contains("javascript:") {
        return None;
    }
    Some(s)
}
// Keep a complete contiguous statement, including its qualifications. This
// ranking is for review, not classification of the result as true or false.
fn sentences(value: &str) -> Vec<&str> {
    let mut sentences = Vec::new();
    let mut start = 0;
    for (i, c) in value.char_indices() {
        if !matches!(c, '.' | '!' | '?' | '。' | '！' | '？' | '؟' | '।') {
            continue;
        }
        let after = i + c.len_utf8();
        if c.is_ascii() && after < value.len() && !value[after..].starts_with(' ') {
            continue;
        }
        let candidate = value[start..after].trim();
        if c == '.' && after < value.len() {
            let word = candidate
                .split_whitespace()
                .last()
                .unwrap_or_default()
                .to_ascii_lowercase();
            if word.len() <= 2
                || matches!(
                    word.as_str(),
                    "e.g."
                        | "i.e."
                        | "fig."
                        | "eq."
                        | "al."
                        | "vs."
                        | "dr."
                        | "no."
                        | "prof."
                        | "etc."
                )
                || word.chars().filter(|ch| *ch == '.').count() > 1
            {
                continue;
            }
        }
        if !candidate.is_empty() {
            sentences.push(candidate);
        }
        start = after;
    }
    sentences
}
pub(super) fn excerpt(s: &str, topic: &BTreeSet<String>) -> String {
    let mut value = s;
    for lead in ["Abstract ", "Abstract: ", "ABSTRACT ", "Abstract. "] {
        if let Some(trimmed) = s.strip_prefix(lead) {
            value = trimmed;
            break;
        }
    }
    let mut best = None;
    for candidate in sentences(value) {
        if candidate.chars().count() > 240
            || candidate.split_whitespace().count() > 22
            || candidate
                .chars()
                .filter(|c| c.is_alphabetic())
                .take(10)
                .count()
                < 10
        {
            continue;
        }
        let lower = candidate.to_lowercase();
        if lower.contains('©')
            || lower.contains("copyright")
            || lower.contains("all rights reserved")
        {
            continue;
        }
        let signals = [
            "results",
            "we found",
            "showed",
            "observed",
            "associated",
            "reduced",
            "increase",
            "decrease",
            "decreased",
            "did not",
            "no evidence",
            "no significant",
            "no difference",
            "estimated",
            "résultat",
            "aucune différence",
            "resultados",
            "no se observó",
            "não houve",
            "ergab",
            "ergebnisse",
            "risultati",
            "rezultat",
            "результат",
            "النتائج",
            "结果",
            "表明",
            "发现",
            "未发现",
            "結果",
            "示した",
        ];
        let matched = terms(candidate).intersection(topic).count();
        let score = (
            signals.iter().any(|x| lower.contains(x)),
            matched,
            candidate.contains(|c: char| c.is_ascii_digit()),
        );
        if best.is_none_or(|(old, _)| score > old) {
            best = Some((score, candidate));
        }
    }
    if let Some((_, line)) = best {
        return line.to_string();
    }
    // Explicitly mark fragments. Even the final ellipsis fits the bound.
    let short = value
        .split_whitespace()
        .take(22)
        .collect::<Vec<_>>()
        .join(" ");
    if short == value && short.chars().count() <= 240 {
        return short;
    }
    let mut clipped = short.chars().take(239).collect::<String>();
    if clipped.len() < short.len() {
        if let Some(last) = clipped.rfind(' ') {
            clipped.truncate(last);
        }
    }
    format!("{}…", clipped.trim_end())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn prefers_a_whole_observation_without_removing_negation_or_decimal_points() {
        let topic = terms("solar energy");
        let text="Solar energy is under study. We found no evidence for a 1.5 percent increase in solar energy. Acknowledgements.";
        assert_eq!(
            excerpt(text, &topic),
            "We found no evidence for a 1.5 percent increase in solar energy."
        );
        let text="Se evaluaron los paneles. Los resultados no mostraron ninguna diferencia significativa.";
        assert_eq!(
            excerpt(text, &topic),
            "Los resultados no mostraron ninguna diferencia significativa."
        );
        assert_eq!(
            excerpt(
                "研究人员分析了近年的能源数据。结果表明未发现明显的能源变化。",
                &topic
            ),
            "结果表明未发现明显的能源变化。"
        );
    }
    #[test]
    fn clipping_never_produces_a_false_sentence_boundary() {
        let topic = terms("solar");
        for s in ["solar ".repeat(40), "文".repeat(260)] {
            let e = excerpt(&s, &topic);
            assert!(
                e.ends_with('…') && e.chars().count() <= 240 && e.split_whitespace().count() <= 22
            );
        }
    }
}

pub(super) fn terms(s: &str) -> BTreeSet<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|w| {
            !w.is_empty()
                && !matches!(
                    *w,
                    "the"
                        | "a"
                        | "an"
                        | "in"
                        | "for"
                        | "of"
                        | "on"
                        | "to"
                        | "and"
                        | "or"
                        | "is"
                        | "are"
                        | "from"
                        | "with"
                        | "between"
                        | "by"
                        | "about"
                        | "how"
                        | "what"
                )
        })
        .map(|w| {
            if w.len() > 4 && w.ends_with('s') && !w.ends_with("ss") {
                w[..w.len() - 1].into()
            } else {
                w.into()
            }
        })
        .collect()
}
pub(super) fn relevance(topic: &BTreeSet<String>, title: &str, body: &str) -> Option<usize> {
    let title = terms(title);
    let body = terms(body);
    let in_title = topic.intersection(&title).count();
    let matched = topic
        .iter()
        .filter(|w| title.contains(*w) || body.contains(*w))
        .count();
    let needed = if topic.len() <= 3 {
        topic.len()
    } else {
        (topic.len() * 3).div_ceil(4)
    };
    if matched < needed || (in_title == 0 && matched < topic.len()) {
        None
    } else {
        Some(3 * in_title + matched)
    }
}
pub(super) fn key(s: &str) -> String {
    s.to_lowercase()
        .chars()
        .filter(|c| c.is_alphanumeric())
        .collect()
}
