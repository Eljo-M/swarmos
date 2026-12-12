// SPDX-License-Identifier: MIT
//! The webview selects numeric source IDs. All content, names and destinations
//! come from a verified native snapshot. No model calls or external apps.
mod analysis;
mod office;
mod paper;
#[cfg(test)]
mod tests;
use crate::{
    audit::{directory, token},
    dispatch::read_output,
    proof::*,
    queue::handoff::export::{Binding, Bound},
    research::Collection,
    root, work, Session,
};
use serde::Serialize;
use std::{
    fs,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::{Duration, Instant},
};
use tauri::{Emitter, State};
const NAMES: [&str; 3] = ["Study.pdf", "Briefing.pptx", "Evidence.xlsx"];
const POLICY: &str = "research.bundle.v1/offline/selected-evidence/three-local-files";
const LIMIT: usize = 8 * 1024 * 1024;
const CHANGED: &str =
    "Review your research selection again. The approved draft changed or expired.";
const STOPPED: &str = "Export stopped. Any incomplete files remain in a separate workspace.";
const FAILED: &str =
    "Could not verify the evidence package. Check the workspace before using its contents.";
fn running(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(STOPPED.into())
    } else {
        Ok(())
    }
}
#[derive(Clone, Serialize)]
struct Source {
    id: usize,
    title: String,
    authors: String,
    year: u16,
    venue: String,
    doi: String,
    url: String,
    provider: String,
    kind: String,
    excerpt: String,
    digest: String,
}
#[derive(Clone, Serialize)]
struct Finding {
    title: String,
    text: String,
    citations: Vec<usize>,
}
#[derive(Clone, Serialize)]
struct Brief {
    topic: String,
    date: String,
    requested: usize,
    sources: Vec<Source>,
    findings: Vec<Finding>,
    cautions: Vec<String>,
}
#[derive(Serialize)]
struct Plan {
    v: u8,
    run: String,
    source_anchor: Anchor,
    ids: Vec<usize>,
    brief: Brief,
    outputs: [&'static str; 3],
}
#[derive(Serialize)]
pub struct Preview {
    run: String,
    ids: Vec<usize>,
    topic: String,
    date: String,
    findings: Vec<Finding>,
    cautions: Vec<String>,
    hash: String,
}
pub(crate) struct Pending {
    plan: Plan,
    approval: String,
    created: Instant,
    binding: Option<Bound>,
}
#[derive(Serialize, Clone)]
struct FileInfo {
    name: &'static str,
    hash: String,
    bytes: usize,
}
#[derive(Serialize, Clone)]
pub struct Done {
    source_run: String,
    plan_hash: String,
    anchor: Anchor,
    folder: String,
    files: Vec<FileInfo>,
    #[serde(skip)]
    rendered: Brief,
}
#[derive(Clone, Serialize)]
struct Step {
    source_run: String,
    slot: usize,
    stage: &'static str,
}

fn utc_date(ms: u64) -> Result<String> {
    let mut days = ms / 86_400_000;
    for year in 1970..=9999 {
        let leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let span = if leap { 366 } else { 365 };
        if days >= span {
            days -= span;
            continue;
        }
        let lengths = [
            31,
            if leap { 29 } else { 28 },
            31,
            30,
            31,
            30,
            31,
            31,
            30,
            31,
            30,
            31,
        ];
        for (i, n) in lengths.iter().enumerate() {
            if days < *n {
                return Ok(format!("{year:04}-{:02}-{:02}", i + 1, days + 1));
            }
            days -= *n;
        }
    }
    Err(CHANGED.into())
}
fn project(r: &Collection, ids: &[usize], run: String) -> Result<Plan> {
    if ids.is_empty()
        || ids.len() > 60
        || ids.windows(2).any(|w| w[0] >= w[1])
        || ids[0] == 0
        || r.run != r.anchor.run
        || ids.last().copied().unwrap_or_default() > 60
    {
        return Err("Select one or more distinct records from this collection.".into());
    }
    let sources = ids
        .iter()
        .map(|id| {
            let s = r.sources.iter().find(|s| s.id == *id).ok_or(CHANGED)?;
            Ok(Source {
                id: *id,
                title: s.title.clone(),
                authors: s.authors.clone(),
                year: s.year,
                venue: s.venue.clone(),
                doi: s.doi.clone(),
                url: s.url.clone(),
                provider: s.provider.into(),
                kind: s.kind.into(),
                excerpt: s.excerpt.clone(),
                digest: s.digest.clone(),
            })
        })
        .collect::<Result<Vec<_>>>()?;
    let mut brief = Brief {
        topic: r.query.clone(),
        date: utc_date(r.retrieved_utc_ms)?,
        requested: r.requested,
        sources,
        findings: vec![],
        cautions: vec![],
    };
    analysis::synthesize(&mut brief);
    if brief.findings.len() > 6
        || brief.cautions.len() > 4
        || brief.findings.iter().any(|f| {
            f.citations.is_empty()
                || f.citations.len() > 5
                || f.title.chars().count() > 70
                || f.text.chars().count() > 280
                || f.citations.iter().any(|id| !ids.contains(id))
        })
    {
        return Err("Unable to confirm references in this selection.".into());
    }
    Ok(Plan {
        v: 1,
        run,
        source_anchor: r.anchor.clone(),
        ids: ids.to_vec(),
        brief,
        outputs: NAMES,
    })
}
impl Pending {
    fn prepare(r: &Collection, ids: &[usize]) -> Result<Self> {
        let plan = project(r, ids, token())?;
        Ok(Self {
            approval: hash(bytes(&plan)?),
            plan,
            created: Instant::now(),
            binding: None,
        })
    }
    fn preview(&self) -> Preview {
        let b = &self.plan.brief;
        Preview {
            run: self.plan.source_anchor.run.clone(),
            ids: self.plan.ids.clone(),
            topic: b.topic.clone(),
            date: b.date.clone(),
            findings: b.findings.clone(),
            cautions: b.cautions.clone(),
            hash: self.approval.clone(),
        }
    }
    fn check(&self, r: &Collection, ids: &[usize], approval: &str) -> Result<()> {
        if self.created.elapsed() > Duration::from_secs(15 * 60)
            || self.approval != approval
            || self.plan.ids != ids
            || hash(bytes(&self.plan)?) != approval
            || hash(bytes(&project(r, ids, self.plan.run.clone())?)?) != approval
        {
            return Err(CHANGED.into());
        }
        Ok(())
    }
}

#[tauri::command]
pub async fn research_preview(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    run: String,
    ids: Vec<usize>,
    binding: Option<Binding>,
) -> Result<Preview> {
    work(state, move |t, stop| {
        t.research_pending = None;
        let mut p = Pending::prepare(t.research.get(&run)?, &ids)?;
        if let Some(binding) = binding {
            p.binding = Some(binding.bind(&root(&app)?, t, &run, &ids, stop)?);
        }
        running(stop)?;
        let result = p.preview();
        t.research_pending = Some(p);
        Ok(result)
    })
    .await
}

fn checked_write(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    if data.is_empty() || data.len() > LIMIT {
        return Err("The rendered file is empty or too large.".into());
    }
    directory(dir)?;
    create(&dir.join(name), data)?;
    if read_output(&dir.join(name), LIMIT)? != data {
        return Err(FAILED.into());
    }
    Ok(())
}

type Render = fn(&Brief) -> Result<Vec<u8>>;
const RENDERERS: [Render; 3] = [paper::render, office::deck, office::workbook];

struct Log {
    state: String,
    chain: Chain,
    policy: String,
    approval: String,
}
impl Log {
    fn record(&mut self, action: &str, status: &str, after: &str) -> Result<()> {
        self.chain.record(
            &self.approval,
            &self.policy,
            &self.state,
            after,
            action,
            status,
            "none",
        )?;
        self.state = after.to_owned();
        Ok(())
    }
}
fn produce(
    dir: &Path,
    plan: &Plan,
    stop: &AtomicBool,
    log: &mut Log,
    emit: &impl Fn(Step),
    renderers: [Render; 3],
) -> Result<Vec<FileInfo>> {
    let step = |slot, stage| {
        emit(Step {
            source_run: plan.source_anchor.run.clone(),
            slot,
            stage,
        })
    };
    let mut outputs = vec![];
    thread::scope(|s| -> Result<()> {
        let (tx, rx) = mpsc::channel();
        for (slot, f) in renderers.into_iter().enumerate() {
            running(stop)?;
            step(slot, "render");
            let send = tx.clone();
            s.spawn(move || {
                let result = std::panic::catch_unwind(|| f(&plan.brief))
                    .map_err(|_| "A report renderer stopped unexpectedly.".to_owned())
                    .and_then(|item| item);
                let _ = send.send((slot, result));
            });
        }
        drop(tx);
        for (slot, response) in rx {
            running(stop)?;
            let name = NAMES[slot];
            let prefix = format!("research.{slot}");
            let outcome = (|| -> Result<FileInfo> {
                let data = response?;
                let digest = hash(&data);
                log.record(&format!("{prefix}.render"), "observed", &digest)?;
                running(stop)?;
                log.record(&format!("{prefix}.write"), "prepared", &digest)?;
                checked_write(dir, name, &data)?;
                log.record(&format!("{prefix}.readback"), "verified", &digest)?;
                Ok(FileInfo {
                    name,
                    hash: digest,
                    bytes: data.len(),
                })
            })();
            step(
                slot,
                if outcome.is_ok() {
                    "verified"
                } else {
                    "failed"
                },
            );
            outputs.push((slot, outcome?));
        }
        Ok(())
    })?;
    running(stop)?;
    outputs.sort_by_key(|(i, _)| *i);
    if outputs.len() != 3 {
        return Err(FAILED.into());
    }
    let files = outputs.into_iter().map(|(_, f)| f).collect::<Vec<_>>();
    checked_write(dir, "files.json", &bytes(&files)?)?;
    for f in &files {
        running(stop)?;
        if hash(read_output(&dir.join(f.name), LIMIT)?) != f.hash {
            return Err(FAILED.into());
        }
    }
    if read_output(&dir.join("plan.json"), LIMIT)? != bytes(plan)? {
        return Err(CHANGED.into());
    }
    Ok(files)
}
#[cfg(test)]
pub(crate) fn queue_fixture(
    base: &Path,
    c: &Collection,
    ids: &[usize],
    stop: &AtomicBool,
) -> Result<Done> {
    execute(base, Pending::prepare(c, ids)?, stop, |_| {}, RENDERERS)
}
fn execute(
    base: &Path,
    p: Pending,
    stop: &AtomicBool,
    emit: impl Fn(Step),
    renderers: [Render; 3],
) -> Result<Done> {
    running(stop)?;
    let Pending { plan, approval, .. } = p;
    if hash(bytes(&plan)?) != approval {
        return Err(CHANGED.into());
    }
    let key = identity(base)?;
    let folder = format!("research-{}", plan.run);
    let dir = base.join(&folder);
    fs::create_dir(&dir).map_err(|_| "Could not create a fresh research workspace.")?;
    directory(&dir)?;
    let mut log = Log {
        state: plan.source_anchor.final_hash.clone(),
        approval: approval.clone(),
        policy: hash(POLICY),
        chain: Chain::new(&dir.join("receipts.jsonl"), &plan.run, &hash(token()), key)?,
    };
    if log.chain.anchor.public_key != plan.source_anchor.public_key {
        return Err(CHANGED.into());
    }
    log.record("research.approve", "prepared", &approval)?;
    let result = checked_write(&dir, "plan.json", &bytes(&plan)?)
        .and_then(|_| produce(&dir, &plan, stop, &mut log, &emit, renderers));
    let (status, digest) = match &result {
        Ok(list) => ("verified", hash(bytes(list)?)),
        Err(_) => ("failed", log.state.clone()),
    };
    log.record("research.finish", status, &digest)?;
    let anchor = log.chain.anchor.clone();
    drop(log);
    let records = verify(&read_output(&dir.join("receipts.jsonl"), 65536)?, &anchor)?;
    checked_write(&dir, "anchor.json", &bytes(&anchor)?)?;
    let files = result?;
    if anchor.count != 11
        || records.last().map(|r| &r.post_state_hash) != Some(&digest)
        || read_output(&dir.join("files.json"), LIMIT)? != bytes(&files)?
    {
        return Err(FAILED.into());
    }
    Ok(Done {
        source_run: plan.source_anchor.run,
        rendered: plan.brief,
        plan_hash: approval,
        anchor,
        folder,
        files,
    })
}

#[tauri::command]
pub async fn research_export(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    run: String,
    ids: Vec<usize>,
    approval: String,
) -> Result<Done> {
    work(state, move |t, stop| {
        let mut pending = t.research_pending.take().ok_or(CHANGED)?;
        pending.check(t.research.get(&run)?, &ids, &approval)?;
        let base = root(&app)?;
        let binding = pending.binding.take();
        if let Some(link) = &binding {
            link.confirm(&base, t, &run, &ids, stop)?;
        }
        let result = execute(
            &base,
            pending,
            stop,
            |step| {
                let _ = app.emit("research-export-step", step);
            },
            RENDERERS,
        )?;
        if let Some(link) = binding {
            link.publish(&base, t, &result, stop)?;
        }
        t.chat
            .exports
            .insert(result.folder.clone(), base.join(&result.folder));
        t.powerpoint = Some(result.clone());
        Ok(result)
    })
    .await
}

impl Done {
    pub(crate) fn queue_anchor(&self) -> &Anchor {
        &self.anchor
    }

    pub(crate) fn queue_verify(&self, base: &Path, source: &Collection) -> Result<()> {
        let ids = (1..=source.requested).collect::<Vec<_>>();
        if !source.complete
            || source.requested != source.abstracts
            || source.sources.len() != ids.len()
            || self.source_run != source.run
            || source.anchor.public_key != self.anchor.public_key
            || hash(bytes(&project(source, &ids, self.anchor.run.clone())?)?) != self.plan_hash
        {
            return Err(CHANGED.into());
        }
        // This helper only checks local bytes. It never activates PowerPoint.
        powerpoint_source(base, self, &self.anchor.run)?;
        let dir = base.join(&self.folder);
        if fs::read_dir(&dir).map_err(|_| CHANGED)?.count() != 7 {
            return Err(CHANGED.into());
        }
        let rows = verify(
            &read_output(&dir.join("receipts.jsonl"), 65536)?,
            &self.anchor,
        )?;
        if rows.len() != 11
            || rows[0].tool_invocations != ["research.approve"]
            || rows[0].status != "prepared"
            || rows[0].pre_state_hash != source.anchor.final_hash
            || rows[0].post_state_hash != self.plan_hash
            || rows
                .windows(2)
                .any(|p| p[0].post_state_hash != p[1].pre_state_hash)
        {
            return Err(CHANGED.into());
        }
        let mut seen = [false; 3];
        for block in rows[1..10].chunks_exact(3) {
            let slot = (0..3)
                .find(|i| block[0].tool_invocations == [format!("research.{i}.render")])
                .ok_or(CHANGED)?;
            if seen[slot]
                || block
                    .iter()
                    .any(|r| r.post_state_hash != self.files[slot].hash)
                || block[0].status != "observed"
                || block[1].tool_invocations != [format!("research.{slot}.write")]
                || block[1].status != "prepared"
                || block[2].tool_invocations != [format!("research.{slot}.readback")]
                || block[2].status != "verified"
            {
                return Err(CHANGED.into());
            }
            seen[slot] = true;
        }
        Ok(())
    }
}

/// Rebuild from the in-memory, reviewed evidence. PowerPoint never accepts a
/// file chosen by a model, an arbitrary path, or an edited/replaced package.
pub(crate) fn powerpoint_source(
    base: &Path,
    done: &Done,
    run: &str,
) -> Result<(Anchor, String, usize)> {
    if run.len() != 32
        || !run.bytes().all(|b| b.is_ascii_hexdigit())
        || run != done.anchor.run
        || done.folder != format!("research-{run}")
        || done.files.len() != NAMES.len()
        || done.anchor.count != 11
    {
        return Err(CHANGED.into());
    }
    let dir = base.join(&done.folder);
    let files = bytes(&done.files)?;
    if read_output(&dir.join("anchor.json"), 4096)? != bytes(&done.anchor)?
        || hash(read_output(&dir.join("plan.json"), LIMIT)?) != done.plan_hash
        || read_output(&dir.join("files.json"), LIMIT)? != files
    {
        return Err(CHANGED.into());
    }
    let steps = verify(
        &read_output(&dir.join("receipts.jsonl"), 65536)?,
        &done.anchor,
    )?;
    let policy = hash(POLICY);
    if steps.iter().any(|r| {
        r.policy_proof != policy || r.plan_hash != done.plan_hash || r.rollback_pointer != "none"
    }) || !steps.last().is_some_and(|r| {
        r.tool_invocations == ["research.finish"]
            && r.status == "verified"
            && r.post_state_hash == hash(files)
    }) {
        return Err(CHANGED.into());
    }
    let deck = office::deck(&done.rendered)?;
    for (file, name) in done.files.iter().zip(NAMES) {
        let raw = read_output(&dir.join(name), LIMIT)?;
        if file.name != name
            || file.bytes != raw.len()
            || file.hash != hash(&raw)
            || name == NAMES[1] && raw != deck
        {
            return Err(CHANGED.into());
        }
    }
    let archive = zip::ZipArchive::new(std::io::Cursor::new(&deck)).map_err(|_| FAILED)?;
    let slides = archive
        .file_names()
        .collect::<std::result::Result<Vec<_>, _>>()
        .map_err(|_| FAILED)?
        .iter()
        .filter(|n| n.starts_with("ppt/slides/slide") && n.ends_with(".xml"))
        .count();
    if !(1..=20).contains(&slides) {
        return Err(FAILED.into());
    }
    Ok((done.anchor.clone(), hash(&deck), slides))
}
