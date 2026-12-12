// SPDX-License-Identifier: MIT
//! Keep the reviewed inputs and child commitments. Never copy a thumbnail,
//! abstract or untrusted error message into another worker's capabilities.
use super::{Data, Lane, Plan, Row, Tool, INTEGRITY};
use crate::{
    audit::{directory, token},
    dispatch::read_output,
    proof::{bytes, create, hash, identity, verify, Anchor, Chain, Result},
};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
};

const POLICY: &str = "public-reads.v1/commons-thumbnail/crossref-openalex-index/independent/no-follow/no-private-input";
const MAX: usize = 65536;

#[derive(Serialize)]
struct Outcome {
    index: usize,
    delivered: usize,
    complete: bool,
    anchor: Option<Anchor>,
}

pub(super) struct Journal {
    directory: PathBuf,
    chain: Chain,
    plan: String,
    policy: String,
    rows: Vec<Outcome>,
}

fn save(dir: &Path, leaf: &str, data: &[u8]) -> Result<()> {
    directory(dir)?;
    let file = dir.join(leaf);
    if data.len() > MAX {
        return Err(INTEGRITY.into());
    }
    create(&file, data).map_err(|_| INTEGRITY)?;
    if read_output(&file, MAX)? != data {
        return Err(INTEGRITY.into());
    }
    Ok(())
}

impl Journal {
    pub fn start(base: &Path, plan: &Plan) -> Result<Self> {
        let run = token();
        let key = identity(base)?;
        let dir = base.join(format!("reads-{run}"));
        fs::create_dir(&dir).map_err(|_| INTEGRITY)?;
        let manifest = bytes(plan)?;
        save(&dir, "plan.json", &manifest)?;
        let mut log = Self {
            chain: Chain::new(
                &dir.join("receipts.jsonl"),
                &run,
                &hash(rand::random::<[u8; 32]>()),
                key,
            )?,
            directory: dir,
            plan: hash(&manifest),
            policy: hash(POLICY),
            rows: Vec::new(),
        };
        log.chain.record(
            &log.plan,
            &log.policy,
            &hash("public-reads.initial"),
            &log.plan,
            "reads.plan",
            "prepared",
            "none",
        )?;
        for job in &plan.jobs {
            log.chain.record(
                &log.plan,
                &log.policy,
                &log.plan,
                &hash(bytes(job)?),
                &format!("reads.{}.prepare", job.index),
                "prepared",
                "none",
            )?;
        }
        Ok(log)
    }

    pub fn observe(&mut self, lane: &Lane, row: &Row) -> Result<()> {
        if row.index != lane.index
            || row.tool != lane.tool
            || row.workers != lane.workers
            || row.error.is_some() == row.data.is_some()
            || self.rows.iter().any(|prior| prior.index == row.index)
        {
            return Err(INTEGRITY.into());
        }
        let delivered = row.data.as_ref().map(Data::delivered).unwrap_or_default();
        let anchor = row.data.as_ref().map(Data::anchor).cloned();
        if let Some(a) = anchor.as_ref() {
            if a.public_key != self.chain.anchor.public_key
                || delivered > lane.count
                || a.run == self.chain.anchor.run
                || a.nonce == self.chain.anchor.nonce
                || self
                    .rows
                    .iter()
                    .filter_map(|prior| prior.anchor.as_ref())
                    .any(|p| p.run == a.run || p.nonce == a.nonce)
            {
                return Err(INTEGRITY.into());
            }
        }
        let outcome = Outcome {
            index: lane.index,
            delivered,
            complete: delivered == lane.count,
            anchor,
        };
        let tool = match lane.tool {
            Tool::Photos => "photos",
            Tool::Research => "research",
        };
        self.chain.record(
            &self.plan,
            &self.policy,
            &hash(bytes(lane)?),
            &hash(bytes(&outcome)?),
            &format!("reads.{}.{tool}", lane.index),
            if outcome.complete {
                "observed"
            } else {
                "failed"
            },
            "none",
        )?;
        self.rows.push(outcome);
        Ok(())
    }

    pub fn finish(mut self, plan: &Plan) -> Result<Anchor> {
        let dir = &self.directory;
        self.rows.sort_by_key(|row| row.index);
        if self.rows.len() != plan.jobs.len()
            || self.rows.iter().enumerate().any(|(i, r)| i != r.index)
            || hash(read_output(&dir.join("plan.json"), MAX)?) != self.plan
            || hash(bytes(plan)?) != self.plan
        {
            return Err(INTEGRITY.into());
        }
        let report = bytes(&self.rows)?;
        save(dir, "results.json", &report)?;
        let status = if self.rows.iter().all(|row| row.complete) {
            "verified"
        } else {
            "failed"
        };
        self.chain.record(
            &self.plan,
            &self.policy,
            &self.plan,
            &hash(report),
            "reads.results",
            status,
            "none",
        )?;
        let anchor = self.chain.anchor.clone();
        drop(self.chain);
        let log = read_output(&dir.join("receipts.jsonl"), MAX)?;
        verify(&log, &anchor)?;
        if anchor.count as usize != 2 + 2 * plan.jobs.len() {
            return Err(INTEGRITY.into());
        }
        save(dir, "anchor.json", &bytes(&anchor)?)?;
        Ok(anchor)
    }
}
