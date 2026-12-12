// SPDX-License-Identifier: MIT
//! Only trusted Rust success paths publish observations. The webview can
//! reference these by run ID but cannot create or modify them.
use super::*;

#[derive(Clone)]
pub(super) struct Observation {
    pub(super) anchor: Anchor,
    pub(super) seq: u64,
    pub(super) scope: String,
    pub(super) summary: String,
    tool: &'static str,
    pub(super) ticket: Option<transfer::Ticket>,
    pub(super) export: Option<export::Record>,
}
fn canonical(tool: &str, subject: &str, count: usize) -> String {
    let text = match tool {
        "office" | "control" | "launch" => {
            let s = subject.trim().to_ascii_lowercase();
            s.strip_prefix("microsoft ").unwrap_or(&s).to_string()
        }
        "calculator" => subject.replace(' ', "").replace('×', "*").replace('−', "-"),
        _ => subject.to_owned(),
    };
    let domain = if tool == "research" {
        "queue.result.v2"
    } else {
        "queue.result.v1"
    };
    hash(format!("{domain}/{tool}/{count}/{text}"))
}

impl Journal {
    fn observed(
        &mut self,
        a: &Anchor,
        tool: &'static str,
        subject: &str,
        count: usize,
        summary: String,
    ) {
        if self.revisions.is_empty()
            || subject.trim().is_empty()
            || self.results.contains_key(&a.run)
            || self.revisions.values().any(|v| {
                v.accepted
                    .values()
                    .any(|item| item.observation.anchor.run == a.run)
            })
        {
            return;
        }
        let scope = canonical(tool, subject, count);
        if !self.revisions.values().any(|r| {
            r.jobs.iter().enumerate().any(|(i, job)| {
                !r.accepted.contains_key(&i)
                    && job.after.is_none_or(|p| r.accepted.contains_key(&p))
                    && job.input.is_none()
                    && job.tool == tool
                    && canonical(tool, &job.subject, job.count) == scope
            })
        }) {
            return;
        }
        self.insert_observation(a, tool, scope, summary, None);
    }
    fn insert_observation(
        &mut self,
        a: &Anchor,
        tool: &'static str,
        scope: String,
        summary: String,
        ticket: Option<transfer::Ticket>,
    ) {
        if self.results.len() >= LIMIT {
            if let Some(id) = self
                .results
                .iter()
                .min_by_key(|(_, s)| s.seq)
                .map(|(k, _)| k.clone())
            {
                self.results.remove(&id);
            }
        }
        let seq = self.next();
        self.results.insert(
            a.run.clone(),
            Observation {
                ticket,
                export: None,
                anchor: a.clone(),
                seq,
                scope,
                tool,
                summary,
            },
        );
    }
    pub(crate) fn linked_notepad(&mut self, ticket: transfer::Ticket, a: &Anchor) {
        self.insert_observation(a, "notepad", ticket.anchor.final_hash.clone(),
            format!("The separate verified copy matches the Calculator result from task {}. Notepad remains unsaved.", ticket.source + 1), Some(ticket));
    }
    pub(super) fn record_export(&mut self, record: export::Record) -> Result<()> {
        let anchor = record.anchor().clone();
        check(!self.results.contains_key(&anchor.run))?;
        self.insert_observation(
            &anchor,
            "research_export",
            record.scope(),
            record.summary(),
            None,
        );
        self.results.get_mut(&anchor.run).ok_or(BAD)?.export = Some(record);
        Ok(())
    }
    pub(crate) fn launch(&mut self, name: &str, a: &Anchor) {
        self.observed(
            a,
            "launch",
            name,
            1,
            "Windows accepted a launch request. No visible window or app action was confirmed."
                .into(),
        )
    }
    pub(crate) fn control(
        &mut self,
        name: &str,
        role: &str,
        label: &str,
        action: &str,
        a: &Anchor,
    ) {
        self.observed(a,"control",name,1,format!("{name} · {action} on {label} ({role}) returned a verified state. Confirm this is the intended control."))
    }
    pub(crate) fn calculator(&mut self, expr: &str, a: &Anchor) {
        self.observed(
            a,
            "calculator",
            expr,
            1,
            "Calculator returned the expected value for the expression.".into(),
        )
    }
    pub(crate) fn notepad(&mut self, text: &str, a: &Anchor) {
        self.observed(
            a,
            "notepad",
            text,
            1,
            "The verified copy matches the draft. Notepad remains unsaved.".into(),
        )
    }
    pub(crate) fn office(&mut self, files: &[String], a: &Anchor) {
        let [name] = files else { return };
        let app = match name.as_str() {
            "Brief.docx" => "Word",
            "Table.xlsx" => "Excel",
            _ => return,
        };
        self.observed(
            a,
            "office",
            app,
            1,
            format!("{name} was saved and verified. Check that its contents meet the task."),
        )
    }
    pub(crate) fn work(&mut self, (goal, external): (String, bool), done: &crate::dispatch::Done) {
        if !done.complete
            || !done.issues.is_empty()
            || done.results.is_empty()
            || external != done.results.iter().any(|r| r.tool == "mcp")
        {
            return;
        }
        let summary = if external {
            "A connected tool returned a response. Confirm its actual effect separately."
        } else {
            "The local files match their signed hashes. Check the contents before accepting."
        };
        self.observed(
            &done.anchor,
            if external { "approval" } else { "files" },
            &goal,
            1,
            summary.into(),
        )
    }
    pub(crate) fn photos(&mut self, query: &str, count: usize, a: &Anchor) {
        self.observed(
            a,
            "photos",
            query,
            count,
            format!(
                "{count} image previews were saved with source records. Check their relevance."
            ),
        )
    }
    pub(crate) fn research(&mut self, query: &str, count: usize, a: &Anchor) {
        // Only complete collections are submitted here. Check the original
        // request and actual counts again against the signed cache at acceptance.
        if crate::research::validate(query, count).is_ok() {
            self.observed(a,"research",query,count,format!("{count} of {count} requested indexed abstracts were collected. Full articles and factual claims were not verified."))
        }
    }
    pub(crate) fn local(&mut self, query: &str, count: usize, a: &Anchor) {
        if count > 0 {
            self.observed(a,"local",query,1,format!("{count} filename matches were observed at search time. No file contents are transferred."))
        }
    }
}

impl Observation {
    pub(super) fn matches(&self, j: &Row) -> bool {
        if let Some(export) = &self.export {
            return self.tool == "research_export"
                && export.matches(j)
                && self.scope == export.scope();
        }
        if let Some(ticket) = &self.ticket {
            return self.tool == "notepad"
                && j.tool == "notepad"
                && j.input == Some(Input::Calculator)
                && j.after == Some(ticket.source)
                && self.scope == ticket.anchor.final_hash;
        }
        j.input.is_none()
            && self.tool == j.tool
            && self.scope == canonical(&j.tool, &j.subject, j.count)
    }
    pub(super) fn verify(&self, base: &Path, t: &Task, stop: &AtomicBool) -> Result<()> {
        running(stop)?;
        if let Some(export) = &self.export {
            check(self.scope == export.scope() && bytes(export.anchor())? == bytes(&self.anchor)?)?;
            return export.verify(base, t, stop);
        }
        let (prefix, last, status) = match self.tool {
            "launch" => ("launch", "launch.request", "observed"),
            "control" => ("access", "access.readback", "verified"),
            "notepad" => ("windows", "notepad.snapshot", "verified"),
            "calculator" => ("windows", "windows.0.Calculator.equalButton", "verified"),
            "office" => ("windows", "office.complete", "verified"),
            "files" | "approval" => ("work", "work.complete", "verified"),
            "photos" => ("photos", "gallery.finish", "verified"),
            "research" => ("research", "research.collection", "observed"),
            "local" => ("find", "local.find", "observed"),
            _ => return Err(SCOPE.into()),
        };
        let a = &self.anchor;
        let rows = ledger(base, prefix, a)?;
        let r = rows.last().ok_or(BAD)?;
        check(r.tool_invocations == [last] && r.status == status)?;
        let dir = base.join(format!("{prefix}-{}", a.run));
        match self.tool {
            "files" | "approval" => {
                let done = t.desk.finished.get(&a.run).ok_or(BAD)?;
                check(bytes(&done.anchor)? == bytes(a)?)?;
                done.validated_outputs(base)?;
            }
            "research" => {
                let entry = t.research.get(&a.run)?;
                check(
                    entry.complete
                        && entry.abstracts == entry.requested
                        && entry
                            .sources
                            .iter()
                            .filter(|s| s.kind == "abstract")
                            .count()
                            == entry.requested
                        && self.scope == canonical("research", &entry.query, entry.requested)
                        && bytes(&entry.anchor)? == bytes(a)?,
                )?;
            }
            "photos" => {
                t.gallery_replays
                    .get(&a.run)
                    .ok_or(BAD)?
                    .open(base, &a.run, stop)?;
            }
            "calculator" => {
                crate::windows::replay::load(&dir, a)?;
            }
            "launch" | "control" | "notepad" | "office" => {
                let raw = read_output(&dir.join("plan.json"), 65536)?;
                check(hash(&raw) == r.plan_hash)?;
                if self.tool == "notepad" {
                    check(
                        hash(read_output(&dir.join("Verified.txt"), 65536)?) == r.post_state_hash,
                    )?;
                    if let Some(ticket) = &self.ticket {
                        ticket.verify_stamp(base)?;
                        ticket.verify_destination(&raw, &rows)?;
                    } else {
                        if let Ok(plan) = serde_json::from_slice::<Value>(&raw) {
                            check(plan.get("result").is_none())?;
                        }
                    }
                } else if self.tool == "office" {
                    let (app, name) = if self.scope == canonical("office", "Word", 1) {
                        ("Word", "Brief.docx")
                    } else {
                        ("Excel", "Table.xlsx")
                    };
                    let saved = rows
                        .iter()
                        .find(|s| {
                            s.tool_invocations == [format!("office.{app}.save")]
                                && s.status == "verified"
                        })
                        .ok_or(BAD)?;
                    check(
                        hash(read_output(&dir.join(name), 8 * 1024 * 1024)?)
                            == saved.post_state_hash,
                    )?;
                }
            }
            _ => {}
        }
        running(stop)
    }
}
