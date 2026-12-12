// SPDX-License-Identifier: MIT
//! Validate the exact native projection independently of the signed source.
//! Its only user-controlled strings are bounded, non-formula identifiers.
//! Amounts are parsed in integer cents here and independently in the COM host.
use crate::proof::Result;

const BAD: &str = "Office needs 1–100 sorted reconciliation rows with exact amounts.";
const HEADER: &str = "reference\tstatement\tledger\tdelta\tstatus";

fn cents(text: &str) -> Result<Option<i64>> {
    if text.is_empty() {
        return Ok(None);
    }
    let unsigned = text.strip_prefix('-').unwrap_or(text);
    let (whole, frac) = unsigned.split_once('.').ok_or(BAD)?;
    if !(1..=13).contains(&whole.len())
        || frac.len() != 2
        || (whole.len() > 1 && whole.starts_with('0'))
        || !whole
            .bytes()
            .chain(frac.bytes())
            .all(|b| b.is_ascii_digit())
        || text == "-0.00"
    {
        return Err(BAD.into());
    }
    Ok(Some(text.replace('.', "").parse().map_err(|_| BAD)?))
}

pub(super) fn check(text: &str) -> Result<()> {
    if text.len() > 16_000 {
        return Err(BAD.into());
    }
    let mut rows = text.strip_suffix('\n').ok_or(BAD)?.split('\n');
    if rows.next() != Some(HEADER) {
        return Err(BAD.into());
    }
    let mut last = "";
    for (index, row) in rows.enumerate() {
        let values: Vec<_> = row.split('\t').collect();
        let [id, statement, ledger, delta, status] = values.as_slice() else {
            return Err(BAD.into());
        };
        if index >= 100
            || !(1..=48).contains(&id.len())
            || !id.as_bytes()[0].is_ascii_alphanumeric()
            || !id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"._-".contains(&b))
            || id.as_bytes().windows(7).any(|s| {
                s[0] == b'_'
                    && s[1].eq_ignore_ascii_case(&b'x')
                    && s[2..6].iter().all(u8::is_ascii_hexdigit)
                    && s[6] == b'_'
            })
            || *id <= last
        {
            return Err(BAD.into());
        }
        last = id;
        let actual = match (cents(statement)?, cents(ledger)?, cents(delta)?) {
            (Some(a), Some(b), Some(d)) if a - b == d => {
                if d == 0 {
                    "matched"
                } else {
                    "variance"
                }
            }
            (Some(_), None, None) => "statement_only",
            (None, Some(_), None) => "ledger_only",
            (None, None, None) => "duplicate",
            _ => return Err(BAD.into()),
        };
        if actual != *status {
            return Err(BAD.into());
        }
    }
    if last.is_empty() {
        return Err(BAD.into());
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_exact_reconciled_cells_can_reach_office() {
        let table = format!("{HEADER}\n0001\t12.34\t13.34\t-1.00\tvariance\nA\t\t\t\tduplicate\nA1\t0.00\t0.00\t0.00\tmatched\nB\t-1.23\t\t\tstatement_only\nb.x_y-1\t\t9999999999999.99\t\tledger_only\n");
        check(&table).unwrap();
        for marker in [
            "=1+1",
            "+1",
            "@a",
            "-a",
            " a",
            "'a",
            "a\t1",
            "a\n",
            "a_x003D_1",
            "a\u{feff}",
        ] {
            assert!(check(&table.replace("0001", marker)).is_err());
        }
        for amount in [
            "-0.00",
            "1e12",
            "1.011",
            "+1.23",
            "=1+1",
            "01.22",
            "10000000000000.00",
        ] {
            assert!(check(&table.replace("-1.23", amount)).is_err());
        }
        for (from, to) in [
            ("-1.00", "1.00"),
            ("variance", "matched"),
            ("duplicate", "ledger_only"),
            ("0001", "A"),
            ("0001", "z"),
            ("A1", "A"),
            ("reference", "column"),
        ] {
            assert!(check(&table.replace(from, to)).is_err());
        }
        assert!(check(table.trim_end()).is_err());
        let rows: String = (0..100)
            .map(|i| format!("{i:03}\t\t\t\tduplicate\n"))
            .collect();
        check(&format!("{HEADER}\n{rows}")).unwrap();
        assert!(check(&format!("{HEADER}\n{rows}100\t\t\t\tduplicate\n")).is_err());
    }
}
