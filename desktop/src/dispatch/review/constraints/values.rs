// SPDX-License-Identifier: MIT
//! Local, bounded quantity comparisons. Only clearly written decimal values,
//! unambiguous unit aliases and ordinary clock notations are normalized.
use std::collections::BTreeSet;

fn tokens(line: &str) -> Vec<&str> {
    let line = line.trim_start();
    let tail = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let mut s = if tail.len() < line.len() && (tail.starts_with(". ") || tail.starts_with(") ")) {
        &tail[2..]
    } else {
        line
    };
    let mut out = Vec::new();
    while let Some(c) = s.chars().next() {
        if c.is_whitespace() {
            s = &s[c.len_utf8()..];
            continue;
        }
        let n = if c.is_ascii_digit() {
            let tail = s.trim_start_matches(|c: char| c.is_ascii_digit());
            let tail = if let Some(frac) = tail
                .strip_prefix('.')
                .filter(|f| f.starts_with(|c: char| c.is_ascii_digit()))
            {
                frac.trim_start_matches(|c: char| c.is_ascii_digit())
            } else {
                tail
            };
            s.len() - tail.len()
        } else if c.is_alphabetic() {
            s.len() - s.trim_start_matches(char::is_alphabetic).len()
        } else {
            c.len_utf8()
        };
        // A range dash or ISO date separator is not a negative sign.
        let token = &s[..n];
        let prev = line[..line.len() - s.len()].chars().next_back();
        let next = s[n..].chars().next();
        out.push(
            if token == "-"
                && (prev.is_some_and(|p| p.is_alphanumeric())
                    || next.is_some_and(char::is_whitespace))
            {
                "–"
            } else {
                token
            },
        );
        s = &s[n..];
    }
    out
}

fn unit(token: &str) -> Option<(&'static str, i32)> {
    Some(match token {
        "mg" | "milligram" | "milligrams" => ("g", -3),
        "g" | "gram" | "grams" => ("g", 0),
        "kg" | "kilogram" | "kilograms" => ("g", 3),
        "mm" | "millimeter" | "millimeters" | "millimetre" | "millimetres" => ("m", -3),
        "cm" | "centimeter" | "centimeters" | "centimetre" | "centimetres" => ("m", -2),
        "m" | "meter" | "meters" | "metre" | "metres" => ("m", 0),
        "km" | "kilometer" | "kilometers" | "kilometre" | "kilometres" => ("m", 3),
        "ml" | "milliliters" | "millilitres" => ("l", -3),
        "l" | "liters" | "litres" | "liter" | "litre" => ("l", 0),
        "lb" | "lbs" | "pound" | "pounds" => ("lb", 0),
        "ft" | "foot" | "feet" => ("ft", 0),
        "inches" | "inch" => ("inch", 0),
        "px" | "pixels" | "pixel" => ("px", 0),
        "%" | "percent" => ("%", 0),
        "usd" | "$" => ("$", 0),
        "eur" | "€" => ("€", 0),
        "gbp" | "£" => ("£", 0),
        _ => return None,
    })
}

// Keep arbitrary-precision decimal digits. Shifting the exponent avoids
// floating-point comparisons and parsing large untrusted integers.
fn decimal(n: &str, negative: bool, scale: i32) -> String {
    let digits = n.replace('.', "");
    let digits = digits.trim_start_matches('0');
    if digits.is_empty() {
        return "0".into();
    }
    let mantissa = digits.trim_end_matches('0');
    let fraction = n.split_once('.').map_or(0, |(_, f)| f.len());
    let power = scale + (digits.len() - mantissa.len()) as i32 - fraction as i32;
    format!("{}{mantissa}e{power}", if negative { "-" } else { "" })
}
fn clock(t: &[&str]) -> Option<(String, usize)> {
    let mut hour = t.first()?.parse::<u16>().ok()?;
    if hour > 23 || t[0].len() > 2 {
        return None;
    }
    let (minute, mut used) = if let [_, ":", v, ..] = t {
        if v.len() != 2 {
            return None;
        }
        let m = v.parse::<u16>().ok()?;
        if m >= 60 {
            return None;
        }
        (m, 3)
    } else {
        (0, 1)
    };
    let period = match &t[used..] {
        [meridian @ ("am" | "pm"), ..] => {
            used += 1;
            Some(*meridian == "pm")
        }
        [p @ ("a" | "p"), ".", "m", ..] => {
            used += 3;
            Some(*p == "p")
        }
        _ => None,
    };
    if let Some(pm) = period {
        if !(1..=12).contains(&hour) {
            return None;
        }
        hour = hour % 12 + if pm { 12 } else { 0 };
    } else if used == 1 {
        return None;
    }
    Some((format!("clock:{}", hour * 60 + minute), used))
}

#[derive(Default)]
struct Facts {
    values: BTreeSet<String>,
    sizes: BTreeSet<Vec<String>>,
}
fn facts(text: &str) -> Facts {
    let mut out = Facts::default();
    for line in text.lines() {
        let all = tokens(line);
        let mut i = 0;
        while i < all.len() {
            let v = all[i];
            if !v.starts_with(|c: char| c.is_ascii_digit()) {
                if v == "noon" || v == "midnight" {
                    out.values
                        .insert(format!("clock:{}", if v == "noon" { 720 } else { 0 }));
                }
                i += 1;
                continue;
            }
            if let Some((clock, n)) = clock(&all[i..]) {
                out.values.insert(clock);
                i += n;
                continue;
            }
            let currency = all[..i]
                .last()
                .copied()
                .filter(|s| matches!(*s, "$" | "€" | "£"));
            let negative = matches!(
                all[..i - usize::from(currency.is_some())].last(),
                Some(&("-" | "−"))
            );
            let mut axes = vec![(v, None)];
            i += 1;
            while axes.len() < 3 {
                let local = all.get(i).and_then(|v| unit(v));
                let start = i + usize::from(local.is_some());
                let ["x" | "×", n, ..] = &all[start..] else {
                    break;
                };
                if !n.starts_with(|c: char| c.is_ascii_digit()) {
                    break;
                }
                if let Some(axis) = axes.last_mut() {
                    axis.1 = local;
                }
                axes.push((*n, None));
                i = start + 2;
            }
            let (kind, scale) = if let ["°", u @ ("f" | "c"), ..] = &all[i..] {
                (*u, 0)
            } else {
                currency
                    .or_else(|| all.get(i).copied())
                    .and_then(unit)
                    .unwrap_or(("", 0))
            };
            let mut size = Vec::new();
            for (x, local) in axes {
                let (kind, scale) = local.unwrap_or((kind, scale));
                let value = format!("{kind}:{}", decimal(x, negative, scale));
                out.values.insert(value.clone());
                size.push(value);
            }
            if size.len() > 1 {
                out.sizes.insert(size);
            }
        }
    }
    out
}

pub(super) fn changed(reference: &str, draft: &str) -> bool {
    let old = facts(reference);
    let new = facts(draft);
    !new.values.is_subset(&old.values)
        || (!old.sizes.is_empty() && !new.sizes.is_subset(&old.sizes))
}

pub(super) fn one_clear_time(reference: &str, draft: &str) -> bool {
    let clocks = |s: &str| {
        facts(s)
            .values
            .iter()
            .filter(|v| v.starts_with("clock:"))
            .count()
    };
    clocks(reference) == 1
        && clocks(draft) == 0
        && !super::words(draft).iter().any(|w| {
            matches!(
                *w,
                "am" | "pm" | "morning" | "evening" | "afternoon" | "o’clock" | "clock"
            ) || w.chars().any(|c| c.is_ascii_digit())
        })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn signed_measurements_units_and_clock_direction() {
        for (given, draft) in [
            ("-5 kg", "5 kg"),
            ("−5 °c", "5 °c"),
            ("5 °c", "5 °f"),
            ("5 mg", "5 g"),
            ("$40", "€40"),
            ("12 x 15 mm", "15 × 12 mm"),
            ("12 mm x 15 mm", "15 × 12 mm"),
            ("30%", "30"),
            ("5.0 kg", "50 kg"),
            ("sunday 10 am", "sunday 10 pm"),
            ("at 7:15 p.m.", "at 07:15"),
            ("12 pm", "12 am"),
            ("0.010 g", "1 mg"),
        ] {
            assert!(changed(given, draft), "{given} -> {draft}");
        }
    }
    #[test]
    fn formatting_conversions_and_list_indices() {
        for (given, draft) in [
            ("10 am", "10:00 a.m."),
            ("1:25 pm", "13:25"),
            ("12 am", "00:00"),
            ("noon", "12:00 pm"),
            ("$3.50", "3.5 usd"),
            ("12x50 mm", "1.2 × 5 cm"),
            ("12 mm × 50 mm", "1.2 cm × 5 cm"),
            ("1000 g", "1 kg"),
            ("-5.00 kg", "−5000 g"),
            ("5 percent", "5%"),
            ("cost 3-5", "cost 3–5"),
            ("bring 2 items", "1. bring 2 items\n2) leave."),
            ("12.0", "12"),
        ] {
            assert!(!changed(given, draft), "{given} -> {draft}");
        }
        assert!(changed("4:01", &"9".repeat(16000)));
    }
}
