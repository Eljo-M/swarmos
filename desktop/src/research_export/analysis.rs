// SPDX-License-Identifier: MIT
//! Descriptive, offline analysis of the selected index records. No lookup,
//! model, or claim about an article's methods, factuality or effect size.
//! See https://www.crossref.org/documentation/retrieve-metadata/rest-api/
//! and https://help.openalex.org/data/works/attributes/#abstract_inverted_index
//! for the scope and provenance of indexed abstracts.
use super::{Brief, Finding, Source};
use std::collections::{BTreeMap, BTreeSet};
mod comparison;
mod highlights;
#[cfg(test)]
mod tests;

fn inert(s: &str) -> bool {
    !s.trim().is_empty()&&!s.contains(['<','>','‹','›'])&&
        !s.chars().any(|c|c.is_control()||matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))
}
fn words(s: &str) -> BTreeSet<String> {
    s.to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .map(str::to_string)
        .collect()
}
fn ids(items: &[&Source]) -> Vec<usize> {
    items.iter().take(5).map(|s| s.id).collect()
}
fn add(out: &mut Vec<Finding>, title: &str, text: String, citations: Vec<usize>) {
    if out.len() < 6
        && !citations.is_empty()
        && citations.len() <= 5
        && text.chars().count() <= 280
        && inert(&text)
    {
        out.push(Finding {
            title: title.into(),
            text,
            citations,
        });
    }
}
fn timeline(out: &mut Vec<Finding>, rows: &[&Source], date: &str) {
    let now = date
        .get(0..4)
        .and_then(|s| s.parse::<u16>().ok())
        .unwrap_or(2100);
    let mut dated = rows
        .iter()
        .copied()
        .filter(|r| (1450..=now).contains(&r.year))
        .collect::<Vec<_>>();
    dated.sort_by_key(|s| (s.year, s.id));
    let (Some(first), Some(last)) = (dated.first(), dated.last()) else {
        return;
    };
    let (start, end) = (first.year, last.year);
    let n = dated.len();
    let references = if n < 2 {
        vec![first.id]
    } else {
        vec![first.id, last.id]
    };
    let text = if n == 1 {
        format!("One record with an excerpt lists a publication year through {now}. It dates to {start}.")
    } else if start == end {
        format!("Of the {} records with excerpts, {n} list publication years through {now}. All {n} date to {start}.",rows.len())
    } else {
        let from = end.saturating_sub(4).max(start);
        let recent = dated.iter().filter(|r| r.year >= from).count();
        let share = if from > start {
            format!(" {recent} of those {n} fall in {from}–{end}.")
        } else {
            String::new()
        };
        format!("{n} of {} records with excerpts have publication years between {start} and {end}.{share} The citations mark the endpoints.",rows.len())
    };
    add(out, "Publication years", text, references);
}
fn venues(out: &mut Vec<Finding>, rows: &[&Source]) {
    let mut labels = BTreeMap::<String, Vec<&Source>>::new();
    for s in rows
        .iter()
        .filter(|s| inert(&s.venue) && highlights::clean(&s.venue))
    {
        labels.entry(s.venue.to_lowercase()).or_default().push(*s);
    }
    let named: usize = labels.values().map(Vec::len).sum();
    if named < 2 {
        return;
    }
    let Some(group) = labels.values().max_by_key(|v| v.len()) else {
        return;
    };
    let mut cited = ids(group);
    let different = labels.len();
    let text = if group.len() > 1 && group[0].venue.chars().count() <= 105 {
        let label = &group[0].venue;
        if different == 1 {
            format!(
                "{named} of {} records with excerpts name a venue. All {named} list “{label}”.",
                rows.len()
            )
        } else {
            format!("{named} of {} records with excerpts name a venue. Across {different} distinct venue labels, {} records list “{label}”.",rows.len(),group.len())
        }
    } else {
        cited = labels.values().take(5).map(|v| v[0].id).collect();
        format!("{named} of {} records with excerpts name a publication venue. Their labels include {different} distinct names, ignoring case.",rows.len())
    };
    add(out, "Where the work appeared", text, cited);
}
fn common(w: &str) -> bool {
    w.chars().count()<3||w.len()>42||!w.chars().all(char::is_alphabetic)||
    "the and but with for from that this these those have had has was were are not any all both more less use using used based can may will could would been our their its into over than about how where among between study studies data results result found showed show shows suggests suggest observed reported report significant significantly analysis paper article research effect effects compared different there also other here which group groups conclusion conclusions methods abstract findings participants participants patients"
        .split_whitespace().any(|s|s==w)
}
fn phrase(out: &mut Vec<Finding>, rows: &[&Source], topic: &BTreeSet<String>) {
    let mut terms = BTreeMap::<String, Vec<usize>>::new();
    for source in rows {
        let body = source.excerpt.to_lowercase();
        let tokens = body.split_whitespace().collect::<Vec<_>>();
        for pair in tokens.windows(2) {
            let (a, b) = (pair[0], pair[1].trim_end_matches(['.', ',', ';', ':', '…']));
            if a == b || common(a) || common(b) || topic.contains(a) && topic.contains(b) {
                continue;
            }
            let group = terms.entry(format!("{a} {b}")).or_default();
            if group.last() != Some(&source.id) {
                group.push(source.id);
            }
        }
    }
    if let Some((term, cites)) = terms
        .into_iter()
        .filter(|(_, ids)| ids.len() >= 2)
        .max_by_key(|(_, ids)| ids.len())
    {
        add(out,"Recurring language",format!("{} of {} excerpts contain “{term}”. This identifies a shared term to investigate. The papers may use it differently.",cites.len(),rows.len()),cites.into_iter().take(5).collect());
    }
}
pub(super) fn synthesize(b: &mut Brief) {
    b.findings.clear();
    b.cautions.clear();
    let mut seen = BTreeSet::new();
    let all = b
        .sources
        .iter()
        .filter(|s| s.id > 0 && seen.insert(s.id))
        .collect::<Vec<_>>();
    let excerpts = all
        .iter()
        .copied()
        .filter(|s| {
            s.kind == "abstract"
                && inert(&s.excerpt)
                && s.excerpt.chars().count() <= 240
                && s.excerpt.split_whitespace().count() <= 22
                && highlights::clean(&s.excerpt)
        })
        .collect::<Vec<_>>();
    let n = excerpts.len();
    let topic = words(&b.topic);
    let mut coverage = format!(
        "The search targeted {}. The selection includes {} and {n} usable {}.",
        if b.requested == 1 {
            "one work".into()
        } else {
            format!("{} works", b.requested)
        },
        if all.len() == 1 {
            "one record".into()
        } else {
            format!("{} records", all.len())
        },
        if n == 1 {
            "indexed excerpt"
        } else {
            "indexed excerpts"
        }
    );
    let related = excerpts
        .iter()
        .copied()
        .filter(|r| topic.is_subset(&words(&r.excerpt)))
        .collect::<Vec<_>>();
    if n > 0 && !topic.is_empty() {
        let action = if related.len() == 1 {
            "contains"
        } else {
            "contain"
        };
        if n == 1 {
            coverage.push_str(if related.is_empty() {
                " The excerpt lacks at least one topic word."
            } else {
                " The excerpt contains every topic word."
            });
        } else {
            coverage.push_str(&format!(
                " {} of the {n} excerpts {action} every topic word, ignoring case and punctuation.",
                related.len()
            ));
        }
    }
    let examples = if !related.is_empty() {
        &related
    } else if n > 0 {
        &excerpts
    } else {
        &all
    };
    add(
        &mut b.findings,
        "Evidence coverage",
        coverage,
        ids(examples),
    );
    if n == 0 {
        b.cautions.push("No usable abstract excerpts were selected. Bibliographic records alone cannot establish a study’s results.".into());
        return;
    }
    let pair = comparison::find(&highlights::comparison_candidates(&excerpts));
    let mut omit = Vec::new();
    if let Some((a, b_id, word, opposite)) = pair {
        omit.extend([a, b_id]);
        add(&mut b.findings,"Check a possible disagreement",
            format!("Excerpt [{a}] uses “{word}” and [{b_id}] uses “{opposite}” in otherwise matching sentences. Compare the original methods, outcome definitions and samples before drawing a conclusion."),
            vec![a,b_id]);
    }
    let mut quoted = highlights::select(&mut b.findings, &excerpts, &b.topic, &omit);
    phrase(&mut b.findings, &excerpts, &topic);
    timeline(&mut b.findings, &excerpts, &b.date);
    venues(&mut b.findings, &excerpts);
    // Direct quotations retain all qualifiers. Never turn a fragment, title
    // or computed similarity into a claim about an underlying observation.
    let mut fallback = 0;
    let mut quoted_dois: BTreeSet<_> = excerpts
        .iter()
        .filter(|r| quoted.contains(r.excerpt.as_str()))
        .map(|r| r.doi.to_lowercase())
        .collect();
    for r in related.iter().chain(excerpts.iter()) {
        let e = r.excerpt.as_str();
        if b.findings.len() >= 6 || fallback >= 2 {
            break;
        }
        if !highlights::complete(e)
            || quoted.contains(e)
            || !quoted_dois.insert(r.doi.to_lowercase())
        {
            continue;
        }
        quoted.insert(e);
        fallback += 1;
        add(
            &mut b.findings,
            "From an indexed abstract",
            format!("[{}] «{e}»", r.id),
            vec![r.id],
        );
    }
    b.cautions.push("Only short indexed excerpts were inspected. Check each full article for methods, sample sizes, qualifications and context before relying on a claim.".into());
    b.cautions.push("Counts describe this selection. Citations give up to five examples per finding. Multiple works may report the same underlying study.".into());
    b.cautions.push("Word matches miss synonyms and some languages. Compare settings, time windows and measurements across paired excerpts. Associations alone cannot establish cause.".into());
    b.cautions.push(if pair.is_some(){
        "The wording check is a lead for manual review. Similar sentences do not establish comparable study designs or a real conflict."
    }else{
        "A narrow check for opposite wording in otherwise matching English sentences found no comparable pair. This leaves agreement and disagreement unresolved."
    }.into());
}
