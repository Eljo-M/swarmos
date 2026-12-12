// SPDX-License-Identifier: MIT
//! No currency conversion or rounding. All operations are exact signed cents.
use super::*;
use std::collections::BTreeMap;

const SIGNIFICANT: i128 = 999_999_999_999_999;
const RANGE: &str =
    "Amounts must fit 15 digits including cents, with no grouping or currency symbols.";
const INVALID: &str = "Use a short plain reference and a decimal amount with at most two fractional digits on each row.";

pub(super) fn parse(s: &str, separator: char) -> Result<i128> {
    if s.is_empty() || s.len() > 18 || !matches!(separator, '.' | ',') {
        return Err(INVALID.into());
    }
    let (negative, rest) = if let Some(x) = s.strip_prefix('-') {
        (true, x)
    } else if let Some(x) = s.strip_prefix('(').and_then(|x| x.strip_suffix(')')) {
        (true, x)
    } else {
        (false, s)
    };
    let (whole, frac) = match rest.split_once(separator) {
        Some((a, b)) if (1..=2).contains(&b.len()) => (a, b),
        Some(_) => return Err(INVALID.into()),
        None => (rest, ""),
    };
    if whole.is_empty()
        || whole.len() > 13
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|x| x.is_ascii_digit())
    {
        return Err(INVALID.into());
    }
    let f = match frac.as_bytes() {
        [] => 0,
        [a] => 10 * (a - b'0'),
        [a, b] => 10 * (a - b'0') + (b - b'0'),
        _ => return Err(INVALID.into()),
    };
    let value = whole
        .parse::<i128>()
        .ok()
        .and_then(|v| v.checked_mul(100)?.checked_add(i128::from(f)))
        .ok_or(RANGE)?;
    Ok(if negative { -value } else { value })
}
fn show(cents: i128) -> Result<String> {
    let n = cents.unsigned_abs();
    if n > SIGNIFICANT as u128 {
        return Err(RANGE.into());
    }
    Ok(format!(
        "{}{}.{:02}",
        if cents < 0 { "-" } else { "" },
        n / 100,
        n % 100
    ))
}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct Raw {
    pub at: String,
    pub reference: String,
    pub amount: String,
    pub numeric: bool,
}
#[derive(Clone, Serialize)]
pub(super) struct Entry {
    pub at: String,
    pub amount: String,
}
#[derive(Clone, Serialize)]
pub(super) struct Row {
    pub reference: String,
    pub statement: Vec<Entry>,
    pub ledger: Vec<Entry>,
    pub delta: Option<String>,
    pub status: &'static str,
}
#[derive(Clone, Serialize)]
pub(super) struct Totals {
    pub statement: String,
    pub ledger: String,
    pub delta: String,
    pub matched: usize,
    pub exceptions: usize,
}

fn locator(at: &str, kind: &str, index: usize, last: &mut (usize, usize)) -> bool {
    match kind {
        "csv" => at == format!("R{}", index + 2),
        "xlsx" => at == format!("A{}:B{}", index + 2, index + 2),
        "pdf" => {
            let Some((p, l)) = at.strip_prefix('P').and_then(|v| v.split_once(":L")) else {
                return false;
            };
            let (Ok(page), Ok(line)) = (p.parse::<usize>(), l.parse::<usize>()) else {
                return false;
            };
            if !(1..=32).contains(&page)
                || !(2..=8192).contains(&line)
                || at != format!("P{page}:L{line}")
                || (page, line) <= *last
                || page > last.0 + 1
            {
                return false;
            }
            *last = (page, line);
            true
        }
        _ => false,
    }
}
pub(super) fn reconcile(
    inputs: [Vec<Raw>; 2],
    kinds: [&str; 2],
    decimal: &str,
) -> Result<(Vec<Row>, Totals)> {
    let mut rows = BTreeMap::<String, [Vec<Entry>; 2]>::new();
    let mut sums = [0i128; 2];
    for (slot, records) in inputs.into_iter().enumerate() {
        if !(1..=500).contains(&records.len()) {
            return Err(INVALID.into());
        }
        let mut last = (0, 0);
        for (index, raw) in records.into_iter().enumerate() {
            let name = &raw.reference;
            if !(1..=48).contains(&name.len())
                || !name.as_bytes()[0].is_ascii_alphanumeric()
                || !name
                    .bytes()
                    .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
                || crate::online::sensitive(name)
                || raw.numeric && kinds[slot] != "xlsx"
                || !locator(&raw.at, kinds[slot], index, &mut last)
                || name.as_bytes().windows(7).any(|s| {
                    s[0] == b'_'
                        && s[1].eq_ignore_ascii_case(&b'x')
                        && s[2..6].iter().all(u8::is_ascii_hexdigit)
                        && s[6] == b'_'
                })
            {
                return Err(INVALID.into());
            }
            let n = parse(
                &raw.amount,
                if raw.numeric || decimal == "dot" {
                    '.'
                } else {
                    ','
                },
            )?;
            sums[slot] = sums[slot].checked_add(n).ok_or(RANGE)?;
            rows.entry(raw.reference).or_default()[slot].push(Entry {
                at: raw.at,
                amount: show(n)?,
            });
        }
    }
    let mut matched = 0;
    let mut out = Vec::with_capacity(rows.len());
    for (reference, [statement, ledger]) in rows {
        let (status, delta) = match (statement.len(), ledger.len()) {
            (1, 1) => {
                let diff = parse(&statement[0].amount, '.')?
                    .checked_sub(parse(&ledger[0].amount, '.')?)
                    .ok_or(RANGE)?;
                (
                    if diff == 0 {
                        matched += 1;
                        "matched"
                    } else {
                        "variance"
                    },
                    Some(show(diff)?),
                )
            }
            (1, 0) => ("statement_only", None),
            (0, 1) => ("ledger_only", None),
            _ => ("duplicate", None),
        };
        out.push(Row {
            reference,
            statement,
            ledger,
            delta,
            status,
        })
    }
    let totals = Totals {
        statement: show(sums[0])?,
        ledger: show(sums[1])?,
        delta: show(sums[0].checked_sub(sums[1]).ok_or(RANGE)?)?,
        matched,
        exceptions: out.len() - matched,
    };
    Ok((out, totals))
}

pub(super) fn native(rows: &[Row]) -> Result<String> {
    if !(1..=100).contains(&rows.len()) {
        return Err("Native Office supports up to 100 references. Use the exported workbook for the full reconciliation.".into());
    }
    let mut table = "reference\tstatement\tledger\tdelta\tstatus\n".to_owned();
    for row in rows {
        let value = |entries: &[Entry]| {
            if row.status == "duplicate" {
                String::new()
            } else {
                entries
                    .first()
                    .map(|e| e.amount.clone())
                    .unwrap_or_default()
            }
        };
        table.push_str(&format!(
            "{}\t{}\t{}\t{}\t{}\n",
            row.reference,
            value(&row.statement),
            value(&row.ledger),
            row.delta.as_deref().unwrap_or_default(),
            row.status
        ))
    }
    Ok(table)
}
