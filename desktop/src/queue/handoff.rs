// SPDX-License-Identifier: MIT
//! Session-local result journal. Revisions can order tasks but can never
//! authorize an action. No result text, paths, task text or keys reach disk.
use super::*;
use crate::{dispatch::read_output, Task};
use std::collections::BTreeMap;
mod evidence;
pub(crate) mod export;
pub(crate) mod transfer;
use evidence::Observation;
#[cfg(test)]
mod tests;

const BAD: &str = "This task or result changed. Review the current plan and result again.";
const SCOPE: &str = "This result does not match the task or its approved order.";
const STOPPED: &str = "Task handoff stopped.";
const POLICY: &str =
    "queue.handoff.v1/local/one-observation/explicit-acceptance/no-content-no-grant";
const LIMIT: usize = 128;

fn check(condition: bool) -> Result<()> {
    if condition {
        Ok(())
    } else {
        Err(BAD.into())
    }
}
fn running(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        return Err(STOPPED.into());
    }
    Ok(())
}

#[derive(Deserialize, Clone, Copy, PartialEq, Eq, Serialize)]
enum Input {
    #[serde(rename = "calculator_result")]
    Calculator,
}
fn link<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Input>, D::Error> {
    Input::deserialize(d).map(Some)
}

#[derive(Deserialize, Clone, PartialEq, Eq, Serialize)]
#[serde(deny_unknown_fields)]
pub struct Row {
    tool: String,
    subject: String,
    count: usize,
    after: Option<usize>,
    #[serde(
        default,
        deserialize_with = "link",
        skip_serializing_if = "Option::is_none"
    )]
    input: Option<Input>,
}
impl Row {
    fn commitment(&self, slot: usize) -> Result<String> {
        // Previous research rows used count=1 for every request. Never
        // reinterpret that placeholder as a verified one-abstract search.
        let domain = if matches!(self.tool.as_str(), "research" | "research_export") {
            "queue.job.v2"
        } else {
            "queue.job.v1"
        };
        bytes(&(domain, slot, self)).map(hash)
    }
    fn valid(&self, slot: usize) -> bool {
        let limit = match self.tool.as_str() {
            "launch" | "control" => 52,
            "calculator" => 25,
            "notepad" => 500,
            "office" => 5,
            "files" | "approval" | "research_export" => 240,
            "photos" => 88,
            "research" => 120,
            "local" => 160,
            "unsupported" => 0,
            _ => return false,
        };
        self.subject.chars().count()<=limit
            && !self.subject.chars().any(|c|c.is_control()||matches!(c,'\u{00ad}'|'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))
            && self.after.is_none_or(|prior|prior<slot)
            && (1..=match self.tool.as_str() {"photos"=>12, "research"=>60, _=>1}).contains(&self.count)
    }
}
#[derive(Clone)]
struct Accepted {
    anchor: Anchor,
    observation: Observation,
    seq: u64,
}
struct Revision {
    source: Option<String>,
    anchor: Anchor,
    jobs: Vec<Row>,
    accepted: BTreeMap<usize, Accepted>,
    seq: u64,
}
#[derive(Default)]
pub(crate) struct Journal {
    pending: Option<transfer::Ticket>,
    origins: BTreeMap<String, (Anchor, String)>,
    revisions: BTreeMap<String, Revision>,
    results: BTreeMap<String, Observation>,
    counter: u64,
}
impl Journal {
    pub(crate) fn revoke_result(&mut self) {
        self.pending = None;
    }
    pub(crate) fn planned(&mut self, p: &Plan) {
        if self.origins.len() >= LIMIT {
            return;
        }
        if let Ok(body) = bytes(&("queue.review.v1", &p.goal, &p.model, p.workers, &p.jobs)) {
            self.origins
                .insert(p.anchor.run.clone(), (p.anchor.clone(), hash(body)));
        }
    }
    fn next(&mut self) -> u64 {
        self.counter += 1;
        self.counter
    }
}
#[derive(Serialize)]
pub struct Revised {
    anchor: Anchor,
    source: Option<String>,
    accepted: Vec<usize>,
}
#[derive(Serialize)]
pub struct Acceptance {
    anchor: Anchor,
    revision: String,
    slot: usize,
    evidence: String,
}

fn ledger(base: &Path, prefix: &str, a: &Anchor) -> Result<Vec<Body>> {
    check(
        a.run.len() == 32
            && a.run
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f')),
    )?;
    let dir = base.join(format!("{prefix}-{}", a.run));
    directory(&dir)?;
    check(read_output(&dir.join("anchor.json"), 4096)? == bytes(a)?)?;
    verify(
        &read_output(&dir.join("receipts.jsonl"), 4 * 1024 * 1024)?,
        a,
    )
}
fn stamp(
    base: &Path,
    kind: &str,
    previous: &str,
    manifest: &Value,
    signer: Option<&str>,
    stop: &AtomicBool,
) -> Result<Anchor> {
    running(stop)?;
    directory(base)?;
    let key = identity(base)?;
    check(signer.is_none_or(|s| s == key.public_key()))?;
    let id = token();
    let dir = base.join(format!("handoff-{id}"));
    fs::create_dir(&dir).map_err(|_| BAD)?;
    directory(&dir)?;
    let document = bytes(manifest)?;
    let commitment = hash(&document);
    create(&dir.join("commitments.json"), &document)?;
    let mut chain = Chain::new(&dir.join("receipts.jsonl"), &id, &hash(token()), key)?;
    running(stop)?;
    let post = hash(bytes(&(kind, &id, &commitment, previous))?);
    chain.record(
        &commitment,
        &hash(POLICY),
        previous,
        &post,
        kind,
        "observed",
        "none",
    )?;
    let a = chain.anchor.clone();
    drop(chain);
    create(&dir.join("anchor.json"), &bytes(&a)?)?;
    confirm_stamp(base, kind, &a)?;
    running(stop)?;
    Ok(a)
}
fn confirm_stamp(base: &Path, kind: &str, a: &Anchor) -> Result<()> {
    let log = ledger(base, "handoff", a)?;
    check(log.len() == 1)?;
    let file = base
        .join(format!("handoff-{}", a.run))
        .join("commitments.json");
    let r = &log[0];
    check(
        r.tool_invocations == [kind]
            && r.policy_proof == hash(POLICY)
            && r.plan_hash == hash(read_output(&file, 65536)?)
            && r.status == "observed"
            && r.post_state_hash == hash(bytes(&(kind, &a.run, &r.plan_hash, &r.pre_state_hash))?),
    )
}
fn origin<'a>(j: &'a Journal, base: &Path, source: &Option<String>) -> Result<Option<&'a Anchor>> {
    let Some(run) = source else { return Ok(None) };
    let (anchor, post) = j.origins.get(run).ok_or(BAD)?;
    let rows = ledger(base, "queue", anchor)?;
    check(
        rows.len() == 3
            && rows[2].tool_invocations == ["queue.review"]
            && rows[2].status == "prepared"
            && rows[2].policy_proof == hash(super::POLICY)
            && rows[2].post_state_hash == *post,
    )?;
    Ok(Some(anchor))
}
fn preserve(prior: &Revision, jobs: &[Row]) -> BTreeMap<usize, Accepted> {
    let mut map = BTreeMap::new();
    for (slot, value) in &prior.accepted {
        if let Some(row) = jobs.get(*slot) {
            if prior.jobs.get(*slot) == Some(row) && row.after.is_none_or(|i| map.contains_key(&i))
            {
                map.insert(*slot, value.clone());
            }
        }
    }
    map
}
fn revise(
    base: &Path,
    j: &mut Journal,
    source: Option<String>,
    previous: Option<String>,
    jobs: Vec<Row>,
    stop: &AtomicBool,
) -> Result<Revised> {
    running(stop)?;
    check(
        (2..=6).contains(&jobs.len())
            && jobs.iter().enumerate().all(|(i, r)| {
                r.valid(i)
                    && (r.input.is_none() || transfer::eligible(&jobs, i))
                    && (r.tool != "research_export" || export::eligible(&jobs, i))
            }),
    )?;
    let initial = origin(j, base, &source)?;
    let mut accepted = BTreeMap::new();
    let mut before = initial;
    if let Some(old) = &previous {
        let current = j.revisions.get(old).ok_or(BAD)?;
        check(current.source == source)?;
        confirm_stamp(base, "queue.revision", &current.anchor)?;
        before = Some(&current.anchor);
        accepted = preserve(current, &jobs);
        for item in accepted.values() {
            confirm_stamp(base, "queue.accept", &item.anchor)?
        }
    } else {
        check(
            j.revisions.len() < LIMIT
                && (source.is_none() || !j.revisions.values().any(|r| r.source == source)),
        )?;
    }
    let pins = jobs
        .iter()
        .enumerate()
        .map(|(i, r)| r.commitment(i))
        .collect::<Result<Vec<_>>>()?;
    let inherited = accepted
        .iter()
        .map(|(i, item)| (*i, &item.anchor.final_hash))
        .collect::<Vec<_>>();
    let record = json!({"v":1,"origin":initial.map(|a|&a.final_hash),"previous":before.map(|a|&a.final_hash),
        "jobs":pins,"accepted":inherited});
    let pre = before
        .map(|a| a.final_hash.clone())
        .unwrap_or_else(|| hash("queue.manual.v1"));
    let anchor = stamp(
        base,
        "queue.revision",
        &pre,
        &record,
        before.map(|a| a.public_key.as_str()),
        stop,
    )?;
    let result = Revised {
        anchor: anchor.clone(),
        source: source.clone(),
        accepted: accepted.keys().copied().collect(),
    };
    let seq = j.next();
    if let Some(old) = previous {
        j.revisions.remove(&old);
    }
    j.pending = None;
    j.revisions.insert(
        anchor.run.clone(),
        Revision {
            source,
            anchor,
            jobs,
            accepted,
            seq,
        },
    );
    Ok(result)
}

#[tauri::command]
pub async fn queue_revision(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    source: Option<String>,
    previous: Option<String>,
    jobs: Vec<Row>,
) -> Result<Revised> {
    work(state, move |t, stop| {
        revise(&root(&app)?, &mut t.handoffs, source, previous, jobs, stop)
    })
    .await
}

fn accept(
    base: &Path,
    t: &mut Task,
    revision: String,
    slot: usize,
    evidence: String,
    stop: &AtomicBool,
    consent: impl FnOnce(&str) -> Result<()>,
) -> Result<Acceptance> {
    running(stop)?;
    let j = &t.handoffs;
    let current = j.revisions.get(&revision).ok_or(BAD)?;
    let job = current.jobs.get(slot).ok_or(BAD)?;
    let actual = j.results.get(&evidence).ok_or(SCOPE)?;
    if current.accepted.contains_key(&slot)
        || (job.subject.trim().is_empty() && job.input.is_none())
        || actual.seq <= current.seq
        || actual.anchor.public_key != current.anchor.public_key
        || !actual.matches(job)
        || actual
            .ticket
            .as_ref()
            .is_some_and(|v| v.revision != revision || v.slot != slot)
    {
        return Err(SCOPE.into());
    }
    let prior = job
        .after
        .map(|i| current.accepted.get(&i).ok_or(SCOPE))
        .transpose()?;
    if prior.is_some_and(|v| v.seq >= actual.seq) {
        return Err(SCOPE.into());
    }
    if let Some(saved) = &actual.export {
        saved.check_target(&revision, slot, prior.ok_or(SCOPE)?)?;
    }
    let verify_all = || -> Result<()> {
        running(stop)?;
        confirm_stamp(base, "queue.revision", &current.anchor)?;
        origin(j, base, &current.source)?;
        let mut dep = job.after;
        while let Some(i) = dep {
            let prior = current.accepted.get(&i).ok_or(SCOPE)?;
            confirm_stamp(base, "queue.accept", &prior.anchor)?;
            prior.observation.verify(base, t, stop)?;
            dep = current.jobs[i].after;
        }
        actual.verify(base, t, stop)?;
        if let Some(ticket) = &actual.ticket {
            ticket.confirm(base, t, stop, false)?;
        }
        running(stop)
    };
    verify_all()?;
    let subject = if let Some(ticket) = &actual.ticket {
        format!("Calculator result from task {}", ticket.source + 1)
    } else {
        job.subject.clone()
    };
    let prompt=format!("Accept this result for task {}?\n\nTask   {} · {}\nResult   {}\nReceipt   {}\n\nThis records your judgment and may unlock later reviews. It does not transfer content, run another task or grant access. The receipt verifies the operation only.",
        slot+1,job.tool,subject,actual.summary,actual.anchor.final_hash);
    consent(&prompt)?;
    verify_all()?;
    let mut record = json!({"v":1,"revision":current.anchor.final_hash,"slot":slot,
        "job":job.commitment(slot)?,"requires":prior.map(|p|&p.anchor.final_hash),
        "evidence":actual.anchor.final_hash,"observed_scope":actual.scope,"summary":hash(&actual.summary)});
    if let Some(ticket) = &actual.ticket {
        record["result"] = json!(ticket.anchor.final_hash);
    }
    let anchor = stamp(
        base,
        "queue.accept",
        &actual.anchor.final_hash,
        &record,
        Some(&current.anchor.public_key),
        stop,
    )?;
    let j = &mut t.handoffs;
    let seq = j.next();
    let observation = j.results.remove(&evidence).ok_or(BAD)?;
    j.revisions.get_mut(&revision).ok_or(BAD)?.accepted.insert(
        slot,
        Accepted {
            anchor: anchor.clone(),
            observation,
            seq,
        },
    );
    Ok(Acceptance {
        anchor,
        revision,
        slot,
        evidence,
    })
}

#[tauri::command]
pub async fn queue_accept(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    revision: String,
    slot: usize,
    evidence: String,
) -> Result<Acceptance> {
    work(state, move |t, stop| {
        accept(&root(&app)?, t, revision, slot, evidence, stop, |s| {
            permissions::approve(&app, "Accept one task result?", s, stop)
        })
    })
    .await
}
