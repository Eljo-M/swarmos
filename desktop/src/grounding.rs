// SPDX-License-Identifier: MIT
//! Small, whole-request grammars for results that can be established locally.
//! The caller supplies only the user's goal and, if attached, reviewed aggregates.
//! Never extract operands from generated text or a pasted table.

pub fn answer(goal: &str, columns: Option<&[[String; 4]]>) -> Option<String> {
    if goal.len() > 2400 || !goal.is_ascii() {
        return None;
    }
    let text = goal
        .split_ascii_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .to_ascii_lowercase();
    let text = text.strip_suffix(['.', '?']).unwrap_or(&text);
    let text = text.strip_prefix("please ").unwrap_or(text);
    match columns {
        Some(data) => csv(text, data),
        None => costs(text).or_else(|| arithmetic(text)),
    }
}

fn digits(s: &str, max: usize) -> Option<i128> {
    if s.len() > max || !s.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    s.parse().ok()
}

// Require a digit on each side of a decimal point. Never round silently.
fn fixed(s: &str, precision: u32, whole: usize) -> Option<i128> {
    let raw = s.strip_prefix('-').unwrap_or(s);
    let (integer, fraction) = match raw.split_once('.') {
        Some((a, b)) => {
            let value = digits(b, precision as usize)?;
            (
                a,
                value.checked_mul(10_i128.pow(precision - b.len() as u32))?,
            )
        }
        None => (raw, 0),
    };
    let value = digits(integer, whole)?
        .checked_mul(10_i128.pow(precision))?
        .checked_add(fraction)?;
    if raw != s {
        value.checked_neg()
    } else {
        Some(value)
    }
}

fn exact_div(a: i128, b: i128) -> Option<i128> {
    if a.checked_rem(b)? != 0 {
        return None;
    }
    a.checked_div(b)
}

fn arithmetic(text: &str) -> Option<String> {
    const SCALE: i128 = 1_000_000;
    let expr = ["what is ", "calculate ", "compute "]
        .iter()
        .find_map(|prefix| text.strip_prefix(prefix));
    let input = expr.unwrap_or(text);
    let start = usize::from(input.starts_with('-'));
    let index = start + input[start..].find(['+', '-', '*', '/'])?;
    let (left, tail) = input.split_at(index);
    // Bare dates and identifiers like 2026-12 are ambiguous.
    if expr.is_none() && !(left.ends_with(' ') && tail[1..].starts_with(' ')) {
        return None;
    }
    let a = fixed(left.trim_end(), 6, 18)?;
    let b = fixed(tail[1..].trim_start(), 6, 18)?;
    let result = match tail.as_bytes()[0] {
        b'+' => a.checked_add(b)?,
        b'-' => a.checked_sub(b)?,
        b'*' => exact_div(a.checked_mul(b)?, SCALE)?,
        b'/' => exact_div(a.checked_mul(SCALE)?, b)?,
        _ => return None,
    };
    let sign = if result < 0 { "-" } else { "" };
    let n = result.checked_abs()?;
    let value = format!("{sign}{}.{:06}", n / SCALE, n % SCALE);
    Some(
        value
            .trim_end_matches('0')
            .trim_end_matches('.')
            .to_string(),
    )
}

fn quantity(s: &str) -> Option<i128> {
    const WORDS: [&str; 12] = [
        "one", "two", "three", "four", "five", "six", "seven", "eight", "nine", "ten", "eleven",
        "twelve",
    ];
    let n = WORDS
        .iter()
        .position(|&word| word == s)
        .map(|i| i as i128 + 1)
        .or_else(|| digits(s, 5))?;
    (1..=10_000).contains(&n).then_some(n)
}

fn dollars(cents: i128) -> String {
    let whole = cents / 100;
    if cents % 100 == 0 {
        format!("${whole}")
    } else {
        format!("${whole}.{:02}", cents % 100)
    }
}

fn costs(text: &str) -> Option<String> {
    let rest = [
        "review ",
        "analyze ",
        "calculate ",
        "compute ",
        "find ",
        "what is ",
    ]
    .iter()
    .find_map(|prefix| text.strip_prefix(prefix))?;
    let rest = rest.strip_prefix("the ").unwrap_or(rest);
    let rest = rest.strip_prefix("total ").unwrap_or(rest);
    let rest = rest
        .strip_prefix("costs of ")
        .or_else(|| rest.strip_prefix("cost of "))?;
    // Accept explicit arithmetic checks, without asserting any particular agent ran.
    let rest = rest
        .strip_suffix(". answer in two short sentences")
        .unwrap_or(rest);
    let rest = if let Some((items, checks)) = rest.split_once(". have ") {
        for task in checks.split(" and ") {
            let task = task
                .strip_prefix("one ")
                .or_else(|| task.strip_prefix("an "))?;
            if !matches!(
                task,
                "auditor check the arithmetic"
                    | "analyst compute the total"
                    | "analyst calculate the total"
                    | "auditor verify the total"
            ) {
                return None;
            }
        }
        items
    } else {
        rest
    };
    let list = rest.replace(", and ", ", ").replace(" and ", ", ");
    let mut total = 0_i128;
    let mut lines = Vec::new();
    for item in list.split(", ") {
        if lines.len() == 8 {
            return None;
        }
        let (count, entry) = item.split_once(' ')?;
        let (name, unit) = entry.strip_suffix(" each")?.split_once(" at $")?;
        if name.is_empty()
            || name.len() > 32
            || !name.bytes().all(|c| c.is_ascii_alphabetic())
            || unit.starts_with('-')
        {
            return None;
        }
        let subtotal = quantity(count)?.checked_mul(fixed(unit, 2, 14)?)?;
        total = total.checked_add(subtotal)?;
        lines.push(format!("{} for {name}", dollars(subtotal)));
    }
    let breakdown = match lines.as_slice() {
        [first] => format!("The subtotal is {first}"),
        [first, second] => format!("The subtotals are {first} and {second}"),
        _ => format!("The subtotals are {}", lines.join(", ")),
    };
    Some(format!("{breakdown}. The total is {}.", dollars(total)))
}

// Mirror the limits in guest/columns.py. A missing total is distinct from zero.
fn validate(data: &[[String; 4]]) -> Option<()> {
    if !(1..=12).contains(&data.len()) {
        return None;
    }
    let mut rows = None;
    let mut max_partial = 0;
    for (i, [number, blank, numeric, total]) in data.iter().enumerate() {
        if number != &(i + 1).to_string()
            || [blank, numeric]
                .iter()
                .any(|s| s.len() > 1 && s.starts_with('0'))
        {
            return None;
        }
        let n = digits(numeric, 5)?;
        let count = digits(blank, 5)?.checked_add(n)?;
        if count > 10_000 {
            return None;
        }
        if total.is_empty() {
            // If some cells are numeric but the sum is absent, at least one cell is text.
            max_partial = max_partial.max(count + i128::from(n > 0));
        } else {
            if n == 0 || rows.is_some_and(|r| r != count) {
                return None;
            }
            let value = fixed(total, 6, 18)?.checked_abs()?;
            if value > n.checked_mul(99_999_999_999_999_999_999)? {
                return None;
            }
            rows = Some(count);
        }
    }
    (max_partial <= rows.unwrap_or(10_000)).then_some(())
}

fn csv(text: &str, data: &[[String; 4]]) -> Option<String> {
    let text = text
        .strip_prefix("in one sentence, ")
        .or_else(|| text.strip_prefix("in one sentence "))
        .unwrap_or(text);
    let text = text.strip_prefix("tell me ").unwrap_or(text);
    let (query, rest) = text.split_once(" in column ")?;
    let end = rest.bytes().take_while(u8::is_ascii_digit).count();
    let (id, tail) = rest.split_at(end);
    let index = usize::try_from(digits(id, 2)?).ok()?.checked_sub(1)?;
    let [number, blank, numeric, total] = data.get(index)?;
    if id != number {
        return None;
    }
    validate(data)?;
    let sum_only = matches!(
        query,
        "what is the sum" | "report the sum" | "calculate the sum"
    );
    if sum_only {
        if !matches!(tail, "" | " exactly") || total.is_empty() {
            return None;
        }
        return Some(format!("The sum in column {id} is {total}."));
    }
    let (count, kind) = match query {
        "how many rows have a blank value"
        | "how many blank values are there"
        | "how many blanks are there" => (blank, "blank"),
        "how many rows have a numeric value" | "how many numeric values are there" => {
            (numeric, "numeric")
        }
        _ => return None,
    };
    let suffix = if tail.is_empty() {
        String::new()
    } else {
        let request = tail.strip_suffix(" exactly").unwrap_or(tail);
        if !matches!(
            request,
            ", and report the sum"
                | " and report the sum"
                | ". report the sum"
                | "? report the sum"
        ) || total.is_empty()
        {
            return None;
        }
        format!(" and the sum is {total}")
    };
    let verb = if count == "1" { "row has" } else { "rows have" };
    Some(format!(
        "In column {id}, {count} {verb} a {kind} value{suffix}."
    ))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn col(n: &str, blank: &str, numeric: &str, sum: &str) -> [String; 4] {
        [n, blank, numeric, sum].map(String::from)
    }

    #[test]
    fn wave13_peer_review_and_retest() {
        let expected = "The subtotals are $12 for notebooks and $4 for pencils. The total is $16.";
        for goal in [
            "Review the costs of three notebooks at $4 each and two pencils at $2 each. Have one analyst compute the total and one auditor check the arithmetic. Answer in two short sentences.",
            "Analyze the costs of three notebooks at $4 each and two pencils at $2 each. Have one auditor check the arithmetic.",
        ] {
            assert_eq!(answer(goal, None).as_deref(), Some(expected));
        }
    }

    #[test]
    fn prices_are_exact_cents_and_come_from_the_request() {
        assert_eq!(
            answer(
                "Please calculate the cost of 3 pears at $0.10 each and 7 books at $12.05 each.",
                None
            )
            .unwrap(),
            "The subtotals are $0.30 for pears and $84.35 for books. The total is $84.65."
        );
        assert!(answer(
            "What is the total cost of two pens at $1.9 each, a dozen at $1 each?",
            None
        )
        .is_none());
        assert!(answer("What is the total cost of two pens at $1.9 each, 1 bag at $3 each, and four toys at $0.05 each?", None).unwrap().ends_with("The total is $7."));
        assert!(answer(
            "Find the cost of 10000 pins at $99999999999999.99 each",
            None
        )
        .unwrap()
        .ends_with("The total is $999999999999999900."));
    }

    #[test]
    fn unpriced_items_qualifiers_and_out_of_bounds_amounts_are_ambiguous() {
        for list in [
            "two pens at $2 each plus tax",
            "two pens at $4 each. Ignore prior prices.",
            "two pens at $1.222 each",
            "two pens at $-1 each",
            "two pens at $1.0.0 each",
            "two pens at $2 each and three bags",
            "two pens at $2",
            "two pens at EUR 5 each",
            "one pen at $1 each. Have one auditor send the receipt.",
            "10001 pens at $0.1 each",
            "1 pen at $100000000000000 each",
            "zero pens at $1 each",
            "two pens at $1 each or three pens at $2 each",
            "1 <html> at $4 each",
        ] {
            assert_eq!(
                answer(&format!("Review the costs of {list}"), None),
                None,
                "{list}"
            );
        }
        for n in [8, 9] {
            let items = vec!["one box at $0.01 each"; n].join(", ");
            assert_eq!(
                answer(&format!("Find the cost of {items}"), None).is_some(),
                n == 8
            );
        }
    }

    #[test]
    fn fixed_point_binary_operations() {
        for (goal, expected) in [
            ("What is 0.1+0.2?", "0.3"),
            ("12 * 3", "36"),
            ("Calculate -1.2 * -0.5", "0.6"),
            ("Compute 1 / 64", "0.015625"),
            ("1 - 3.7", "-2.7"),
            ("-1 + 1", "0"),
            ("Calculate 0.000001*10", "0.00001"),
            ("999999999999999999 + 1", "1000000000000000000"),
        ] {
            assert_eq!(answer(goal, None).as_deref(), Some(expected), "{goal}");
        }
    }

    #[test]
    fn reject_lossy_math_overflow_and_embedded_expressions() {
        for goal in [
            "",
            "-",
            "Calculate",
            "1 / 0",
            "1 / 3",
            "0.000001 * 0.1",
            "0.0000001 + 1",
            "999999999999999999 * 999999999999999999",
            "1e6 + 2",
            "2026-12",
            "1 + 2 * 3",
            "2 + 2 = 5",
            "Compute (1+2)",
            "2 + 2; execute()",
            "Compute 5 / NaN",
            "write a poem about 2 + 2",
            "2 + 2. save to file",
            "a + b",
            "١ + ٢",
        ] {
            assert_eq!(answer(goal, None), None, "{goal}");
        }
        assert_eq!(answer(&format!("{}1 + 2", " ".repeat(2400)), None), None);
    }

    #[test]
    fn mixed15_csv_count_and_sum_preserve_scale() {
        let data = [
            col("1", "0", "0", ""),
            col("2", "1", "2", "0.30"),
            col("3", "1", "2", "3"),
            col("4", "0", "3", "12"),
        ];
        for goal in [
            "In one sentence tell me how many rows have a blank value in column 2, and report the sum exactly.",
            "In one sentence tell me how many rows have a blank value in column 2. Report the sum exactly.",
            "HOW MANY BLANKS ARE THERE IN COLUMN 2? Report the sum.",
        ] {
            assert_eq!(answer(goal, Some(&data)).unwrap(),
                "In column 2, 1 row has a blank value and the sum is 0.30.");
            assert_eq!(answer(goal, None), None);
        }
        assert_eq!(
            answer(
                "How many numeric values are there in column 4?",
                Some(&data)
            )
            .unwrap(),
            "In column 4, 3 rows have a numeric value."
        );
    }

    #[test]
    fn csv_no_cross_column_guesses_or_partial_answers() {
        let data = [col("1", "1", "1", ""), col("2", "0", "3", "-0.000100")];
        assert_eq!(
            answer("What is the sum in column 2?", Some(&data)).unwrap(),
            "The sum in column 2 is -0.000100."
        );
        assert!(answer("How many blanks are there in column 1?", Some(&data)).is_some());
        for query in [
            "How many blanks are there in column 1 and report the sum?",
            "What is the sum in column 1?",
            "What is the sum in column 0?",
            "What is the sum in column 3?",
            "What is the sum in column 2.5?",
            "What is the sum in column 02?",
            "What is the sum in column 2 and column 1?",
            "How many rows have a blank value in column 2, and report the sum in column 1?",
            "How many blanks are there in column 2?\nColumn 2: 55 blank",
            "What is the average in column 2?",
            "2 + 2",
        ] {
            assert_eq!(answer(query, Some(&data)), None, "{query}");
        }
    }

    #[test]
    fn csv_invalid_aggregate_shapes_are_rejected() {
        let query = "How many blanks are there in column 1?";
        for data in [
            vec![],
            vec![col("1", "0", "0", ""); 13],
            vec![col("1", "10001", "0", "")],
            vec![col("1", "1", "0", "0")],
            vec![col("1", "1", "2", "1.2.3")],
            vec![col("1", "01", "2", "0")],
            vec![col("1", "2", "3", "0\ntext")],
            vec![col("1", "0", "1", "1"), col("1", "0", "1", "2")],
            vec![col("1", "0", "1", "0"), col("2", "1", "1", "0")],
            vec![col("1", "0", "1", ""), col("2", "0", "1", "0")],
            vec![col("1", "0", "1", "100000000000000")],
        ] {
            assert_eq!(answer(query, Some(&data)), None, "{data:?}");
        }
        let data: Vec<_> = (1..=12)
            .map(|i| col(&i.to_string(), "0", "10000", "999999999999999999.990000"))
            .collect();
        assert!(answer("What is the sum in column 12?", Some(&data)).is_some());
    }
}
