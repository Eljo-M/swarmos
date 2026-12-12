// SPDX-License-Identifier: MIT
//! One immutable, explicitly approved batch. Independent public reads can overlap
//! without making the task mutex reentrant or exposing one reader's input to another.
mod journal;
mod plan;
#[cfg(test)]
mod tests;

use crate::{
    gallery, permissions,
    proof::{Anchor, Result},
    research, root, work, Session, Task,
};
pub use plan::Request;
use plan::{Lane, Plan, Tool};
use serde::Serialize;
use std::{
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};
use tauri::{AppHandle, Emitter, State};

const INTERRUPTED: &str =
    "Public reads stopped. A request already sent may have reached its provider.";
const UNAVAILABLE: &str =
    "This read did not finish. Check your connection and try this topic again.";
const INTEGRITY: &str = "Could not verify the batch. Review the saved files before retrying.";

fn active(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(INTERRUPTED.into())
    } else {
        Ok(())
    }
}

enum Received {
    Photos(gallery::Done),
    Research(research::Entry),
}

#[derive(Clone, Serialize)]
#[serde(untagged)]
enum Data {
    Photos(gallery::Done),
    Research(research::Collection),
}
impl Data {
    fn anchor(&self) -> &Anchor {
        match self {
            Self::Photos(p) => p.anchor(),
            Self::Research(r) => &r.anchor,
        }
    }
    fn delivered(&self) -> usize {
        match self {
            Self::Photos(p) => p.delivered(),
            Self::Research(r) => r.abstracts,
        }
    }
}

#[derive(Clone, Serialize)]
struct Row {
    index: usize,
    tool: Tool,
    workers: usize,
    data: Option<Data>,
    error: Option<&'static str>,
}
impl Row {
    fn collect(
        task: &mut Task,
        base: &Path,
        lane: &Lane,
        outcome: Result<Received>,
    ) -> Result<Self> {
        let data = match outcome {
            Ok(Received::Photos(p)) if lane.tool == Tool::Photos => {
                p.retain(task, base);
                Some(Data::Photos(p))
            }
            Ok(Received::Research(entry)) if lane.tool == Tool::Research => {
                Some(Data::Research(task.research.store(entry)?))
            }
            Ok(_) => return Err(INTEGRITY.into()),
            Err(_) => None,
        };
        Ok(Self {
            index: lane.index,
            tool: lane.tool,
            workers: lane.workers,
            error: data.is_none().then_some(UNAVAILABLE),
            data,
        })
    }
}

#[derive(Serialize)]
pub struct Batch {
    id: String,
    workers: usize,
    results: Vec<Row>,
    anchor: Anchor,
}

#[derive(Clone, Serialize)]
struct Event<'a, T: Serialize> {
    id: &'a str,
    index: usize,
    tool: Tool,
    workers: usize,
    stage: &'static str,
    #[serde(skip_serializing_if = "Option::is_none")]
    detail: Option<T>,
    #[serde(skip_serializing_if = "Option::is_none")]
    result: Option<&'a Row>,
}

fn event<T: Serialize + Clone>(
    app: &AppHandle,
    id: &str,
    lane: &Lane,
    stage: &'static str,
    detail: Option<T>,
    result: Option<&Row>,
) -> Result<()> {
    app.emit(
        "read-step",
        Event {
            id,
            index: lane.index,
            tool: lane.tool,
            workers: lane.workers,
            stage,
            detail,
            result,
        },
    )
    .map_err(|_| "Desktop connection interrupted.".into())
}

fn read(
    app: &AppHandle,
    base: &Path,
    picks: &gallery::Picks,
    id: &str,
    lane: &Lane,
    stop: &AtomicBool,
) -> Result<Received> {
    active(stop)?;
    event::<()>(app, id, lane, "start", None, None)?;
    match lane.tool {
        Tool::Photos => {
            let r = gallery::Request::for_read(&lane.query, lane.count, lane.workers)?;
            gallery::approved_read(base, &r, picks, stop, |step| {
                event(app, id, lane, "update", Some(step), None)
            })
            .map(Received::Photos)
        }
        Tool::Research => {
            research::approved_read(base, &lane.query, lane.count, lane.workers, stop, |step| {
                let _ = event(app, id, lane, "update", Some(step), None);
            })
            .map(Received::Research)
        }
    }
}

/// Consume results as soon as a worker finishes. Only the consumer can mutate
/// the session. Jobs waiting for budget never receive credentials or previous
/// output. A failed public provider leaves its siblings free to finish.
fn schedule<T: Send>(
    plan: &Plan,
    stop: &AtomicBool,
    start: impl Fn(&Lane) -> Result<()>,
    execute: impl Fn(&Lane) -> Result<T> + Sync,
    mut finish: impl FnMut(&Lane, Result<T>) -> Result<()>,
) -> Result<()> {
    thread::scope(|scope| {
        let (tx, rx) = mpsc::channel::<(usize, Result<T>)>();
        let mut available = plan.workers;
        let mut next = 0;
        let mut completed = 0;
        while completed < plan.jobs.len() {
            active(stop)?;
            while let Some(lane) = plan.jobs.get(next) {
                if lane.workers > available {
                    break;
                }
                active(stop)?;
                start(lane)?;
                active(stop)?;
                let (send, run) = (tx.clone(), &execute);
                scope.spawn(move || {
                    let outcome = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
                        active(stop)?;
                        run(lane)
                    }))
                    .unwrap_or_else(|_| Err(UNAVAILABLE.into()));
                    let _ = send.send((lane.index, outcome));
                });
                available -= lane.workers;
                next += 1;
            }
            if completed == next {
                return Err(INTEGRITY.into());
            }
            let (index, result) = rx.recv().map_err(|_| INTERRUPTED)?;
            active(stop)?;
            let lane = &plan.jobs[index];
            if let Err(err) = finish(lane, result) {
                stop.store(true, Ordering::SeqCst);
                return Err(err);
            }
            available += lane.workers;
            completed += 1;
        }
        active(stop)
    })
}

fn run(
    app: &AppHandle,
    base: &Path,
    task: &mut Task,
    picks: &gallery::Picks,
    plan: Plan,
    stop: &AtomicBool,
) -> Result<Batch> {
    active(stop)?;
    let mut log = journal::Journal::start(base, &plan)?;
    // All lane capabilities are signed before any public access is attempted.
    let mut results = Vec::with_capacity(plan.jobs.len());
    schedule(
        &plan,
        stop,
        |_| Ok(()),
        |lane| read(app, base, picks, &plan.id, lane, stop),
        |lane, outcome| {
            let row = Row::collect(task, base, lane, outcome)?;
            log.observe(lane, &row)?;
            active(stop)?;
            event(app, &plan.id, lane, "finish", None::<()>, Some(&row))?;
            results.push(row);
            Ok(())
        },
    )?;
    active(stop)?;
    results.sort_by_key(|r| r.index);
    let anchor = log.finish(&plan)?;
    active(stop)?;
    let label = format!("reads-{}", anchor.run);
    task.chat.exports.insert(label.clone(), base.join(&label));
    Ok(Batch {
        id: plan.id,
        workers: plan.workers,
        results,
        anchor,
    })
}

#[tauri::command]
pub async fn parallel_read(
    app: AppHandle,
    state: State<'_, Session>,
    request: Request,
) -> Result<Batch> {
    let picks = state.picks.clone();
    work(state, move |task, stop| {
        let plan = Plan::compile(request)?;
        active(stop)?;
        permissions::approve(&app, "Read public sources?", &plan.prompt(), stop)?;
        active(stop)?;
        run(&app, &root(&app)?, task, &picks, plan, stop)
    })
    .await
}
