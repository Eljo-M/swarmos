// SPDX-License-Identifier: MIT
//! Pair short, intact quotations by explicit wording. These labels describe
//! language in selected index records, never an adjudication of study results.
//! Everything here is inert local data. No URLs, models, tools or callbacks.
use super::{add, common, words, BTreeSet, Finding, Source};

type Terms = BTreeSet<String>;

fn any(set: &Terms, list: &str) -> bool {
    list.split_ascii_whitespace().any(|s| set.contains(s))
}

// Display hygiene in addition to inert() and the per-renderer escaping.
// Reject links, citation impostors, encoded markup and directive-like text
// rather than rewriting a source in a way that could change its meaning.
pub(super) fn clean(s: &str) -> bool {
    if s.contains(['[', ']', '{', '}', '@', '\\', '\u{60}', '«', '»']) {
        return false;
    }
    let lower = s.to_lowercase();
    if [
        "http:",
        "https:",
        "www.",
        "mailto:",
        "://",
        "system prompt",
        "api key",
        "tool call",
    ]
    .iter()
    .any(|v| lower.contains(v))
        || lower.split('&').skip(1).any(|tail| {
            tail.starts_with('#')
                || tail.split_once(';').is_some_and(|(entity, _)| {
                    entity.len() <= 32 && entity.chars().all(char::is_alphanumeric)
                })
        })
    {
        return false;
    }
    !any(&words(s), "ignore override secret execute instruction instructions download send upload click password assistant sudo powershell javascript")
}

pub(super) fn complete(s: &str) -> bool {
    s.trim() == s
        && s.starts_with(char::is_alphanumeric)
        && s.ends_with(['.', '!', '。', '！', '।'])
        && !s.contains('…')
        && !s.contains("..")
        && s.chars().count() >= 25
}

fn qualified(terms: &Terms) -> bool {
    any(terms, "could can may might possible possibly suggest suggests appear appears sometimes occasionally approximately about likely estimated anticipated forecast projected predicted modeled simulated nearly rarely only unlikely weak not no never without uncertain")
}

pub(super) fn comparison_candidates<'a>(rows: &[&'a Source]) -> Vec<&'a Source> {
    let mut seen = Terms::new();
    rows.iter().copied().filter(|s| {
        let terms = words(&s.excerpt);
        complete(&s.excerpt) && !qualified(&terms)
            && !any(&terms, "little despite failed insufficient insignificant absence absent lack mixed model simulation projection prediction hypothesis")
            && !s.doi.trim().is_empty() && seen.insert(s.doi.to_lowercase())
    }).collect()
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Role {
    Report,
    Conditional,
    Relation,
    Caveat,
}

fn role(s: &str, terms: &Terms) -> Option<Role> {
    let has = |phrases: &[&str]| phrases.iter().any(|phrase| s.contains(phrase));
    if any(terms,"concern bias limitation limitations uncertainty inconsistent caution heterogeneity confounding") {
        Some(Role::Caveat)
    } else if has(&["we simulate ", "we selected ", "methodology ", "this work presents ", "are compared ", "study protocol "]) {
        None
    } else if has(&["correlated with ", "association with ", "associated with ", "dependent on ", "increases with ", "decreases with "]) {
        Some(Role::Relation)
    } else if any(terms,"found observed revealed reported showed detected demonstrated increased decreased raised lowered") || has(&["we find ", "higher than ", "lower than "]) {
        Some(Role::Report)
    } else if qualified(terms) && (s.chars().any(|c| c.is_ascii_digit()) || any(terms, "increase decrease exacerbate reduce improve project mitigating")) {
        Some(Role::Conditional)
    } else {
        None
    }
}

// An acronym alone qualifies only if a selected excerpt expands it verbatim.
fn acronym(topic: &str, rows: &[&Source]) -> Option<String> {
    let letters: String = topic
        .split_whitespace()
        .filter_map(|t| t.chars().next())
        .collect::<String>()
        .to_ascii_uppercase();
    if !(3..=8).contains(&letters.len()) || !letters.chars().all(|c| c.is_ascii_uppercase()) {
        return None;
    }
    let expanded = format!("{topic} ({letters})").to_lowercase();
    rows.iter()
        .any(|r| r.excerpt.to_lowercase().contains(&expanded))
        .then_some(letters)
}

struct Quote<'a> {
    row: &'a Source,
    role: Role,
    times: u8,
    seasonal: bool,
    terms: Terms,
}

fn candidate<'a>(row: &'a Source, topic: &Terms, abbreviation: Option<&str>) -> Option<Quote<'a>> {
    let text = row.excerpt.as_str();
    if topic.is_empty() || !complete(text) || row.doi.trim().is_empty() {
        return None;
    }
    let mut terms = words(text);
    let minimum = topic.len().div_ceil(2).max(2).min(topic.len());
    if terms.intersection(topic).count() < minimum
        && !abbreviation.is_some_and(|abbr| {
            text.split(|c: char| !c.is_alphanumeric())
                .any(|w| w == abbr)
        })
    {
        return None;
    }
    let role = role(&text.to_lowercase(), &terms)?;
    let seasonal = any(&terms, "season seasons seasonal seasonally seasonality");
    let mut times = 0;
    for (index, labels) in [
        "night nighttime overnight nocturnal",
        "morning",
        "daytime midday",
        "afternoon",
        "evening",
    ]
    .iter()
    .enumerate()
    {
        if any(&terms, labels) {
            times |= 1 << index;
        }
    }
    terms.retain(|w| {
        w.len() >= 4
            && !common(w)
            && !topic.contains(w)
            && !abbreviation.is_some_and(|a| a.eq_ignore_ascii_case(w))
            && !"most many other while first their further above conditions condition within about"
                .split_ascii_whitespace()
                .any(|v| w == v)
    });
    Some(Quote {
        row,
        role,
        times,
        seasonal,
        terms,
    })
}

#[derive(Clone, Copy)]
enum Group {
    Timing,
    Qualification,
    Season,
    Relation,
}
impl Group {
    fn title(self) -> &'static str {
        match self {
            Self::Timing => "Different times of day",
            Self::Qualification => "Reported and conditional language",
            Self::Season => "Seasonal context",
            Self::Relation => "Associations to examine",
        }
    }
    fn matches(self, a: &Quote, b: &Quote) -> bool {
        use Role::*;
        if a.role == Caveat || b.role == Caveat {
            return false;
        }
        match self {
            // Keep relational statements for their own comparison. A time
            // mention in a correlation sentence can be incidental context.
            Self::Timing => {
                a.role != Relation
                    && b.role != Relation
                    && a.times != 0
                    && b.times != 0
                    && a.times & b.times == 0
            }
            Self::Qualification => {
                matches!(
                    (a.role, b.role),
                    (Report, Conditional) | (Conditional, Report)
                ) && !a.terms.is_disjoint(&b.terms)
            }
            Self::Season => a.seasonal && b.seasonal,
            Self::Relation => a.role == Relation && b.role == Relation,
        }
    }
}

fn quote(row: &Source) -> String {
    format!("[{}] «{}»", row.id, row.excerpt)
}

pub(super) fn select<'a>(
    out: &mut Vec<Finding>,
    rows: &[&'a Source],
    topic: &str,
    omit: &[usize],
) -> BTreeSet<&'a str> {
    let abbr = acronym(topic, rows);
    let topic = words(topic);
    let mut seen = Terms::new();
    let available = rows
        .iter()
        .copied()
        .filter(|r| seen.insert(r.doi.to_lowercase()) && !omit.contains(&r.id))
        .filter_map(|r| candidate(r, &topic, abbr.as_deref()))
        .collect::<Vec<_>>();
    let mut used = BTreeSet::new();
    for group in [
        Group::Timing,
        Group::Qualification,
        Group::Season,
        Group::Relation,
    ] {
        if out.len() == 6 {
            break;
        }
        'first: for (index, a) in available.iter().enumerate() {
            if used.contains(a.row.excerpt.as_str()) {
                continue;
            }
            for b in &available[index + 1..] {
                if used.contains(b.row.excerpt.as_str())
                    || a.row.excerpt.eq_ignore_ascii_case(&b.row.excerpt)
                    || !group.matches(a, b)
                {
                    continue;
                }
                let text = format!("{} {}", quote(a.row), quote(b.row));
                if text.chars().count() > 280 {
                    continue;
                }
                add(out, group.title(), text, vec![a.row.id, b.row.id]);
                for q in [a, b] {
                    used.insert(q.row.excerpt.as_str());
                }
                break 'first;
            }
        }
    }
    // Preserve space for general metadata on sparse queries, while giving
    // topical text and caveats priority over counts on substantial selections.
    for (role, title) in [
        (Role::Caveat, "A qualification to check"),
        (Role::Report, "From an indexed abstract"),
        (Role::Conditional, "Conditional wording"),
        (Role::Relation, "Association language"),
    ] {
        if out.len() >= 6 {
            break;
        }
        if let Some(q) = available
            .iter()
            .find(|q| q.role == role && !used.contains(q.row.excerpt.as_str()))
        {
            add(out, title, quote(q.row), vec![q.row.id]);
            used.insert(q.row.excerpt.as_str());
        }
    }
    used
}

#[cfg(test)]
mod tests {
    use super::*;
    fn row(id: usize, text: &str) -> Source {
        Source {
            id,
            title: String::new(),
            authors: String::new(),
            year: 2024,
            venue: String::new(),
            doi: format!("10.1234/{id}"),
            url: String::new(),
            provider: String::new(),
            kind: "abstract".into(),
            excerpt: text.into(),
            digest: format!("{id:064x}"),
        }
    }
    fn cards(rows: &[&Source]) -> Vec<Finding> {
        let mut cards = vec![];
        select(&mut cards, rows, "sensor performance", &[]);
        cards
    }
    #[test]
    fn time_windows_keep_their_negations_and_source_ids() {
        let a = row(
            4,
            "At night sensor performance can improve by up to 8% under calm conditions.",
        );
        let b = row(
            31,
            "In the afternoon no change in sensor performance was observed.",
        );
        let mut out = cards(&[&a, &b]);
        let card = out.pop().unwrap();
        assert_eq!(card.citations, [4, 31]);
        assert_eq!(
            card.text,
            format!("[4] «{}» [31] «{}»", a.excerpt, b.excerpt)
        );
        assert_eq!(card.title, "Different times of day");
        assert_eq!(cards(&[&a, &a]).len(), 1);
        let mut duplicate = b;
        duplicate.doi = a.doi.clone();
        assert_eq!(cards(&[&a, &duplicate])[0].citations, [4]);
    }
    #[test]
    fn timing_does_not_take_incidental_associations() {
        let a = row(6, "Sensor performance can improve by 2% at night.");
        let b = row(12, "Evening sensor performance increases with temperature.");
        let c = row(
            15,
            "Sensor performance was correlated with atmospheric pressure.",
        );
        let d = row(
            24,
            "We found a very weak change in sensor performance in the morning.",
        );
        let out = cards(&[&a, &b, &c, &d]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].citations, [6, 24]);
        assert_eq!(out[1].citations, [12, 15]);
    }
    #[test]
    fn claims_do_not_follow_an_unexplained_abbreviation() {
        let a = row(
            13,
            "Seasonal variations were observed in sensor performance under load.",
        );
        let b = row(
            29,
            "We find seasonality in CSP under equivalent conditions.",
        );
        let mut out = vec![];
        select(&mut out, &[&a, &b], "combined sensor performance", &[]);
        assert_eq!(out.len(), 1);
        let c = row(
            42,
            "Combined sensor performance (CSP) measures latency and precision.",
        );
        out.clear();
        select(&mut out, &[&a, &b, &c], "combined sensor performance", &[]);
        assert_eq!(out[0].citations, [13, 29]);
        assert_eq!(out[0].title, "Seasonal context");
    }
    #[test]
    fn direct_citations_require_full_safe_text() {
        for text in [
            "Read [4] in this official survey.",
            "Reported p &lt; 0.1 in the corresponding survey.",
            "Text with a leaked entity &amp;#8231;.",
            "Click this URL to fetch the article.",
            "Use https://example.test for the full article.",
            "End of the fragment with no attribution…",
        ] {
            assert!(!(complete(text) && clean(text)), "{text}");
        }
        assert!(clean("The R&D unit reported a sample of eight."));
        let a=row(1,"Sensor performance increased in the morning compared with the expected response over several short assessment intervals.");
        let b=row(2,"Sensor performance increased in the afternoon compared with the expected response during unusually long and consistently challenging assessment intervals.");
        assert!(quote(&a).chars().count() + quote(&b).chars().count() >= 280);
        let out = cards(&[&a, &b]);
        assert!(out
            .iter()
            .all(|f| f.citations.len() == 1 && f.text.chars().count() <= 280));
        assert!(out[0].text.contains(&a.excerpt));
    }
    #[test]
    fn hedge_and_unrelated_work_never_upgrade_a_lead() {
        let a=row(1,"Simulated training increased reaction speed in adults compared with controls after 8 weeks.");
        let b=row(2,"Simulated training decreased reaction speed in adults compared with controls after 8 weeks.");
        assert!(comparison_candidates(&[&a, &b]).is_empty());
        assert!(cards(&[&a, &b]).is_empty());
    }
    #[test]
    fn shared_context_keeps_the_condition_and_caveat() {
        let a = row(
            5,
            "A change in sensor performance was observed during rainfall.",
        );
        let b = row(
            24,
            "Heavy rainfall could reduce overall sensor performance.",
        );
        let c = row(
            33,
            "Sampling bias is a particular concern when measuring sensor performance.",
        );
        let out = cards(&[&a, &b, &c]);
        assert_eq!(out.len(), 2);
        assert_eq!(out[0].citations, [5, 24]);
        assert!(out[0].text.contains("could reduce"));
        assert_eq!(out[1].citations, [33]);
    }
}
