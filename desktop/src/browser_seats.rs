// SPDX-License-Identifier: MIT
//! Offline browser checks. The original browser_test command only accepts
//! session handles. The separate lab commands take editable, untrusted source
//! bytes and a literal test plan under their own policy and one-run review.
mod guest;
pub mod lab;
mod observation;
mod raster;
#[cfg(test)]
mod tests;

use crate::{
    audit::{directory, token},
    dispatch::read_output,
    permissions,
    proof::*,
    root, studio, work, work_products, Session, Task,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
};
use tauri::Emitter;

const VIEWS: [[u32; 2]; 2] = [[1100, 720], [390, 780]];
const UNAVAILABLE:&str="The isolated Chrome runtime is unavailable. Check the dedicated SwarmOS-L2 guest and its browser package.";
const BAD: &str = "The browser test could not be verified. No completed report was issued.";
const STALE: &str =
    "Choose an unchanged, completed SwarmOS page or Studio project in this session.";
const STOP: &str = "Browser check stopped. Partial observations are not a completed review.";

fn running(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(STOP.into())
    } else {
        Ok(())
    }
}

#[derive(Serialize)]
pub struct Status {
    available: bool,
    browser: String,
    detail: String,
}
#[derive(Serialize)]
pub struct Seat {
    slot: usize,
    width: u32,
    height: u32,
    title: String,
    document_hash: String,
    checks: Vec<String>,
    issues: Vec<String>,
    png: String,
    hash: String,
    elapsed_ms: u64,
}
#[derive(Serialize)]
pub struct Report {
    run: String,
    source_run: String,
    source_hash: String,
    anchor: Anchor,
    folder: String,
    overlap_ms: u64,
    seats: Vec<Seat>,
}
struct Source {
    anchor: Anchor,
    slot: Option<usize>,
    part: Option<[u16; 2]>,
    data: Vec<Vec<u8>>,
}
impl Source {
    fn document_hash(&self) -> String {
        hash(&self.data[0])
    }
    fn payload(&self) -> Result<Vec<u8>> {
        let p = bytes(
            &self
                .data
                .iter()
                .map(|b| STANDARD.encode(b))
                .collect::<Vec<_>>(),
        )?;
        if p.len() > 524287 {
            return Err(BAD.into());
        }
        Ok(p)
    }
    fn manifest(&self) -> Result<Vec<u8>> {
        bytes(&(
            "swarmos.browser.v1",
            &self.anchor,
            self.slot,
            self.part,
            self.data.iter().map(hash).collect::<Vec<_>>(),
            VIEWS,
            guest::policy()?,
        ))
    }
    fn prompt(&self) -> String {
        let scenario = if self.part.is_some() {
            "Studio batch planner. Run the built-in project code only. Test a 300 mm plate width on desktop and a 220 mm plate depth in the narrow view. Independently recalculate both counts.".into()
        } else {
            format!("Static Work page {}. Inspect the heading, page ends and viewport fit without running page scripts.",self.slot.unwrap_or_default()+1)
        };
        format!("{}\n\nRun {} · page SHA-256 {}\n\nOpen two disposable Chrome profiles in SwarmOS-L2 as swarm, at 1100 × 720 and 390 × 780. Save signed observations and six screenshots locally. No external browsing, uploads, downloads or model calls. Allow this test once?",scenario,self.anchor.run,self.document_hash())
    }
}

fn page(text: &str, raw: Vec<u8>) -> Result<Vec<u8>> {
    // A trimmed preview can omit the title. Refuse rather than guessing.
    let (title, body) = text.split_once("\n\n").ok_or(STALE)?;
    let product = work_products::render("page", title, body).map_err(|_| STALE)?;
    if product.bytes != raw || product.text != text {
        return Err(STALE.into());
    }
    Ok(raw)
}
fn source(base: &Path, t: &Task, run: &str, slot: Option<usize>) -> Result<Source> {
    if run.len() != 32
        || !run
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(STALE.into());
    }
    if let Some(index) = slot {
        let done = t.desk.finished.get(run).ok_or(STALE)?;
        let p = done
            .validated_outputs(base)?
            .iter()
            .find(|p| p.slot == index && p.tool == "page")
            .ok_or(STALE)?;
        if done.anchor.run != run || !p.file.ends_with(".html") {
            return Err(STALE.into());
        }
        let raw = read_output(&base.join(format!("work-{run}")).join(&p.file), 256 * 1024)?;
        if hash(&raw) != p.hash {
            return Err(STALE.into());
        }
        Ok(Source {
            anchor: done.anchor.clone(),
            slot,
            part: None,
            data: vec![page(&p.text, raw)?],
        })
    } else {
        let project = t.projects.get(run).ok_or(STALE)?;
        if project.anchor.run != run {
            return Err(STALE.into());
        }
        let (index, css, js, w, d) = studio::browser_source(base, project)?;
        Ok(Source {
            anchor: project.anchor.clone(),
            slot,
            part: Some([w, d]),
            data: vec![index, css, js],
        })
    }
}

fn execute(
    base: &Path,
    src: &Source,
    stop: &AtomicBool,
    emit: impl Fn(observation::Step<'_>),
) -> Result<Report> {
    running(stop)?;
    let policy = guest::policy()?;
    let manifest = src.manifest()?;
    let plan = hash(&manifest);
    let key = identity(base)?;
    if key.public_key() != src.anchor.public_key {
        return Err(STALE.into());
    }
    let run = token();
    let dir = base.join(format!("browser-{run}"));
    fs::create_dir(&dir).map_err(|_| BAD)?;
    directory(&dir)?;
    create(&dir.join("plan.json"), &manifest)?;
    let receipts = dir.join("receipts.jsonl");
    let mut log = Chain::new(&receipts, &run, &hash(token()), key)?;
    log.record(
        &plan,
        &policy,
        &src.anchor.final_hash,
        &plan,
        "browser.approve",
        "prepared",
        "none",
    )?;
    let mut before = plan.clone();
    let mut seats = [observation::State::default(), observation::State::default()];
    let result = guest::run(stop, Some(src), |slot, stage, line| {
        running(stop)?;
        let (op, after) = seats[slot].observe(src, slot, stage, &line, &dir, &run, &emit)?;
        log.record(&plan, &policy, &before, &after, &op, "observed", "none")?;
        before = after;
        Ok(())
    })
    .and_then(|_| observation::finish(seats));
    let (seats, overlap_ms) = match result {
        Ok(v) if !stop.load(Ordering::SeqCst) => v,
        other => {
            log.record(
                &plan,
                &policy,
                &before,
                &before,
                "browser.interrupted",
                "failed",
                "none",
            )?;
            create(&dir.join("anchor.json"), &bytes(&log.anchor)?)?;
            return Err(other.err().unwrap_or_else(|| STOP.into()));
        }
    };
    running(stop)?;
    let summary = bytes(&(
        1,
        &run,
        &src.anchor.run,
        src.document_hash(),
        overlap_ms,
        seats
            .iter()
            .map(|s| (&s.hash, &s.checks, &s.issues))
            .collect::<Vec<_>>(),
    ))?;
    let file = dir.join("summary.json");
    create(&file, &summary)?;
    if read_output(&file, 16384)? != summary
        || read_output(&dir.join("plan.json"), 16384)? != manifest
    {
        return Err(BAD.into());
    }
    log.record(
        &plan,
        &policy,
        &before,
        &hash(summary),
        "browser.finish",
        "verified",
        "none",
    )?;
    let anchor = log.anchor.clone();
    drop(log);
    let rows = verify(&read_output(&receipts, 65536)?, &anchor)?;
    if rows.len() != 8
        || !rows
            .last()
            .is_some_and(|b| b.tool_invocations == ["browser.finish"] && b.status == "verified")
    {
        return Err(BAD.into());
    }
    running(stop)?;
    create(&dir.join("anchor.json"), &bytes(&anchor)?)?;
    Ok(Report {
        run,
        source_run: src.anchor.run.clone(),
        source_hash: src.document_hash(),
        anchor,
        folder: dir.to_string_lossy().into_owned(),
        overlap_ms,
        seats,
    })
}

#[tauri::command]
pub async fn browser_status(state: tauri::State<'_, Session>) -> Result<Status> {
    work(state, move |_, stop| {
        let available = guest::run(stop, None, |_, _, _| Err(BAD.into())).is_ok();
        running(stop)?;
        Ok(Status{available,browser:format!("Chrome {}",guest::browser()),detail:if available{
            "Guest packages and resource limits checked. The browser sandbox is checked at launch."
        }else{UNAVAILABLE}.into()})
    })
    .await
}

#[tauri::command]
pub async fn browser_test(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    run: String,
    slot: Option<usize>,
) -> Result<Report> {
    work(state, move |t, stop| {
        let base = root(&app)?;
        let src = source(&base, t, &run, slot)?;
        permissions::approve(&app, "Test this local page?", &src.prompt(), stop)?;
        running(stop)?;
        if src.manifest()? != source(&base, t, &run, slot)?.manifest()? {
            return Err(STALE.into());
        }
        let report = execute(&base, &src, stop, |step| {
            let _ = app.emit("browser-step", step);
        })?;
        if src.manifest()? != source(&base, t, &run, slot)?.manifest()? {
            return Err(STALE.into());
        }
        t.chat.exports.insert(
            format!("browser-{}", report.run),
            base.join(format!("browser-{}", report.run)),
        );
        Ok(report)
    })
    .await
}
