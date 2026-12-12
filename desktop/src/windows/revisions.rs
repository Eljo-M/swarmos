// SPDX-License-Identifier: MIT
//! User edits have their own provenance. They never rewrite worker output or
//! enter the timed pointer recording.
use super::*;
use crate::dispatch::Product;

pub(super) fn plain(s: &str) -> bool {
    !s.trim().is_empty() && s.encode_utf16().count()<=16000 &&
    !s.chars().any(|c|(c.is_control() && !matches!(c,'\t'|'\n')) ||
       matches!(c,'\u{061c}'|'\u{200e}'|'\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{feff}'))
}
fn checkboxes(old: &str, new: &str) -> bool {
    if old.len() != new.len()
        || old.lines().count() > 256
        || old.lines().count() != new.lines().count()
    {
        return false;
    }
    let mut fenced = false;
    for (a, b) in old.split('\n').zip(new.split('\n')) {
        if a.starts_with("\x60\x60\x60") {
            fenced = !fenced
        }
        if a == b {
            continue;
        }
        let item = |s: &str| s.starts_with("- [ ] ") || s.starts_with("- [x] ");
        if fenced || !item(a) || !item(b) || a[4..] != b[4..] {
            return false;
        }
    }
    true
}

pub(super) fn parse(encoded: &str, source: &str, tool: &str) -> Result<String> {
    let invalid = "Invalid or unapproved review change.";
    if encoded.len() > 64000 || !matches!(tool, "mail" | "checklist") {
        return Err(invalid.into());
    }
    let bytes = STANDARD.decode(encoded).map_err(|_| invalid)?;
    if STANDARD.encode(&bytes) != encoded {
        return Err(invalid.into());
    }
    let text = String::from_utf8(bytes).map_err(|_| invalid)?;
    if !plain(&text) || source == text || (tool == "checklist" && !checkboxes(source, &text)) {
        return Err(invalid.into());
    }
    Ok(text)
}

pub(super) fn preserve(
    base: &Path,
    path: &Path,
    anchor: &Anchor,
    products: &[Product],
    changes: &[(usize, String)],
) -> Result<Anchor> {
    let run = token();
    let plan = hash(bytes(&(
        "work.review.v1",
        anchor,
        changes
            .iter()
            .map(|(i, t)| (*i, &products[*i].hash, hash(t)))
            .collect::<Vec<_>>(),
    ))?);
    let policy = hash("operator-keep-edits/explicit/reviewed-txt/create-new");
    let mut chain = Chain::new(
        &path.join("review-receipts.jsonl"),
        &run,
        &hash(rand::random::<[u8; 32]>()),
        identity(base)?,
    )?;
    let mut last = anchor.final_hash.clone();
    for (slot, body) in changes {
        let digest = hash(body);
        let op = format!("operator.{}.keep", slot);
        chain.record(&plan, &policy, &last, &digest, &op, "prepared", "none")?;
        let output = path.join(format!("Reviewed-{}.txt", slot + 1));
        directory(path)?;
        let written = create(&output, body.as_bytes())
            .and_then(|_| crate::dispatch::read_output(&output, 48000));
        if !written.is_ok_and(|d| hash(d) == digest) {
            chain.record(
                &plan,
                &policy,
                &digest,
                &digest,
                &format!("{op}.verify"),
                "failed",
                "none",
            )?;
            create(&path.join("review-anchor.json"), &bytes(&chain.anchor)?)?;
            return Err("An edited copy could not be verified. Inspect saved copies.".into());
        }
        chain.record(
            &plan,
            &policy,
            &digest,
            &digest,
            &format!("{op}.verify"),
            "verified",
            "none",
        )?;
        last = digest;
    }
    let answer = chain.anchor.clone();
    drop(chain);
    verify(
        &crate::dispatch::read_output(&path.join("review-receipts.jsonl"), 128 * 1024)?,
        &answer,
    )?;
    create(&path.join("review-anchor.json"), &bytes(&answer)?)?;
    Ok(answer)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn edits_preserve_scope() {
        let old = "Title\n- [ ] One\n- [x] Two\n";
        let ok = "Title\n- [x] One\n- [ ] Two\n";
        assert_eq!(parse(&STANDARD.encode(ok), old, "checklist").unwrap(), ok);
        for bad in [
            old,
            "Title\n- [x] Two\n- [ ] One\n",
            "Title\n- [x] One\n- [ ] Two",
            "",
            "\u{202e}",
        ] {
            assert!(parse(&STANDARD.encode(bad), old, "checklist").is_err())
        }
        let fenced = "\x60\x60\x60\n- [ ] not a task\n\x60\x60\x60";
        assert!(!checkboxes(fenced, &fenced.replace("[ ]", "[x]")));
        assert!(parse(&STANDARD.encode("Edit"), old, "report").is_err());
        assert!(parse(&STANDARD.encode("Edit"), old, "mail").is_ok());
        assert!(parse(&STANDARD.encode("é".repeat(16001)), old, "mail").is_err());
        assert!(parse(&STANDARD.encode("xyz\u{0600}\u{061c}"), old, "mail").is_err());
        assert!(parse("bad+==", old, "mail").is_err());
    }
}
