// SPDX-License-Identifier: MIT
//! Conservative review leads only. A word match cannot establish whether
//! underlying populations, endpoints or study methods are comparable.
use super::Source;
const OPPOSITES: [(&str, &str); 2] = [("increased", "decreased"), ("higher", "lower")];
type Pair = (usize, usize, &'static str, &'static str);

fn frame(s: &str) -> Option<(Vec<&str>, usize, &str)> {
    let body = s.strip_suffix('.')?;
    if !body.is_ascii()
        || !body
            .chars()
            .all(|c| c.is_ascii_alphanumeric() || matches!(c, ' ' | '-' | '%'))
    {
        return None;
    }
    let fields = body.split_ascii_whitespace().collect::<Vec<_>>();
    let skip = [
        "not",
        "no",
        "non",
        "without",
        "never",
        "neither",
        "nor",
        "may",
        "might",
        "could",
        "if",
        "would",
        "unlikely",
        "possibly",
        "potentially",
        "expected",
        "hypothesized",
        "whether",
        "uncertain",
        "suggest",
        "suggested",
        "unclear",
        "only",
        "less",
        "more",
        "but",
        "however",
        "unless",
        "or",
        "and",
    ];
    if fields
        .iter()
        .any(|w| skip.iter().any(|s| w.eq_ignore_ascii_case(s)) || w.starts_with("non-"))
    {
        return None;
    }
    let direction = fields
        .iter()
        .enumerate()
        .filter(|(_, w)| OPPOSITES.iter().any(|(a, b)| w == &a || w == &b))
        .map(|(i, &w)| (i, w))
        .collect::<Vec<_>>();
    if direction.len() != 1 {
        return None;
    }
    let (index, word) = direction[0];
    let comparison = fields.windows(2).position(|v| {
        matches!(
            v,
            ["compared", "with"] | ["compared", "to"] | ["relative", "to"]
        )
    })?;
    // Require a population/setting, a comparator and a literal time window.
    // No numeric conversion or interpretation of measurement differences.
    let timed = fields.windows(3).any(|w| {
        matches!(w[0], "after" | "at" | "over")
            && w[1].parse::<u16>().is_ok_and(|n| n > 0)
            && matches!(
                w[2],
                "days" | "hours" | "weeks" | "months" | "years" | "minutes"
            )
    });
    let population = fields
        .windows(2)
        .any(|w| matches!(w[0], "in" | "among" | "for") && w[1].chars().all(char::is_alphabetic));
    if !timed
        || !population
        || index == 0
        || index >= comparison
        || comparison + 2 >= fields.len()
        || fields.len() < 10
    {
        return None;
    }
    Some((fields, index, word))
}

pub(super) fn find(rows: &[&Source]) -> Option<Pair> {
    let frames = rows
        .iter()
        .filter_map(|s| frame(&s.excerpt).map(|f| (s.id, f)))
        .collect::<Vec<_>>();
    for (i, (left, (a, p, x))) in frames.iter().enumerate() {
        for (right, (b, q, y)) in &frames[i + 1..] {
            if p != q
                || a.len() != b.len()
                || !a
                    .iter()
                    .zip(b)
                    .enumerate()
                    .all(|(j, (u, v))| j == *p || u == v)
            {
                continue;
            }
            for (up, down) in OPPOSITES {
                if x == &up && y == &down {
                    return Some((*left, *right, up, down));
                }
                if x == &down && y == &up {
                    return Some((*left, *right, down, up));
                }
            }
        }
    }
    None
}
