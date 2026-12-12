// SPDX-License-Identifier: MIT
//! An accepted collection may feed the local three-file exporter only. A
//! model can suggest a row but cannot choose the run, files or source IDs.
use super::*;
use crate::{research::Collection, research_export::Done};
use std::sync::Arc;

#[derive(Clone, Deserialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Binding {
    revision: String,
    slot: usize,
}

#[derive(PartialEq, Eq)]
pub(crate) struct Bound {
    link: Binding,
    row: Row,
    source_run: String,
    source_hash: String,
    acceptance: String,
    count: usize,
}

#[derive(Clone)]
pub(super) struct Record {
    bound: Arc<Bound>,
    saved: Arc<Done>,
}

pub(super) fn eligible(jobs: &[Row], slot: usize) -> bool {
    jobs.get(slot).is_some_and(|target| {
        target.tool == "research_export"
            && target.count == 1
            && target.input.is_none()
            && target
                .after
                .is_some_and(|p| p < slot && jobs[p].tool == "research")
    })
}

fn selection(source: &Collection, ids: &[usize]) -> Result<()> {
    check(
        source.complete
            && source.abstracts == source.requested
            && (1..=60).contains(&source.requested)
            && source.sources.len() == source.requested
            && source.metadata_only == 0
            && ids.len() == source.requested
            && source
                .sources
                .iter()
                .zip(ids)
                .enumerate()
                .all(|(index, (s, id))| *id == index + 1 && s.id == *id && s.kind == "abstract"),
    )
}

impl Binding {
    pub(crate) fn bind(
        self,
        base: &Path,
        t: &Task,
        run: &str,
        ids: &[usize],
        stop: &AtomicBool,
    ) -> Result<Bound> {
        running(stop)?;
        let j = &t.handoffs;
        let revision = j.revisions.get(&self.revision).ok_or(SCOPE)?;
        let slot = self.slot;
        check(eligible(&revision.jobs, slot) && !revision.accepted.contains_key(&slot))?;
        confirm_stamp(base, "queue.revision", &revision.anchor)?;
        origin(j, base, &revision.source)?;
        let row = &revision.jobs[slot];
        check(!row.subject.trim().is_empty())?;
        let index = row.after.ok_or(SCOPE)?;
        let parent = revision.accepted.get(&index).ok_or(SCOPE)?;
        let anchor = &parent.observation.anchor;
        check(anchor.run == run && anchor.public_key == revision.anchor.public_key)?;
        let source = t.research.get(run)?;
        selection(source, ids)?;
        locators(base, source, LocatorMode::CheckExisting)?;
        let mut prior = Some(index);
        while let Some(i) = prior {
            let previous = revision.accepted.get(&i).ok_or(SCOPE)?;
            confirm_stamp(base, "queue.accept", &previous.anchor)?;
            check(previous.observation.matches(&revision.jobs[i]))?;
            previous.observation.verify(base, t, stop)?;
            prior = revision.jobs[i].after;
        }
        running(stop)?;
        Ok(Bound {
            link: self,
            row: row.clone(),
            source_run: run.into(),
            source_hash: anchor.final_hash.clone(),
            acceptance: parent.anchor.final_hash.clone(),
            count: source.requested,
        })
    }
}

enum LocatorMode {
    CheckExisting,
    Publish,
    Verify,
}

// The signed collection stays in the session. This redacted projection only
// accompanies a linked export, after the operator approves all local writes.
fn locators(base: &Path, source: &Collection, mode: LocatorMode) -> Result<()> {
    directory(base)?;
    check(source.run == source.anchor.run)?;
    let log = ledger(base, "research", &source.anchor)?;
    check(log.len() == 5 && log[4].tool_invocations == ["research.collection"])?;
    let dir = base.join(format!("research-{}", source.run));
    let path = dir.join("locators.json");
    let refs = source
        .sources
        .iter()
        .map(|s| {
            json!({"id":s.id,"provider":s.provider,"doi":s.doi,
        "kind":s.kind,"locator":s.locator,"digest":s.digest})
        })
        .collect::<Vec<_>>();
    let data = bytes(&json!({"anchor":source.anchor,"providers":source.providers,
        "retrieved_utc_ms":source.retrieved_utc_ms,"topic":source.query,
        "requested":source.requested,"abstracts":source.abstracts,
        "metadata_only":source.metadata_only,"complete":source.complete,"locators":refs,
        "note":"Redacted locator list. Chain verifies response and projection commitments. Reproducing the full projection requires the original responses."}))?;
    match fs::symlink_metadata(&path) {
        Ok(_) => (),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => match mode {
            LocatorMode::CheckExisting => return Ok(()),
            LocatorMode::Publish => {
                directory(&dir)?;
                create(&path, &data)?;
            }
            LocatorMode::Verify => return Err(BAD.into()),
        },
        Err(_) => return Err(BAD.into()),
    }
    check(read_output(&path, 256 * 1024)? == data)
}

impl Bound {
    pub(crate) fn confirm(
        &self,
        base: &Path,
        t: &Task,
        run: &str,
        ids: &[usize],
        stop: &AtomicBool,
    ) -> Result<()> {
        check(self.link.clone().bind(base, t, run, ids, stop)? == *self)
    }
    pub(crate) fn publish(
        self,
        base: &Path,
        t: &mut Task,
        done: &Done,
        stop: &AtomicBool,
    ) -> Result<()> {
        let source = t.research.get(&self.source_run)?;
        self.confirm(
            base,
            t,
            &self.source_run,
            &(1..=self.count).collect::<Vec<_>>(),
            stop,
        )?;
        done.queue_verify(base, source)?;
        running(stop)?;
        locators(base, source, LocatorMode::Publish)?;
        let record = Record {
            bound: Arc::new(self),
            saved: Arc::new(done.clone()),
        };
        record.verify(base, t, stop)?;
        t.handoffs.record_export(record)
    }
}

impl Record {
    pub(super) fn anchor(&self) -> &Anchor {
        self.saved.queue_anchor()
    }
    pub(super) fn matches(&self, job: &Row) -> bool {
        job == &self.bound.row
    }
    pub(super) fn scope(&self) -> String {
        hash(format!(
            "queue.result.v2/research_export/{}/{}",
            self.bound.source_hash,
            hash(&self.bound.row.subject)
        ))
    }
    pub(super) fn summary(&self) -> String {
        format!("Study.pdf, Briefing.pptx and Evidence.xlsx passed readback for all {} accepted abstracts. Check citations and conclusions separately.",self.bound.count)
    }
    pub(super) fn check_target(
        &self,
        revision: &str,
        slot: usize,
        parent: &Accepted,
    ) -> Result<()> {
        check(
            self.bound.link.revision == revision
                && self.bound.link.slot == slot
                && self.bound.acceptance == parent.anchor.final_hash
                && self.bound.source_hash == parent.observation.anchor.final_hash
                && self.bound.source_run == parent.observation.anchor.run,
        )
    }
    pub(super) fn verify(&self, base: &Path, t: &Task, stop: &AtomicBool) -> Result<()> {
        running(stop)?;
        let source = t.research.get(&self.bound.source_run)?;
        check(
            source.anchor.final_hash == self.bound.source_hash
                && source.requested == self.bound.count,
        )?;
        locators(base, source, LocatorMode::Verify)?;
        self.saved.queue_verify(base, source)?;
        running(stop)
    }
}
