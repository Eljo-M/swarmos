// SPDX-License-Identifier: MIT
//! The supervisor alone creates files, names them and signs observations.
//! Workers return bytes in memory. Connected servers can have side effects.
//! A local, approved MCP program runs with its user's access rights.
use super::*;
use crate::work_products::Product as Material;
use std::{
    io::{Read, Write},
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    sync::mpsc,
    thread,
};

const OPEN_REPARSE_POINT: u32 = 0x00200000;
fn exact_read(mut f: fs::File, max: usize) -> Result<Vec<u8>> {
    let info = f.metadata().map_err(|_| "Could not inspect output.")?;
    if !info.is_file() || info.file_attributes() & 0x541400 != 0 || info.len() > max as u64 {
        return Err("Unsafe or oversized output.".into());
    }
    let mut data = Vec::new();
    (&mut f)
        .take((max + 1) as u64)
        .read_to_end(&mut data)
        .map_err(|_| "Output readback failed.")?;
    if data.len() != info.len() as usize {
        return Err("Output changed during readback.".into());
    }
    Ok(data)
}
pub(super) fn read(path: &Path, max: usize) -> Result<Vec<u8>> {
    directory(path.parent().ok_or("Missing workspace.")?)?;
    let f = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| "Work output is unavailable.")?;
    exact_read(f, max)
}
fn save(path: &Path, bytes: &[u8]) -> Result<String> {
    use std::io::Seek;
    if bytes.len() > BYTES {
        return Err("Output exceeds the approved size.".into());
    }
    directory(path.parent().ok_or("Missing workspace.")?)?;
    let mut f = fs::OpenOptions::new()
        .create_new(true)
        .read(true)
        .write(true)
        .share_mode(0)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(path)
        .map_err(|_| "Cannot create a new output. Existing files are preserved.")?;
    f.write_all(bytes)
        .and_then(|_| f.sync_all())
        .and_then(|_| f.rewind())
        .map_err(|_| "The new file may be incomplete. Inspect the workspace before retrying.")?;
    let saved = exact_read(f, BYTES)
        .map_err(|_| "File created, but readback failed. Inspect the workspace.")?;
    if saved != bytes {
        return Err("The output bytes differ from the worker result.".into());
    }
    Ok(hash(saved))
}

fn fixed(
    lane: &Lane,
    source: Option<&source_tool::Plan>,
    analysis: Option<&Analysis>,
) -> Result<Material> {
    if lane.tool == "table" {
        let profile = analysis.ok_or("Select a reviewed table.")?;
        let mut body = String::from("column\tblank\tnumeric\tsum\n");
        for row in &profile.columns {
            // Aggregate fields have no source names, arbitrary text or formulas.
            if row.iter().any(|s| {
                !s.bytes()
                    .all(|b| b.is_ascii_digit() || matches!(b, b'-' | b'.'))
            }) {
                return Err("Invalid aggregate field.".into());
            }
            body.push_str(&row.join("\t"));
            body.push('\n');
        }
        return Ok(Material {
            bytes: body.as_bytes().to_vec(),
            text: body,
            extension: "tsv",
        });
    }
    let src = source.ok_or("Choose the source file again.")?;
    let info = &src.preview;
    let data = src.approved_bytes(&info.plan_hash)?;
    if lane.tool == "inspect" {
        let text=format!("{}\n\nBytes · {}\nLines · {}\nWords · {}\nBlank lines · {}\nLines with trailing spaces · {}\nLine endings · {}\nSHA-256 · {}",
            info.name,info.bytes,info.lines,info.words,info.blank_lines,info.trailing_whitespace_lines,info.newline,info.digest);
        return Ok(Material {
            bytes: text.clone().into_bytes(),
            text,
            extension: "txt",
        });
    }
    if lane.tool == "edit" {
        let bytes = data.ok_or("No approved edit.")?;
        let change = info.change.as_ref().ok_or("No preview for this edit.")?;
        if hash(&bytes) != change.updated_digest {
            return Err("Unexpected edited bytes.".into());
        }
        let mut text = format!(
            "Updated copy of {} · line {}\n\n{}",
            info.name, change.line, change.unified
        );
        if text.encode_utf16().count() > 15500 {
            text = format!(
                "Updated copy of {} · line {}\n{} bytes · SHA-256 {}",
                info.name,
                change.line,
                bytes.len(),
                change.updated_digest
            )
        }
        return Ok(Material {
            bytes,
            text,
            extension: "txt",
        });
    }
    Err("Unknown local tool.".into())
}

struct Completion {
    slot: usize,
    outcome: Result<(Material, Option<String>)>,
}
#[derive(Clone, Copy, PartialEq, Eq)]
enum Status {
    Waiting,
    Running,
    Done,
    Failed,
    Blocked,
}

fn step(emit: &impl Fn(Step), slot: usize, stage: &'static str, message: impl Into<String>) {
    emit(Step {
        slot,
        stage,
        message: message.into(),
    })
}
struct Ledger {
    chain: Chain,
    plan: String,
    policy: String,
    state: String,
}
impl Ledger {
    fn record(&mut self, tool: &str, status: &str, next: Option<String>) -> Result<()> {
        let after = next.unwrap_or_else(|| self.state.clone());
        self.chain.record(
            &self.plan,
            &self.policy,
            &self.state,
            &after,
            tool,
            status,
            "none",
        )?;
        self.state = after;
        Ok(())
    }
}

fn live(plan: &Plan, stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        return Err("Stopped before execution.".into());
    }
    let time = now()?;
    if time >= plan.preview.expires_utc_ms || plan.preview.expires_utc_ms > time.saturating_add(TTL)
    {
        return Err("Plan expired. Preview it again.".into());
    }
    Ok(())
}
fn schedule(
    plan: &Plan,
    conn: Option<&chat::Connection>,
    inference_slots: usize,
    ledger: &mut Ledger,
    stop: &AtomicBool,
    emit: &impl Fn(Step),
) -> Result<(Vec<Product>, Vec<Issue>)> {
    let jobs = &plan.preview.jobs;
    let count = jobs.len();
    let mut states = vec![Status::Waiting; count];
    let mut results = Vec::<Product>::new();
    let mut issues = Vec::new();
    for (i, j) in jobs.iter().enumerate() {
        step(
            emit,
            i,
            "waiting",
            match j.after {
                Some(prev) => format!("Waiting for task {}", prev + 1),
                None => "Ready".into(),
            },
        );
    }
    thread::scope(|scope| -> Result<()> {
        let (send, recv) = mpsc::channel::<Completion>();
        let mut active = 0;
        let mut inference = 0;
        loop {
            for (i, lane) in jobs.iter().enumerate() {
                if states[i] != Status::Waiting {
                    continue;
                }
                let cancelled = live(plan, stop).err();
                let missing = lane
                    .after
                    .is_some_and(|p| matches!(states[p], Status::Failed | Status::Blocked));
                if cancelled.is_some() || missing {
                    let message =
                        cancelled.unwrap_or_else(|| "Required task did not complete.".into());
                    states[i] = Status::Blocked;
                    ledger.record(&format!("work.{i}.blocked"), "blocked", None)?;
                    step(emit, i, "blocked", message.clone());
                    issues.push(Issue {
                        slot: i,
                        message: message.into(),
                    });
                    continue;
                }
                if lane.after.is_some_and(|p| states[p] != Status::Done) {
                    continue;
                }
                let external = plan.calls.get(&i);
                if let Some(call) = external {
                    if plan.calls.iter().any(|(slot, other)| {
                        states[*slot] == Status::Running && other.lock == call.lock
                    }) {
                        continue;
                    }
                }
                let calls = lane.inference();
                if calls && inference >= inference_slots {
                    continue;
                }
                let upstream = lane.after.and_then(|p| {
                    if jobs[p].uses_source() || jobs[p].tool == "mcp" {
                        return None;
                    }
                    results.iter().find(|r| r.slot == p).map(|r| r.text.clone())
                });
                let req = if calls {
                    let c = conn.ok_or("Model unavailable.")?;
                    Some((
                        c,
                        planning::assignment(
                            c,
                            plan.model
                                .as_ref()
                                .is_some_and(|m| m.provider == "Local API"),
                            &plan.goal,
                            lane,
                            upstream.as_deref(),
                            i,
                        ),
                    ))
                } else {
                    None
                };
                let binding = match &req {
                    Some((_, r)) => hash(bytes(r)?),
                    None if external.is_some() => {
                        commitment(i, lane, &plan.preview.files[i], external.unwrap())?
                    }
                    None => hash(bytes(lane)?),
                };
                ledger.record(
                    &format!("work.{i}.{}.prepare", lane.tool),
                    "prepared",
                    Some(binding),
                )?;
                states[i] = Status::Running;
                active += 1;
                if calls {
                    inference += 1
                }
                let label = match external {
                    Some(c) => format!("{} → {} · {}", lane.role, c.summary.label, c.summary.tool),
                    None => format!("{} · {}", lane.role, lane.task),
                };
                step(emit, i, "working", label);
                let tx = send.clone();
                let source = if lane.uses_source() {
                    plan.source.as_ref()
                } else {
                    None
                };
                let table = if lane.tool == "table" {
                    plan.analysis.as_ref()
                } else {
                    None
                };
                scope.spawn(move || {
                    let outcome =
                        std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<_> {
                            live(plan, stop)?;
                            if let Some(call) = external {
                                call.invoke(
                                    plan.dir.parent().ok_or("No workspace.")?,
                                    i,
                                    stop,
                                    || live(plan, stop),
                                )
                            } else if let Some((conn, request)) = req {
                                let raw = chat::call(conn, request, stop)?;
                                let product = work_products::render(&lane.tool, &lane.task, &raw)?;
                                Ok((product, Some(hash(raw))))
                            } else {
                                Ok((fixed(lane, source, table)?, None))
                            }
                        }))
                        .unwrap_or_else(|_| Err("Worker interrupted.".into()));
                    let _ = tx.send(Completion { slot: i, outcome });
                });
            }
            if active == 0 {
                break;
            }
            let Completion { slot: i, outcome } =
                recv.recv().map_err(|_| "Work result unavailable.")?;
            active -= 1;
            let job = &jobs[i];
            if job.inference() {
                inference -= 1;
            }
            let file = &plan.preview.files[i];
            let prefix = format!("work.{i}.{}", job.tool);
            let saved = match outcome {
                Ok((data, original)) => {
                    if let Some(draft) = original {
                        let event = if job.tool == "mcp" {
                            "response"
                        } else {
                            "draft"
                        };
                        ledger.record(&format!("{prefix}.{event}"), "observed", Some(draft))?
                    }
                    if job.tool != "edit"
                        && plan.dir.join(file).extension().and_then(|s| s.to_str())
                            != Some(data.extension)
                    {
                        Err("The output format changed after approval.".into())
                    } else if let Err(error) = live(plan, stop) {
                        Err(error)
                    } else {
                        ledger.record(
                            &format!("{prefix}.write"),
                            "prepared",
                            Some(hash(&data.bytes)),
                        )?;
                        live(plan, stop)
                            .and_then(|_| save(&plan.dir.join(file), &data.bytes))
                            .map(|digest| (digest, data.text))
                    }
                }
                Err(e) => Err(e),
            };
            match saved {
                Ok((digest, text)) => {
                    ledger.record(
                        &format!("{prefix}.readback"),
                        "verified",
                        Some(digest.clone()),
                    )?;
                    step(emit, i, "verified", format!("{file} saved and read back."));
                    states[i] = Status::Done;
                    results.push(Product {
                        review: if job.inference() {
                            review::scan_lane(&plan.goal, &job.tool, &text, &plan.preview.jobs)
                        } else {
                            vec![]
                        },
                        slot: i,
                        role: job.role.clone(),
                        tool: job.tool.clone(),
                        file: file.clone(),
                        text,
                        hash: digest,
                    });
                }
                Err(message) => {
                    states[i] = Status::Failed;
                    ledger.record(&format!("{prefix}.stop"), "failed", None)?;
                    step(emit, i, "failed", message.clone());
                    issues.push(Issue { slot: i, message });
                }
            }
        }
        if states
            .iter()
            .any(|s| matches!(s, Status::Waiting | Status::Running))
        {
            return Err("Unresolved task dependency.".into());
        }
        Ok(())
    })?;
    results.sort_by_key(|p| p.slot);
    issues.sort_by_key(|p| p.slot);
    Ok((results, issues))
}

pub fn run(
    base: &Path,
    plan: Plan,
    approval: &str,
    stop: &AtomicBool,
    emit: impl Fn(Step),
) -> Result<Done> {
    directory(base)?;
    validate_jobs(&plan.preview.jobs)?;
    plan.verify_connections()?;
    let now_ms = now()?;
    if plan.preview.plan_hash != approval
        || hash(&plan.manifest) != approval
        || plan.dir != base.join(format!("work-{}", plan.id))
        || now_ms > plan.preview.expires_utc_ms
        || plan.preview.expires_utc_ms > now_ms + TTL
        || stop.load(Ordering::SeqCst)
    {
        return Err("Plan changed, expired or stopped. Preview it again.".into());
    }
    if let Some(source) = plan.source.as_ref() {
        source.approved_bytes(&source.preview.plan_hash)?;
    }
    let mut opened = plan
        .model
        .as_ref()
        .map(|m| chat::connect(m, true, stop))
        .transpose()?;
    if let (Some((conn, _)), Some(app), Some((m, n))) = (&mut opened, &plan.split, plan.model_use())
    {
        crate::roles::attach(
            app,
            conn,
            m,
            crate::roles::Role::WorkWriter,
            n,
            Some(plan.preview.expires_utc_ms),
        )?;
    }
    if now()? > plan.preview.expires_utc_ms || stop.load(Ordering::SeqCst) {
        return Err("Work cancelled before launch.".into());
    }
    let key = identity(base)?;
    fs::create_dir(&plan.dir).map_err(|_| "Cannot create the new workspace.")?;
    directory(&plan.dir)?;
    create(&plan.dir.join("plan.json"), &plan.manifest)?;
    let grant: serde_json::Value =
        serde_json::from_slice(&plan.manifest).map_err(|e| e.to_string())?;
    let policy = hash(bytes(&grant["grant"])?);
    let chain = Chain::new(
        &plan.dir.join("receipts.jsonl"),
        &plan.id,
        &hash(rand::random::<[u8; 32]>()),
        key,
    )?;
    let mut ledger = Ledger {
        chain,
        plan: approval.into(),
        policy,
        state: approval.into(),
    };
    ledger.record("work.approve", "prepared", None)?;
    let (results, issues) = schedule(
        &plan,
        opened.as_ref().map(|(c, _)| c),
        crate::compute::width(opened.as_ref().and_then(|(_, host)| host.as_ref()).map(|h| &h.launch)),
        &mut ledger,
        stop,
        &emit,
    )?;
    let validate_outputs = || -> Result<()> {
        if read(&plan.dir.join("plan.json"), BYTES)? != plan.manifest {
            return Err("Stored plan changed. Inspect the workspace.".into());
        }
        for product in &results {
            if hash(read(&plan.dir.join(&product.file), BYTES)?) != product.hash {
                return Err("A saved file changed. Inspect the workspace.".into());
            }
        }
        Ok(())
    };
    let checked = validate_outputs();
    let complete = checked.is_ok() && issues.is_empty() && results.len() == plan.preview.jobs.len();
    ledger.record(
        if complete {
            "work.complete"
        } else {
            "work.partial"
        },
        if complete { "verified" } else { "failed" },
        None,
    )?;
    let anchor = ledger.chain.anchor.clone();
    drop(ledger);
    verify(
        &read(&plan.dir.join("receipts.jsonl"), 1024 * 1024)?,
        &anchor,
    )?;
    create(&plan.dir.join("anchor.json"), &bytes(&anchor)?)?;
    checked?;
    validate_outputs()?;
    if read(&plan.dir.join("anchor.json"), 4096)? != bytes(&anchor)? {
        return Err("Stored receipt anchor changed. Inspect the workspace.".into());
    }
    let total = plan.preview.jobs.len();
    let noun = if total == 1 { "file" } else { "files" };
    let mut message = if !plan.calls.is_empty() {
        format!("{} of {total} {noun} verified. Tool results are server reports. Confirm external changes in the connected apps.",results.len())
    } else if plan
        .model
        .as_ref()
        .is_some_and(|m| online::is_online(&m.provider))
    {
        format!(
            "{} of {total} local {noun} verified using approved online requests.",
            results.len()
        )
    } else if complete {
        format!(
            "{} {noun} saved and verified. Nothing sent or published.",
            results.len()
        )
    } else {
        format!(
            "{} of {total} {noun} verified. Review incomplete tasks before retrying.",
            results.len()
        )
    };
    let flagged = results.iter().filter(|p| !p.review.is_empty()).count();
    if flagged != 0 {
        message.push_str(&format!(
            " Review details in {flagged} draft{}.",
            if flagged == 1 { "" } else { "s" }
        ));
    } else if results
        .iter()
        .any(|p| plan.preview.jobs[p.slot].inference())
    {
        message.push_str(" Check draft facts before sharing.");
    }
    let mut done = Done {
        seal: String::new(),
        complete,
        results,
        issues,
        folder: plan.preview.folder,
        anchor,
        plan_hash: approval.to_owned(),
        message,
    };
    done.seal = hash(bytes(&done)?);
    Ok(done)
}
