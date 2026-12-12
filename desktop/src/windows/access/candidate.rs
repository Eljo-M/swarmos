// SPDX-License-Identifier: MIT
//! Read-only lookup. A fresh UIA scan may narrow an existing selection.
//! It cannot mint a reference, stage text, approve a plan or drive input.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Scan {
    controls: Vec<Item>,
    #[serde(deserialize_with = "required_nullable")]
    matched: Option<String>,
}

fn required_nullable<'de, D: serde::Deserializer<'de>>(
    d: D,
) -> std::result::Result<Option<String>, D::Error> {
    Option::<String>::deserialize(d)
}

fn caption(label: &str) -> bool {
    label.len() <= 48
        && label
            .split(' ')
            .all(|word| !word.is_empty() && word.bytes().all(|b| b.is_ascii_alphabetic()))
        && !sensitive(label)
}

fn bind(
    s: &Snapshot,
    label: &str,
    live: &[Item],
    matched: Option<&str>,
) -> Result<Option<Control>> {
    s.lifetime.check()?;
    if !caption(label) || hash(bytes(&live)?) != s.pin {
        return Err(STALE.into());
    }
    let Some(id) = matched else { return Ok(None) };
    let mut same = s
        .controls
        .iter()
        .filter(|(_, c)| c.label.eq_ignore_ascii_case(label));
    let (opaque, c) = same.next().ok_or(STALE)?;
    if same.next().is_some() || !digest(id) || c.id != id || !live.contains(c) {
        return Err(STALE.into());
    }
    Ok(Some(c.public(opaque)))
}

pub(super) fn propose(
    app: &tauri::AppHandle,
    state: &State,
    inventory: &[Display],
    target: &str,
    label: &str,
    stop: &AtomicBool,
) -> Result<Proposal> {
    let cat = state.catalog.as_ref().ok_or(STALE)?;
    let s = state.snapshot.as_ref().ok_or(STALE)?;
    let w = cat.target(target)?;
    if s.window_id != target
        || !caption(label)
        || !s
            .controls
            .iter()
            .any(|(_, c)| c.label.eq_ignore_ascii_case(label))
    {
        return Err(STALE.into());
    }
    cat.current(inventory)?;
    s.lifetime.check()?;
    let key = hash(bytes(&(w, &s.pin, label))?);
    let (control, anchor) = read_receipt(app, "access.propose", &cat.display, &key, || {
        let input = format!("{}\n{}\n{}\n", w.id, STANDARD.encode(label), cat.display.id);
        let scan: Scan = exchange("access-propose", &cat.display, input, stop)?;
        let live = checked_controls(scan.controls, &cat.display)?;
        cat.current(inventory)?;
        if stop.load(Ordering::SeqCst) {
            return Err(STOP.into());
        }
        bind(s, label, &live, scan.matched.as_deref())
    })?;
    s.lifetime.check()?;
    cat.lifetime.check()?;
    Ok(Proposal {
        window: w.public(target),
        control,
        anchor,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn refuses_alternate_grammars() {
        assert!(caption("SHOW grid"));
        for s in [
            "",
            "Show  grid",
            " Show grid",
            "Show grid ",
            "Show\tgrid",
            "Show\u{200b} grid",
            "Show\u{a0}grid",
            "Ｓhow grid",
            "Show grid\n",
            "Send email",
        ] {
            assert!(!caption(s), "{s}");
        }
        for raw in [
            r#"{"controls":[]}"#,
            r#"{"controls":[],"matched":null,"action":"invoke"}"#,
        ] {
            assert!(serde_json::from_str::<Scan>(raw).is_err());
        }
    }

    #[test]
    fn only_existing_reference_on_unchanged_and_unique_match() -> Result<()> {
        let c = Item {
            id: hash("synthetic"),
            label: "Show grid".into(),
            role: "CheckBox".into(),
            action: "toggle".into(),
            state: "off".into(),
            x: 52,
            y: 80,
        };
        let mut live = vec![c.clone()];
        let mut s = Snapshot {
            lifetime: Lifetime::new(READ_TTL)?,
            window_id: "test".into(),
            controls: vec![("opaque".into(), c.clone())],
            pin: hash(bytes(&live)?),
        };
        let id = Some(c.id.as_str());
        assert_eq!(bind(&s, "SHOW GRID", &live, id)?.unwrap().id, "opaque");
        assert!(bind(&s, "Show grid", &live, None)?.is_none());
        assert!(bind(&s, "Show grid", &live, Some(&hash("another"))).is_err());
        assert!(bind(&s, "Show", &live, id).is_err());
        live[0].x += 1;
        assert!(bind(&s, "Show grid", &live, id).is_err());
        live[0] = c.clone();
        let mut twin = c.clone();
        twin.id = hash("twin");
        twin.label = "SHOW GRID".into();
        s.controls.push(("twin".into(), twin.clone()));
        live.push(twin);
        s.pin = hash(bytes(&live)?);
        assert!(bind(&s, "Show grid", &live, id).is_err());
        s.lifetime = Lifetime::new(0)?;
        assert!(bind(&s, "Show grid", &live, None).is_err());
        Ok(())
    }
}
