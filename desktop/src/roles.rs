// SPDX-License-Identifier: MIT
//! Explicit role routes. Model output can never select a destination. Switching
//! local models drops the previous child before reserving the next host.
mod gate;
pub(crate) mod quality;
pub mod review;
#[cfg(test)]
mod tests;

use crate::{
    chat::{self, Connection, Conversation},
    endpoints,
    library::{self, Model},
    online, permissions,
    planner::Host,
    proof::*,
};
use serde::{Deserialize, Serialize};
use std::sync::atomic::{AtomicBool, Ordering};

pub use gate::Gate;

#[cfg(test)]
pub(crate) fn fixture_gate(m: &Model, r: Role) -> Gate {
    Gate::build(
        m,
        r,
        1,
        None,
        Some("loopback test only".into()),
        Box::new(|_, _, _| Ok(())),
    )
    .unwrap()
}

#[derive(Deserialize, Serialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Routes {
    pub planner: String,
    pub worker: String,
    pub reviewer: String,
}
#[derive(Serialize, Clone)]
pub struct Credit {
    role: &'static str,
    model: String,
    provider: String,
    calls: usize,
}
pub struct Team {
    pub planner: Model,
    pub worker: Model,
    pub reviewer: Model,
}
pub(super) fn select(c: &Conversation, id: &str) -> Result<Model> {
    let mut matched = c.library.iter().filter(|m| m.id == id);
    let m = matched
        .next()
        .ok_or("Choose an available model for every role.")?;
    if matched.next().is_some()
        || id.len() != 64
        || !id.bytes().all(|b| b.is_ascii_hexdigit())
        || m.label.is_empty()
        || m.label.chars().any(char::is_control)
        || online::sensitive(&m.label)
    {
        return Err("Refresh the model library and review the selected roles.".into());
    }
    Ok(m.clone())
}
fn ready(m: &Model) -> Result<()> {
    if online::is_online(&m.provider) {
        online::connect(m)?;
    } else if endpoints::is_server(m) {
        endpoints::destination(m)?;
    } else {
        library::verify_selection(m)?;
    }
    Ok(())
}
impl Routes {
    pub fn resolve(&self, c: &Conversation, selected: &str, swarm: bool) -> Result<Team> {
        if !swarm || selected != self.planner {
            return Err(
                "Use a swarm mode and choose the displayed planner before splitting roles.".into(),
            );
        }
        let t = Team {
            planner: select(c, &self.planner)?,
            worker: select(c, &self.worker)?,
            reviewer: select(c, &self.reviewer)?,
        };
        for m in [&t.planner, &t.worker, &t.reviewer] {
            ready(m)?
        }
        Ok(t)
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Role {
    Planner,
    Worker,
    Reviewer,
    WorkPlanner,
    WorkWriter,
    WorkReview,
}
impl Role {
    pub fn name(self) -> &'static str {
        match self {
            Self::Planner => "Planner",
            Self::Worker => "Worker",
            Self::Reviewer => "Reviewer",
            Self::WorkPlanner => "Project planner",
            Self::WorkWriter => "Project worker",
            Self::WorkReview => "Document reviewer",
        }
    }
    fn limits(self) -> (usize, u64) {
        match self {
            Self::Planner => (3, 420),
            Self::Worker => (4, 230),
            Self::Reviewer => (2, 384),
            Self::WorkPlanner => (2, 600),
            Self::WorkWriter => (6, 640),
            Self::WorkReview => (1, 512),
        }
    }
    fn disclosure(self) -> &'static str {
        match self{
            Self::Planner=>"Plan this task using its current message and any included figures.",
            Self::Worker=>"Draft assigned contributions using this task and the planner's selected instructions.",
            Self::Reviewer=>"Prepare a final answer using this task and any selected worker contributions.",
            Self::WorkReview=>"Review a selected, checked local document preview as untrusted text. No files or tools are attached.",
            Self::WorkPlanner|Self::WorkWriter=>"Use only the current reviewed project.",
        }
    }
}

pub fn attach(
    app: &tauri::AppHandle,
    conn: &mut Connection,
    m: &Model,
    role: Role,
    limit: usize,
    expires_ms: Option<u64>,
) -> Result<()> {
    conn.role_gate = Some(Gate::new(app, m, role, limit, expires_ms)?);
    Ok(())
}

/// Owned for only one phase. A new phase with the same direct GGUF can
/// retain its process, but no independently operated grant is carried over.
pub struct Phase {
    pub conn: Connection,
    pub host: Option<Host>,
    model: Model,
}
impl Phase {
    pub fn open(
        app: &tauri::AppHandle,
        m: &Model,
        role: Role,
        limit: usize,
        stop: &AtomicBool,
        previous: Option<Self>,
    ) -> Result<Self> {
        if stop.load(Ordering::SeqCst) {
            return Err("Role routing stopped.".into());
        }
        if limit == 0 || limit > role.limits().0 {
            return Err("Invalid role request limit.".into());
        }
        if let Some(mut prior) = previous {
            if prior.host.is_some() && prior.model.id == m.id {
                attach(app, &mut prior.conn, m, role, limit, None)?;
                return Ok(prior);
            }
            drop(prior);
        }
        ready(m)?;
        // Endpoint metadata needs its own authority before the text review.
        // The direct cloud connection only binds a key, with no network I/O.
        if endpoints::is_server(m) {
            let purpose = format!(
                "{} · {}\nEach outgoing text request requires a separate review.",
                role.name(),
                role.disclosure()
            );
            permissions::confirm_model(app, m, &purpose, limit, stop)?;
        }
        let (mut conn, host) = chat::connect(m, true, stop)?;
        attach(app, &mut conn, m, role, limit, None)?;
        Ok(Self {
            conn,
            host,
            model: m.clone(),
        })
    }
    pub fn unsplit(m: &Model, dual: bool, stop: &AtomicBool) -> Result<Self> {
        let (conn, host) = chat::connect(m, dual, stop)?;
        Ok(Self {
            conn,
            host,
            model: m.clone(),
        })
    }
    pub fn credit(&self) -> Result<Option<Credit>> {
        let Some(gate) = &self.conn.role_gate else {
            return Ok(None);
        };
        let calls = gate.used()?;
        Ok((calls != 0).then(|| Credit {
            role: gate.role.name(),
            model: self.model.label.clone(),
            provider: self.model.provider.clone(),
            calls,
        }))
    }
}
