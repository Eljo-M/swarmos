// SPDX-License-Identifier: MIT
//! Opt-in local planner SFT. Only the topology of completed Work actions
//! crosses the source boundary. Never label a draft or model answer as true.
mod bundle;
mod projection;
#[cfg(test)]
mod tests;
use crate::{
    audit::{directory, token},
    dispatch::{self, Lane, Workspace},
    online, permissions,
    proof::*,
    root, work, Session,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use tauri::State as Managed;

const STALE: &str = "Training review expired or changed. Select the examples and review again.";
const BAD: &str = "This local workflow or dataset could not be verified. Leave it out of training.";
const STOP: &str = "Training export stopped. Only a completed, verified folder is usable.";
const LIMIT: usize = 32;
const TTL: u64 = 10 * 60 * 1000;
const RECIPIENT: &str = "local operator only";
const PURPOSE: &str = "offline planner SFT review and separate holdout";
const POLICY: &str =
    "swarmos.training.local.v1/reviewed-planner-projection/no-original-text/no-network/no-training";

fn running(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(STOP.into())
    } else {
        Ok(())
    }
}
fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| STALE)?
        .as_millis()
        .try_into()
        .map_err(|_| STALE.into())
}
fn check(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(BAD.into())
    }
}
#[derive(Serialize, Clone)]
pub struct Candidate {
    run: String,
    prompt: String,
    jobs: Vec<Lane>,
    schema: &'static str,
    flagged_outputs: usize,
}
#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Split {
    Train,
    Holdout,
}
#[derive(Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Selection {
    run: String,
    prompt: String,
    tasks: Vec<String>,
    split: Split,
}
#[derive(Serialize, Clone)]
struct Message {
    role: &'static str,
    content: String,
}
#[derive(Serialize, Clone)]
struct Row {
    run: String,
    split: Split,
    messages: [Message; 2],
    edited: bool,
    schema: &'static str,
}
#[derive(Serialize, Clone)]
pub struct Preview {
    approval: String,
    folder: String,
    expires_utc_ms: u64,
    rows: Vec<Row>,
    train: usize,
    holdout: usize,
    warnings: Vec<&'static str>,
}
#[derive(Serialize, Clone)]
pub struct Summary {
    run: String,
    folder: String,
    hash: String,
    holdout_hash: Option<String>,
    train: usize,
    holdout: usize,
    anchor: Anchor,
}
#[derive(Serialize, Clone)]
struct Binding {
    source_anchor_hash: String,
    source_plan_hash: String,
    source_final_hash: String,
    schema: &'static str,
    edited: bool,
    split: Split,
    family_hash: String,
    row_hash: String,
}
#[derive(Serialize, Clone)]
struct Manifest {
    v: u8,
    run: String,
    recipient: &'static str,
    purpose: &'static str,
    issued_utc_ms: u64,
    expires_utc_ms: u64,
    sft_sha256: String,
    holdout_sha256: Option<String>,
    sources: Vec<Binding>,
}
struct Pending {
    manifest: Manifest,
    preview: Preview,
    selected: Vec<Selection>,
    deadline: Instant,
}
#[derive(Clone)]
struct Pin {
    summary: Summary,
    manifest: Manifest,
    source_ids: Vec<String>,
}
#[derive(Default)]
pub struct State {
    pending: Option<Pending>,
    completed: BTreeMap<String, Pin>,
}
impl State {
    pub fn cancel(&mut self) {
        self.pending = None
    }
    fn take(&mut self, approval: &str, stop: &AtomicBool) -> Result<Pending> {
        let p = self.pending.take().ok_or(STALE)?;
        p.live(stop)?;
        if self.completed.len() >= 64
            || p.preview.approval != approval
            || hash(bytes(&p.manifest)?) != approval
        {
            return Err(STALE.into());
        }
        Ok(p)
    }
}
impl Pending {
    fn live(&self, stop: &AtomicBool) -> Result<()> {
        running(stop)?;
        let time = now()?;
        if Instant::now() >= self.deadline
            || time < self.manifest.issued_utc_ms
            || time >= self.manifest.expires_utc_ms
        {
            return Err(STALE.into());
        }
        Ok(())
    }
}

#[tauri::command]
pub async fn training_candidates(
    app: tauri::AppHandle,
    state: Managed<'_, Session>,
) -> Result<Vec<Candidate>> {
    work(state, move |t, stop| {
        t.training.cancel();
        let base = root(&app)?;
        let mut ids: Vec<_> = t.desk.finished.keys().collect();
        ids.sort();
        let mut out = Vec::new();
        for id in ids {
            running(stop)?;
            if let Ok((candidate, _)) = projection::source(&base, &t.desk, id) {
                out.push(candidate);
                if out.len() == LIMIT {
                    break;
                }
            }
        }
        running(stop)?;
        Ok(out)
    })
    .await
}
#[tauri::command]
pub async fn training_preview(
    app: tauri::AppHandle,
    state: Managed<'_, Session>,
    examples: Vec<Selection>,
) -> Result<Preview> {
    work(state, move |t, stop| {
        t.training.cancel();
        let p = projection::prepare(&root(&app)?, &t.desk, examples, stop)?;
        p.live(stop)?;
        let preview = p.preview.clone();
        t.training.pending = Some(p);
        Ok(preview)
    })
    .await
}
#[tauri::command]
pub async fn training_cancel(state: Managed<'_, Session>) -> Result<()> {
    work(state, |t, _| {
        t.training.cancel();
        Ok(())
    })
    .await
}
#[tauri::command]
pub async fn training_export(
    app: tauri::AppHandle,
    state: Managed<'_, Session>,
    approval: String,
) -> Result<Summary> {
    work(state, move |t, stop| {
        let p = t.training.take(&approval, stop)?;
        let base = root(&app)?;
        let pin = bundle::export(&base, &t.desk, p, stop, |detail| {
            permissions::approve(&app, "Export reviewed planner examples?", detail, stop)
        })?;
        let done = pin.summary.clone();
        t.chat
            .exports
            .insert(done.folder.clone(), base.join(&done.folder));
        t.training.completed.insert(done.run.clone(), pin);
        Ok(done)
    })
    .await
}
#[tauri::command]
pub async fn training_verify(
    app: tauri::AppHandle,
    state: Managed<'_, Session>,
    run: String,
) -> Result<Summary> {
    work(state, move |t, stop| {
        let pin = t.training.completed.get(&run).ok_or(BAD)?;
        let base = root(&app)?;
        bundle::validate(&base, &base.join(&pin.summary.folder), &t.desk, pin, stop)?;
        Ok(pin.summary.clone())
    })
    .await
}
