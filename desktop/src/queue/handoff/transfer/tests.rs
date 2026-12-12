// SPDX-License-Identifier: MIT
//! Signed synthetic traces. No Windows process, app, dialog, or input.
use super::*;
use crate::windows::{notepad::preview_fixture, replay::Sample};
use std::path::PathBuf;

struct Case {
    base: PathBuf,
    t: Task,
    source: Anchor,
    revision: String,
    stop: AtomicBool,
}
impl Drop for Case {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.base);
    }
}
fn jobs() -> Vec<Row> {
    serde_json::from_value(json!([
        {"tool":"calculator","subject":"7 − 12","count":1,"after":null},
        {"tool":"notepad","subject":"","count":1,"after":0,"input":"calculator_result"}
    ]))
    .unwrap()
}

impl Case {
    fn new(wrong: bool) -> Result<Self> {
        let base = std::env::temp_dir().join(format!("qt-{}", &token()[..10]));
        fs::create_dir(&base).unwrap();
        let stop = AtomicBool::new(false);
        let mut t = Task::default();
        let revision = revise(&base, &mut t.handoffs, None, None, jobs(), &stop)?
            .anchor
            .run;
        let display:crate::windows::Display=serde_json::from_value(json!({"id":r"\\.\DISPLAY1","x":0,"y":0,"width":1440,"height":900,"primary":true,"dpi":96})).unwrap();
        t.displays.push(display.clone());
        let mut trace = Replay {
            version: 1,
            mode: "calculator".into(),
            display,
            events: vec![],
        };
        let run = token();
        let dir = base.join(format!("windows-{run}"));
        fs::create_dir(&dir).unwrap();
        let mut c = Chain::new(
            &dir.join("receipts.jsonl"),
            &run,
            &hash(token()),
            identity(&base)?,
        )?;
        let policy = hash(bytes(&(
            "calculator",
            option_env!("SWARM_HOST_SHA256"),
            "approved-once",
            &trace.display,
        ))?);
        let plan = hash(bytes(&(&policy, hash("7-12\n"), Option::<String>::None))?);
        c.record(
            &plan,
            &policy,
            &plan,
            &plan,
            "host.start",
            "prepared",
            "none",
        )?;
        let mut before = plan.clone();
        for (i, (action, digest)) in calculation("7-12")?.1.into_iter().enumerate() {
            let finished = action == "equalButton";
            let e = Sample {
                slot: 0,
                role: "Calculator".into(),
                action,
                x: 212,
                y: 78,
                elapsed_ms: i as u64,
                readback_hash: if wrong && finished { hash("5") } else { digest },
            };
            let after = e.commitment(&trace.mode, &trace.display)?;
            c.record(
                &plan,
                &policy,
                &before,
                &after,
                &format!("windows.0.Calculator.{}", e.action),
                if finished { "verified" } else { "observed" },
                "none",
            )?;
            before = after;
            trace.events.push(e);
        }
        let source = c.anchor.clone();
        drop(c);
        create(&dir.join("anchor.json"), &bytes(&source)?)?;
        create(&dir.join("desktop.json"), &bytes(&trace)?)?;
        t.windows_runs.insert(run, source.clone());
        t.handoffs.calculator("7-12", &source);
        Ok(Self {
            base,
            t,
            source,
            revision,
            stop,
        })
    }
    fn grant(&mut self, slot: usize, run: String) -> Result<Acceptance> {
        accept(
            &self.base,
            &mut self.t,
            self.revision.clone(),
            slot,
            run,
            &self.stop,
            |_| Ok(()),
        )
    }
    fn issue(&mut self) -> Result<Ticket> {
        issue(
            &self.base,
            &mut self.t,
            self.revision.clone(),
            0,
            1,
            &self.stop,
        )
    }
    fn consume(&mut self, ticket: &Ticket) -> Result<Ticket> {
        take(&mut self.t, Some(&ticket.anchor.run))?.ok_or_else(|| "missing ticket".into())
    }
    fn destination(&self, ticket: &Ticket, bad: bool) -> Result<Anchor> {
        let run = token();
        let dir = self.base.join(format!("windows-{run}"));
        let raw = preview_fixture(&self.base, &self.t, &run, ticket.clone(), "")?;
        let id = hash(&raw);
        let policy = hash(bytes(&(
            "notepad.draft.v1",
            "fresh-only",
            "no-save",
            "no-input",
            &self.t.displays[0],
            option_env!("SWARM_HOST_SHA256"),
        ))?);
        fs::create_dir(&dir).unwrap();
        create(&dir.join("plan.json"), &raw)?;
        create(&dir.join("Verified.txt"), ticket.text.as_bytes())?;
        let mut c = Chain::new(
            &dir.join("receipts.jsonl"),
            &run,
            &hash(token()),
            identity(&self.base)?,
        )?;
        let digest = hash(&ticket.text);
        let mut before = id.clone();
        for (action, status, after) in [
            ("approve", "prepared", id.clone()),
            ("open", "observed", hash("")),
            (
                "populate",
                "observed",
                if bad { hash("5") } else { digest.clone() },
            ),
            ("draft", "observed", digest.clone()),
            ("snapshot", "verified", digest),
        ] {
            c.record(
                &id,
                &policy,
                &before,
                &after,
                &format!("notepad.{action}"),
                status,
                "none",
            )?;
            before = after;
        }
        let anchor = c.anchor.clone();
        drop(c);
        create(&dir.join("anchor.json"), &bytes(&anchor)?)?;
        Ok(anchor)
    }
}

#[test]
fn linked_transfer_requires_proof_and_exact_notepad_readback() -> Result<()> {
    let mut f = Case::new(false)?;
    assert!(f.issue().is_err());
    let accepted = f.grant(0, f.source.run.clone())?;
    let ticket = f.issue()?;
    assert_eq!(ticket.acceptance, accepted.anchor.run);
    assert_eq!(ticket.text, "-5");
    let ticket = f.consume(&ticket)?;
    assert!(f.consume(&ticket).is_err());
    assert!(preview_fixture(&f.base, &f.t, &token(), ticket.clone(), "-5").is_err());
    let bad = f.destination(&ticket, true)?;
    f.t.handoffs.linked_notepad(ticket.clone(), &bad);
    assert!(f.grant(1, bad.run).is_err());
    let valid = f.destination(&ticket, false)?;
    f.t.handoffs.notepad("-5", &valid);
    assert!(f.grant(1, valid.run.clone()).is_err());
    f.t.handoffs.linked_notepad(ticket.clone(), &valid);
    f.grant(1, valid.run)?;
    assert!(f.issue().is_err());
    let commitment = fs::read_to_string(
        f.base
            .join(format!("handoff-{}/commitments.json", ticket.anchor.run)),
    )
    .unwrap();
    assert!(!commitment.contains("\"-5\""));
    Ok(())
}

#[test]
fn verified_signature_does_not_establish_correct_numeric_readback() -> Result<()> {
    let mut f = Case::new(true)?;
    f.grant(0, f.source.run.clone())?;
    assert!(f.issue().is_err());
    Ok(())
}

#[test]
fn replay_tampering_revocation_and_revision_change_fail_closed() -> Result<()> {
    let mut f = Case::new(false)?;
    f.grant(0, f.source.run.clone())?;
    let a = f.issue()?;
    f.t.revoke_previews();
    assert!(f.consume(&a).is_err());
    f.t.displays = vec![serde_json::from_value(
        json!({"id":r"\\.\DISPLAY1","x":0,"y":0,"width":1440,"height":900,"primary":true,"dpi":96}),
    )
    .unwrap()];
    let ticket = f.issue()?;
    let mut expired = ticket.clone();
    expired.issued = Instant::now() - Duration::from_millis(TTL + 1);
    assert!(expired.confirm(&f.base, &f.t, &f.stop, true).is_err());
    assert!(issue(&f.base, &mut f.t, f.revision.clone(), 1, 0, &f.stop).is_err());
    assert!(f.consume(&ticket).is_err());
    let ticket = f.issue()?;
    let r = revise(
        &f.base,
        &mut f.t.handoffs,
        None,
        Some(f.revision.clone()),
        jobs(),
        &f.stop,
    )?;
    f.revision = r.anchor.run;
    assert!(ticket.confirm(&f.base, &f.t, &f.stop, true).is_err());
    assert!(f.consume(&ticket).is_err());
    let current = f.issue()?;
    f.stop.store(true, Ordering::SeqCst);
    assert!(current.confirm(&f.base, &f.t, &f.stop, true).is_err());
    f.stop.store(false, Ordering::SeqCst);
    fs::write(
        f.base
            .join(format!("windows-{}/desktop.json", f.source.run)),
        b"{}",
    )
    .unwrap();
    assert!(current.confirm(&f.base, &f.t, &f.stop, true).is_err());
    Ok(())
}

#[test]
fn bare_placeholders_and_broader_authority_are_never_links() {
    for s in ["it", "the result", "-5", "123", " "] {
        let mut plan = jobs();
        plan[1].subject = s.into();
        assert!(!eligible(&plan, 1));
    }
    for expr in [
        "1 2+3", "1+20+3", "1e2+3", "-1+3", "2/4", "7.0+4", "7+012", "1+\n2.5",
    ] {
        assert!(expression(expr).is_none())
    }
    let mut plan = jobs();
    plan[1].input = None;
    assert!(!eligible(&plan, 1));
    assert!(serde_json::to_value(&plan[1])
        .unwrap()
        .get("input")
        .is_none());
    for bad in [json!("text"), json!({"source":0}), Value::Null] {
        let mut x = serde_json::to_value(&plan[1]).unwrap();
        x["input"] = bad;
        assert!(serde_json::from_value::<Row>(x).is_err());
    }
    let mut v = jobs();
    v[0].tool = "approval".into();
    assert!(!eligible(&v, 1));
}
