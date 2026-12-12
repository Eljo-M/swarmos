// SPDX-License-Identifier: MIT
//! Local, typed statement comparison. Approval never grants a mail or Office operation.
mod export;
mod guest;
mod money;
mod render;
mod source;
#[cfg(test)]
mod tests;
use crate::{
    audit::{directory, token},
    dispatch::read_output,
    permissions,
    proof::*,
    root,
    seats::Guest,
    work, Session,
};
use serde::Serialize;
use std::{
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Instant, SystemTime, UNIX_EPOCH},
};
use tauri::{Emitter, State};

const LIMIT: usize = 4 * 1024 * 1024;
const TTL: u64 = 300_000;
const NAMES: [&str; 3] = ["Reconciliation.xlsx", "Brief.docx", "Follow-up.eml"];
const STALE: &str = "The files or the review changed or expired. Select both files again.";
const FAILED: &str =
    "The approved outputs could not be verified. Inspect any partial files before retrying.";
const POLICY:&str="reconcile.v1/selected-inputs/two-private-readers/no-network/integer-cents/fresh-files/no-recipient/no-send";

fn running(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(
            "Reconciliation stopped. The export may contain partial files. No email was sent."
                .into(),
        )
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

#[derive(Serialize, Clone)]
struct Source {
    kind: String,
    name: String,
    hash: String,
    bytes: usize,
    rows: usize,
}
#[derive(Serialize, Clone)]
struct View {
    run: String,
    expires_utc_ms: u64,
    decimal: String,
    currency: String,
    sources: [Source; 2],
    rows: Vec<money::Row>,
    totals: money::Totals,
    brief: String,
    email: String,
    files: [&'static str; 3],
}
#[derive(Serialize, Clone)]
pub struct Preview {
    approval: String,
    #[serde(flatten)]
    view: View,
}
pub struct Plan {
    paths: [PathBuf; 2],
    guest_hash: String,
    started: Instant,
    preview: Preview,
}
#[derive(Serialize, Clone)]
struct FileInfo {
    name: &'static str,
    hash: String,
    bytes: usize,
}
#[derive(Serialize, Clone)]
pub struct Done {
    pub anchor: Anchor,
    pub folder: String,
    files: Vec<FileInfo>,
    mail: &'static str,
    #[serde(skip)]
    reviewed: View,
    #[serde(skip)]
    plan: Vec<u8>,
}
#[derive(Serialize, Clone)]
struct Step<'a> {
    run: &'a str,
    slot: usize,
    stage: &'static str,
}

fn options(decimal: &str, currency: &str) -> Result<()> {
    if !matches!(decimal, "dot" | "comma")
        || !matches!(
            currency,
            "USD" | "EUR" | "GBP" | "CAD" | "AUD" | "CHF" | "ALL"
        )
    {
        return Err(
            "Choose one supported currency and decimal separator for both documents.".into(),
        );
    }
    Ok(())
}
fn manifest(v: &View, guest_hash: &str) -> Result<Vec<u8>> {
    // The on-disk plan contains commitments only. Names and private rows remain
    // in session state and only the requested documents get their projections.
    bytes(
        &serde_json::json!({"v":1,"run":v.run,"view_hash":hash(bytes(v)?),"source_hashes":[&v.sources[0].hash,&v.sources[1].hash],
        "rows_hash":hash(bytes(&v.rows)?),"guest_hash":guest_hash,"policy":hash(POLICY),"reader":hash(guest::READER),
        "boundary":hash(guest::BOUNDARY),"renderer":"reconcile.ooxml.v3","files":NAMES,"expires_utc_ms":v.expires_utc_ms}),
    )
}
fn plan(
    paths: [PathBuf; 2],
    guest: &Guest,
    decimal: String,
    currency: String,
    run: String,
    stop: &AtomicBool,
    emit: impl Fn(usize, &'static str) + Sync,
) -> Result<Plan> {
    options(&decimal, &currency)?;
    guest::validate(guest)?;
    let shapes = source::validate(&paths)?;
    let read = |slot: usize| -> Result<(Source, Vec<money::Raw>)> {
        running(stop)?;
        emit(slot, "read");
        let data = source::load(&paths[slot])?;
        let (name, kind) = shapes[slot].clone();
        let digest = hash(&data);
        let bytes = data.len();
        let items = guest::extract(guest, &kind, &decimal, data, stop)?;
        running(stop)?;
        emit(slot, "parsed");
        Ok((
            Source {
                kind,
                name,
                hash: digest,
                bytes,
                rows: items.len(),
            },
            items,
        ))
    };
    let ((a, statement), (b, ledger)) = thread::scope(|s| -> Result<_> {
        let a = s.spawn(|| read(0));
        let b = s.spawn(|| read(1));
        let left = a.join().map_err(|_| FAILED)?;
        let right = b.join().map_err(|_| FAILED)?;
        Ok((left?, right?))
    })?;
    let (rows, totals) = money::reconcile([statement, ledger], [&a.kind, &b.kind], &decimal)?;
    running(stop)?;
    let (brief, email) = render::summary(&rows, &totals, &currency)?;
    let guest_hash = hash(bytes(guest)?);
    let view = View {
        run,
        expires_utc_ms: now()?.checked_add(TTL).ok_or(STALE)?,
        decimal,
        currency,
        sources: [a, b],
        rows,
        totals,
        brief,
        email,
        files: NAMES,
    };
    let approval = hash(manifest(&view, &guest_hash)?);
    Ok(Plan {
        paths,
        guest_hash,
        started: Instant::now(),
        preview: Preview { approval, view },
    })
}

impl Plan {
    fn check(&self, approval: &str) -> Result<()> {
        let v = &self.preview.view;
        let time = now()?;
        if self.started.elapsed().as_millis() >= TTL as u128
            || time >= v.expires_utc_ms
            || v.expires_utc_ms - time > TTL
            || self.preview.approval != approval
            || hash(manifest(v, &self.guest_hash)?) != approval
        {
            return Err(STALE.into());
        }
        Ok(())
    }
    fn prompt(&self) -> String {
        let v = &self.preview.view;
        format!("Save three new local files after checking the original sources again?\n\nStatement   {}\nLedger   {}\n{} references · {} exceptions · {} {} difference\n\n{}\n\n{}\n\n{}\n\nIncludes selected reference IDs and amounts. No original documents are copied. Office stays closed. The email has no recipient. Sending requires a separate manual decision outside this workflow.\n\nReview ID  {}",
            v.sources[0].name,v.sources[1].name,v.rows.len(),v.totals.exceptions,v.currency,v.totals.delta,
            NAMES.join("\n"),v.brief,v.email,self.preview.approval)
    }
}

#[tauri::command]
pub async fn reconcile_preview(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    guest: Guest,
    decimal: String,
    currency: String,
) -> Result<Option<Preview>> {
    work(state,move|t,stop|{
        t.reconciliation=None;
        guest::validate(&guest)?;
        options(&decimal,&currency)?;
        let Some(paths)=source::pick(stop)? else {return Ok(None)};
        let files=source::validate(&paths)?;
        let details=format!("Read these two local documents?\n\nStatement   {}\nLedger   {}\n\nCompare as {} with a decimal {}. No currency conversion. Extract text and values in {} as {} using isolated, offline readers. A PDF text layer can differ from visible pages. Review every extracted value before saving. No model, mail or Office access.",
            files[0].0,files[1].0,currency,decimal,guest.distro,guest.user);
        permissions::approve(&app,"Compare selected files?",&details,stop)?;
        let run=token();
        let p=plan(paths,&guest,decimal,currency,run.clone(),stop,|slot,stage|{
            let _=app.emit("reconcile-step",Step{run:&run,slot,stage});
        })?;
        running(stop)?;
        let preview=p.preview.clone();
        t.reconciliation=Some(p);
        Ok(Some(preview))
    }).await
}

#[tauri::command]
pub async fn reconcile_export(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    approval: String,
) -> Result<Done> {
    work(state, move |t, stop| {
        let p = t.reconciliation.take().ok_or(STALE)?;
        p.check(&approval)?;
        permissions::approve(&app, "Export reconciliation?", &p.prompt(), stop)?;
        let run = p.preview.view.run.clone();
        let base = root(&app)?;
        let done = export::execute(&base, p, &approval, stop, |slot, stage| {
            let _ = app.emit(
                "reconcile-step",
                Step {
                    run: &run,
                    slot,
                    stage,
                },
            );
        })?;
        running(stop)?;
        t.chat
            .exports
            .insert(done.folder.clone(), base.join(&done.folder));
        t.reconciled = Some(done.clone());
        Ok(done)
    })
    .await
}

pub(crate) fn completed(base: &Path, done: &Done) -> Result<(String, String)> {
    export::verify_files(base, done)?;
    Ok((
        money::native(&done.reviewed.rows)?,
        done.reviewed.brief.clone(),
    ))
}
