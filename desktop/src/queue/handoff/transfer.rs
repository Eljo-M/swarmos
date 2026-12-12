// SPDX-License-Identifier: MIT
//! A typed, one-use preview, never an input grant. Only an approved numeric
//! Calculator readback is eligible. No terminal text or model output is parsed.
use super::*;
use crate::windows::{calculation, replay::Replay};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

#[cfg(test)]
mod tests;

const TTL: u64 = 120_000;
const STALE: &str = "Return to the task plan and review the Calculator result again.";

#[derive(Clone, Serialize)]
pub struct Ticket {
    pub(crate) revision: String,
    pub(crate) source: usize,
    pub(crate) slot: usize,
    evidence: String,
    acceptance: String,
    pub(crate) anchor: Anchor,
    pub(crate) text: String,
    pub(crate) expires_utc_ms: u64,
    #[serde(skip)]
    issued: Instant,
}

fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| STALE)?
        .as_millis()
        .try_into()
        .map_err(|_| STALE.into())
}

fn expression(s: &str) -> Option<String> {
    let canonical = s.trim().replace('×', "*").replace('−', "-");
    let at = canonical.find(['+', '-', '*'])?;
    let expr = format!(
        "{}{}{}",
        canonical[..at].trim_end(),
        &canonical[at..at + 1],
        canonical[at + 1..].trim_start()
    );
    calculation(&expr).ok().map(|_| expr)
}

pub(super) fn eligible(jobs: &[Row], slot: usize) -> bool {
    let Some(target) = jobs.get(slot) else {
        return false;
    };
    let Some(i) = target.after else { return false };
    i < slot
        && target.input == Some(Input::Calculator)
        && target.tool == "notepad"
        && target.subject.is_empty()
        && target.count == 1
        && jobs.get(i).is_some_and(|row| {
            row.tool == "calculator"
                && row.input.is_none()
                && row.count == 1
                && expression(&row.subject).is_some()
        })
}

fn readback(base: &Path, expr: &str, a: &Anchor) -> Result<String> {
    let receipts = ledger(base, "windows", a)?;
    let file = base.join(format!("windows-{}/desktop.json", a.run));
    let trace: Replay =
        serde_json::from_slice(&read_output(&file, 512 * 1024)?).map_err(|_| BAD)?;
    trace.verify(&receipts)?;
    let (value, expected) = calculation(expr)?;
    let head = receipts.first().ok_or(BAD)?;
    let policy = hash(bytes(&(
        "calculator",
        option_env!("SWARM_HOST_SHA256"),
        "approved-once",
        &trace.display,
    ))?);
    let payload = |input: String| bytes(&(&policy, hash(input), Option::<String>::None)).map(hash);
    check(
        head.policy_proof == policy
            && (head.plan_hash == payload(format!("{expr}\n"))?
                || head.plan_hash == payload(format!("{expr}\n{}\n", trace.display.id))?),
    )?;
    check(
        trace.mode == "calculator"
            && trace.events.len() == expected.len()
            && trace
                .events
                .iter()
                .zip(&expected)
                .all(|(e, (button, digest))| {
                    e.slot == 0
                        && e.role == "Calculator"
                        && e.action == *button
                        && e.readback_hash == *digest
                }),
    )?;
    Ok(value)
}

struct InputProof<'a> {
    rev: &'a Revision,
    prior: &'a Accepted,
    text: String,
}
impl InputProof<'_> {
    fn manifest(&self, source: usize, slot: usize, expiry: u64) -> Result<Value> {
        Ok(json!({
            "v":1,"revision":self.rev.anchor.final_hash,"source":source,"slot":slot,
            "evidence":self.prior.observation.anchor.final_hash,
            "acceptance":self.prior.anchor.final_hash,
            "job":hash(bytes(&("queue.job.v1",slot,&self.rev.jobs[slot]))?),
            "value":hash(&self.text),"expires_utc_ms":expiry
        }))
    }
}

fn resolve<'a>(
    base: &Path,
    t: &'a Task,
    revision: &str,
    source: usize,
    slot: usize,
    stop: &AtomicBool,
) -> Result<InputProof<'a>> {
    running(stop)?;
    let j = &t.handoffs;
    let rev = j.revisions.get(revision).ok_or(STALE)?;
    check(
        eligible(&rev.jobs, slot)
            && rev.jobs[slot].after == Some(source)
            && !rev.accepted.contains_key(&slot),
    )?;
    confirm_stamp(base, "queue.revision", &rev.anchor)?;
    origin(j, base, &rev.source)?;
    let prior = rev.accepted.get(&source).ok_or(SCOPE)?;
    let mut dep = Some(source);
    while let Some(i) = dep {
        let a = rev.accepted.get(&i).ok_or(SCOPE)?;
        check(
            a.observation.matches(&rev.jobs[i])
                && a.anchor.public_key == rev.anchor.public_key
                && a.observation.anchor.public_key == rev.anchor.public_key,
        )?;
        confirm_stamp(base, "queue.accept", &a.anchor)?;
        a.observation.verify(base, t, stop)?;
        dep = rev.jobs[i].after;
    }
    let evidence = &prior.observation.anchor;
    check(bytes(t.windows_runs.get(&evidence.run).ok_or(STALE)?)? == bytes(evidence)?)?;
    let expr = expression(&rev.jobs[source].subject).ok_or(SCOPE)?;
    let text = readback(base, &expr, evidence)?;
    running(stop)?;
    Ok(InputProof { rev, prior, text })
}

impl Ticket {
    pub(super) fn verify_destination(&self, raw: &[u8], rows: &[Body]) -> Result<()> {
        let plan: Value = serde_json::from_slice(raw).map_err(|_| BAD)?;
        let display: crate::windows::Display =
            serde_json::from_value(plan["display"].clone()).map_err(|_| BAD)?;
        let digest = hash(&self.text);
        let id = hash(raw);
        let policy = hash(bytes(&(
            "notepad.draft.v1",
            "fresh-only",
            "no-save",
            "no-input",
            &display,
            option_env!("SWARM_HOST_SHA256"),
        ))?);
        check(
            matches!(rows.len(), 5 | 6)
                && plan["version"] == "notepad.draft.v1"
                && plan["run"] == rows[0].run
                && plan["result"] == self.anchor.final_hash
                && plan["text"] == digest
                && plan["expires_utc_ms"] == self.expires_utc_ms,
        )?;
        let mut expected = vec![
            ("approve", "prepared", id.clone()),
            ("open", "observed", hash("")),
            ("populate", "observed", digest.clone()),
        ];
        if rows.len() == 6 {
            expected.push(("show", "observed", rows[3].post_state_hash.clone()));
        }
        expected.push(("draft", "observed", digest.clone()));
        expected.push(("snapshot", "verified", digest));
        let mut before = &id;
        for (r, (action, status, after)) in rows.iter().zip(expected) {
            check(
                r.plan_hash == id
                    && r.policy_proof == policy
                    && r.rollback_pointer == "none"
                    && r.tool_invocations == [format!("notepad.{action}")]
                    && r.status == status
                    && &r.pre_state_hash == before
                    && r.post_state_hash == after,
            )?;
            before = &r.post_state_hash;
        }
        Ok(())
    }
    pub(super) fn verify_stamp(&self, base: &Path) -> Result<()> {
        confirm_stamp(base, "queue.result", &self.anchor)
    }
    pub(crate) fn confirm(
        &self,
        base: &Path,
        t: &Task,
        stop: &AtomicBool,
        fresh: bool,
    ) -> Result<()> {
        let p = resolve(base, t, &self.revision, self.source, self.slot, stop)?;
        let expected = bytes(&p.manifest(self.source, self.slot, self.expires_utc_ms)?)?;
        let doc = base.join(format!("handoff-{}/commitments.json", self.anchor.run));
        self.verify_stamp(base)?;
        check(
            p.prior.anchor.run == self.acceptance
                && p.prior.observation.anchor.run == self.evidence
                && p.rev.anchor.public_key == self.anchor.public_key
                && self.text == p.text
                && read_output(&doc, 65536)? == expected,
        )?;
        if fresh {
            let wall = now()?;
            if self.issued.elapsed() >= Duration::from_millis(TTL)
                || self.expires_utc_ms <= wall
                || self.expires_utc_ms > wall.saturating_add(TTL)
            {
                return Err(STALE.into());
            }
        }
        running(stop)
    }
}

fn issue(
    base: &Path,
    t: &mut Task,
    revision: String,
    source: usize,
    slot: usize,
    stop: &AtomicBool,
) -> Result<Ticket> {
    t.handoffs.pending = None;
    t.notepad_pending = None;
    let p = resolve(base, t, &revision, source, slot, stop)?;
    let issued = Instant::now();
    let expires_utc_ms = now()?.checked_add(TTL).ok_or(STALE)?;
    let anchor = stamp(
        base,
        "queue.result",
        &p.prior.anchor.final_hash,
        &p.manifest(source, slot, expires_utc_ms)?,
        Some(&p.rev.anchor.public_key),
        stop,
    )?;
    let ticket = Ticket {
        revision,
        source,
        slot,
        evidence: p.prior.observation.anchor.run.clone(),
        acceptance: p.prior.anchor.run.clone(),
        anchor,
        text: p.text,
        expires_utc_ms,
        issued,
    };
    ticket.confirm(base, t, stop, true)?;
    t.handoffs.pending = Some(ticket.clone());
    Ok(ticket)
}

/// Consume on the first preview attempt. A normal draft also cancels the pending link.
pub(crate) fn take(t: &mut Task, run: Option<&str>) -> Result<Option<Ticket>> {
    let pending = t.handoffs.pending.take();
    match run {
        None => Ok(None),
        Some(id) => pending
            .filter(|v| v.anchor.run == id)
            .map(Some)
            .ok_or_else(|| STALE.into()),
    }
}

#[tauri::command]
pub async fn queue_result(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    revision: String,
    source: usize,
    slot: usize,
) -> Result<Ticket> {
    work(state, move |t, stop| {
        issue(&root(&app)?, t, revision, source, slot, stop)
    })
    .await
}
