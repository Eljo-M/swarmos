// SPDX-License-Identifier: MIT
//! Explicit per-provider field maps keep index labels and document content
//! separate. A title, a DOI, or a citation count is never abstract evidence.
use super::{check, text, Provider, Result, Source, NAMES};
use crate::proof::{bytes, hash};
use serde_json::Value;
use std::{
    collections::{BTreeMap, BTreeSet, HashSet},
    sync::atomic::AtomicBool,
};

pub(super) struct Record {
    source: Source,
    rank: usize,
    score: usize,
    body: String,
}
fn doi(value: &str) -> Option<String> {
    let raw = value.strip_prefix("https://doi.org/").unwrap_or(value);
    let (prefix, suffix) = raw.strip_prefix("10.")?.split_once('/')?;
    if raw.len() > 200
        || !(4..=9).contains(&prefix.len())
        || !prefix.bytes().all(|b| b.is_ascii_digit())
        || suffix.contains("..")
        || suffix.split('/').any(|s| s.is_empty() || s == ".")
        || !suffix
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._;()/:+-".contains(&b))
    {
        return None;
    }
    Some(raw.to_ascii_lowercase())
}
fn authors(value: &Value, alex: bool) -> Option<String> {
    let rows = value.as_array()?;
    if rows.is_empty() {
        return None;
    }
    let mut names = Vec::new();
    for row in rows.iter().take(4) {
        let raw = if alex {
            row.pointer("/author/display_name")?.as_str()?.to_owned()
        } else if let Some(name) = row["name"].as_str() {
            name.to_owned()
        } else {
            format!(
                "{} {}",
                row["given"].as_str().unwrap_or_default(),
                row["family"].as_str()?
            )
        };
        let name = text::plain(&raw, 120)?;
        if name.contains('@') {
            return None;
        }
        names.push(name);
    }
    if rows.len() > 4 {
        names.push("et al.".into());
    }
    Some(names.join("; "))
}
// https://help.openalex.org/data/works/attributes/#abstract_inverted_index
// Reconstruct only contiguous, unique token positions. Never allocate by the
// largest received index or silently concatenate across a missing position.
fn reconstruct(index: &Value) -> Option<String> {
    let mut words = BTreeMap::new();
    let mut bytes = 0;
    for (word, positions) in index.as_object()? {
        if word.is_empty() || word.len() > 512 {
            return None;
        }
        for position in positions.as_array()? {
            bytes += word.len() + 1;
            let i = position.as_u64()?;
            if bytes > 64 * 1024 || i >= 4096 || words.insert(i, word.as_str()).is_some() {
                return None;
            }
        }
    }
    if words.is_empty() || *words.last_key_value()?.0 + 1 != words.len() as u64 {
        return None;
    }
    Some(words.into_values().collect::<Vec<_>>().join(" "))
}
fn barred(row: &Value, title: &str) -> bool {
    let t = title.to_lowercase();
    row["is_retracted"].as_bool() == Some(true)
        || ["update-to", "updated-by"]
            .iter()
            .any(|field| row[*field].as_array().is_some_and(|a| !a.is_empty()))
        || [
            "retracted",
            "retraction",
            "correction:",
            "corrigendum",
            "erratum",
            "withdrawn",
            "expression of concern",
        ]
        .iter()
        .any(|s| t.starts_with(s))
}
fn record(
    row: &Value,
    rank: usize,
    name: &'static str,
    topic: &BTreeSet<String>,
) -> Option<Record> {
    let alex = name == NAMES[1];
    let (identifier, title, year, authors, venue, body, locator) = if alex {
        if row["is_retracted"].as_bool() != Some(false) {
            return None;
        }
        (
            row["doi"].as_str()?,
            row["title"].as_str()?,
            row["publication_year"].as_u64()?,
            authors(&row["authorships"], true)?,
            row.pointer("/primary_location/source/display_name"),
            reconstruct(&row["abstract_inverted_index"]),
            format!("/results/{rank}"),
        )
    } else {
        (
            row["DOI"].as_str()?,
            row.pointer("/title/0")?.as_str()?,
            row.pointer("/issued/date-parts/0/0")?.as_u64()?,
            authors(&row["author"], false)?,
            row.pointer("/container-title/0"),
            row["abstract"].as_str().map(str::to_owned),
            format!("/message/items/{rank}"),
        )
    };
    let doi = doi(identifier)?;
    let title = text::plain(title, 480)?;
    if barred(row, &title)
        || !(1450..=2100).contains(&year)
        || text::key(&title).chars().count() < 4
    {
        return None;
    }
    let venue = venue
        .and_then(Value::as_str)
        .and_then(|s| text::plain(s, 240))
        .unwrap_or_default();
    let body = body
        .and_then(|s| text::plain(&s, 24_000))
        .filter(|s| {
            s.chars().filter(|c| c.is_alphabetic()).take(60).count() >= 60
                && (s.split_whitespace().take(12).count() >= 12
                    || s.chars().filter(|c| !c.is_ascii()).take(60).count() >= 60)
                && !s.contains('@')
                && text::key(&title) != text::key(s)
        })
        .unwrap_or_default();
    let score = text::relevance(topic, &title, &body)?;
    let excerpt = text::excerpt(&body, topic);
    let kind = if excerpt.is_empty() {
        "metadata"
    } else {
        "abstract"
    };
    let source = Source {
        id: 0,
        title,
        authors,
        year: year as u16,
        venue,
        url: format!("https://doi.org/{doi}"),
        doi,
        provider: name,
        kind,
        excerpt,
        locator,
        digest: String::new(),
    };
    Some(Record {
        source,
        rank,
        score,
        body,
    })
}
pub(super) fn parse(
    name: &'static str,
    raw: &[u8],
    query: &str,
    stop: &AtomicBool,
) -> Result<(usize, Vec<Record>)> {
    const ERR: &str = "Unexpected research index response.";
    let json: Value = serde_json::from_slice(raw).map_err(|_| ERR)?;
    let rows = if name == NAMES[0] && json["status"] == "ok" && json["message-type"] == "work-list"
    {
        json.pointer("/message/items")
    } else if name == NAMES[1] && json["meta"]["count"].as_u64().is_some() {
        json.get("results")
    } else {
        None
    }
    .and_then(Value::as_array)
    .filter(|rows| rows.len() <= 100)
    .ok_or(ERR)?;
    let topic = text::terms(query);
    let mut out = Vec::new();
    for (rank, row) in rows.iter().enumerate() {
        check(stop)?;
        if let Some(item) = record(row, rank, name, &topic) {
            out.push(item);
        }
    }
    Ok((rows.len(), out))
}

pub(super) fn select(
    mut items: Vec<Record>,
    providers: &[Provider],
    count: usize,
) -> Result<Vec<Source>> {
    // Sort before deduplication so a metadata-only record cannot hide a
    // usable abstract from the other index. No duplicate DOI, title or body.
    items.sort_by_key(|r| {
        (
            r.body.is_empty(),
            std::cmp::Reverse(r.score),
            r.rank,
            r.source.provider,
        )
    });
    let (mut dois, mut titles, mut bodies) = (HashSet::new(), HashSet::new(), HashSet::new());
    let mut selected = Vec::new();
    for record in items {
        let mut source = record.source;
        let title = text::key(&source.title);
        let body = hash(text::key(&record.body));
        if !dois.insert(source.doi.clone())
            || !titles.insert(title)
            || (!record.body.is_empty() && !bodies.insert(body.clone()))
        {
            continue;
        }
        source.id = selected.len() + 1;
        let provider = providers
            .iter()
            .find(|p| p.name == source.provider && p.status == "read")
            .ok_or("Unknown evidence origin.")?;
        // digest is the SHA-256 of the projection with its digest field empty,
        // its exact JSON pointer and the provider's raw response commitment.
        source.digest = hash(bytes(&("research-source/v1", &provider.hash, &source))?);
        selected.push(source);
        if selected.len() == count {
            break;
        }
    }
    Ok(selected)
}
