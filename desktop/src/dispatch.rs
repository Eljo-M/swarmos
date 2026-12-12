// SPDX-License-Identifier: MIT
//! An editable work graph. Every capability has a concrete implementation and
//! an operator-visible effect. The model can propose choices, never grant them.
mod execute;
mod formats;
mod planning;
mod review;
#[cfg(test)]
mod tests;
use crate::{
    audit::{directory, token},
    chat,
    library::Model,
    mcp, online,
    proof::*,
    seats::Analysis,
    source_tool, work_products,
};
pub use execute::run;
pub(crate) fn read_output(path: &Path, max: usize) -> Result<Vec<u8>> {
    execute::read(path, max)
}
pub(crate) use planning::training_target;
pub use planning::{propose, Proposal};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{SystemTime, UNIX_EPOCH},
};

const LIMIT: usize = 6;
const BYTES: usize = 256 * 1024;
const TTL: u64 = 15 * 60 * 1000;
#[derive(Clone, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub struct Lane {
    pub role: String,
    pub task: String,
    pub tool: String,
    pub after: Option<usize>,
}
impl Lane {
    fn inference(&self) -> bool {
        work_products::extension(&self.tool).is_some()
    }
    fn uses_source(&self) -> bool {
        matches!(self.tool.as_str(), "inspect" | "edit")
    }
}
fn one_line(s: &str, n: usize) -> bool {
    s == s.trim()
        && !s.is_empty()
        && s.chars().count() <= n
        && !s
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
}
fn validate_goal(goal: &str) -> Result<()> {
    if goal.trim().is_empty() || goal.chars().count() > 2400 || goal.contains('\0') {
        return Err("Describe the goal in 1–2,400 characters.".into());
    }
    Ok(())
}
fn validate_jobs(jobs: &[Lane]) -> Result<()> {
    if jobs.is_empty() || jobs.len() > LIMIT {
        return Err("Choose one through six tasks.".into());
    }
    let mut seen = std::collections::HashSet::new();
    let mut fixed = std::collections::HashSet::new();
    for (i, j) in jobs.iter().enumerate() {
        if !(1..=24).contains(&j.role.len())
            || !j.role.bytes().all(|b| b.is_ascii_alphabetic())
            || !one_line(&j.task, 240)
            || j.task.chars().count() < 3
        {
            return Err(format!("Check the role and assignment for task {}.", i + 1));
        }
        if j.after.is_some_and(|prev| prev >= i) {
            return Err("Each dependency must be an earlier task.".into());
        }
        if !j.inference() && j.tool != "mcp" {
            if !j.uses_source() && j.tool != "table" {
                return Err("This operation is unavailable.".into());
            }
            if !fixed.insert(j.tool.as_str()) {
                return Err("Use each selected source operation once.".into());
            }
        }
        if j.tool != "mcp" && !seen.insert((&j.tool, j.task.to_lowercase())) {
            return Err("Give each specialist a distinct assignment.".into());
        }
    }
    Ok(())
}
fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Invalid system clock.")?
        .as_millis()
        .try_into()
        .map_err(|_| "Clock unavailable.".to_string())
}
#[derive(Serialize, Clone)]
pub struct Preview {
    pub mcp: Vec<mcp::Summary>,
    pub plan_hash: String,
    pub folder: String,
    pub files: Vec<String>,
    pub jobs: Vec<Lane>,
    pub note: String,
    pub model_label: String,
    pub change: Option<source_tool::Change>,
    pub expires_utc_ms: u64,
}
#[derive(Clone)]
pub struct Plan {
    split: Option<tauri::AppHandle>,
    seal: String,
    id: String,
    dir: PathBuf,
    goal: String,
    model: Option<Model>,
    source: Option<source_tool::Plan>,
    analysis: Option<Analysis>,
    manifest: Vec<u8>,
    pub calls: BTreeMap<usize, mcp::Bound>,
    pub preview: Preview,
}
#[derive(Default)]
pub struct Workspace {
    pub pending: Option<Plan>,
    pub source: Option<source_tool::Plan>,
    pub finished: std::collections::HashMap<String, Done>,
}
#[derive(Serialize, Clone)]
pub struct Product {
    #[serde(skip_serializing_if = "Vec::is_empty")]
    pub review: Vec<&'static str>,
    pub slot: usize,
    pub role: String,
    pub tool: String,
    pub file: String,
    pub text: String,
    pub hash: String,
}
#[derive(Serialize, Clone)]
pub struct Issue {
    pub slot: usize,
    pub message: String,
}
#[derive(Serialize, Clone)]
pub struct Done {
    #[serde(skip)]
    seal: String,
    pub complete: bool,
    pub issues: Vec<Issue>,
    pub folder: String,
    pub anchor: Anchor,
    pub plan_hash: String,
    pub results: Vec<Product>,
    pub message: String,
}
#[derive(Serialize, Clone)]
pub struct Step {
    pub slot: usize,
    pub stage: &'static str,
    pub message: String,
}
fn extension(tool: &str, source: Option<&source_tool::Plan>) -> Result<String> {
    match tool {
        "inspect" => Ok("txt".into()),
        "mcp" => Ok("json".into()),
        "table" => Ok("tsv".into()),
        "edit" => {
            let s = source
                .ok_or("Select a source file.")?
                .preview
                .extension
                .to_ascii_lowercase();
            // Keep common non-executable text-source types. Shell associations
            // for active content or an unrecognized format must not run a copy.
            Ok(
                if matches!(
                    s.as_str(),
                    "rs" | "go"
                        | "ts"
                        | "tsx"
                        | "jsx"
                        | "cpp"
                        | "c"
                        | "h"
                        | "cs"
                        | "json"
                        | "toml"
                        | "css"
                        | "md"
                        | "txt"
                        | "yaml"
                        | "yml"
                        | "java"
                        | "kt"
                        | "swift"
                        | "sql"
                ) {
                    s
                } else {
                    "txt".into()
                },
            )
        }
        other => work_products::extension(other)
            .map(str::to_string)
            .ok_or_else(|| "Unknown tool.".into()),
    }
}
pub fn prepare(
    base: &Path,
    library: &chat::Conversation,
    selected: Option<&source_tool::Plan>,
    goal: String,
    id: &str,
    jobs: Vec<Lane>,
    find: &str,
    replace: &str,
    calls: BTreeMap<usize, mcp::Bound>,
) -> Result<Plan> {
    directory(base)?;
    validate_goal(&goal)?;
    validate_jobs(&jobs)?;
    check_calls(&jobs, &calls)?;
    let uses_model = jobs.iter().any(Lane::inference);
    let model = if uses_model {
        Some(planning::model(&library.library, id)?)
    } else {
        None
    };
    let has_edit = jobs.iter().any(|j| j.tool == "edit");
    let source = if jobs.iter().any(Lane::uses_source) {
        Some(
            selected
                .ok_or("Choose a local file first.")?
                .with_edit(if has_edit {
                    Some((find, replace))
                } else {
                    None
                })?,
        )
    } else {
        None
    };
    let analysis = if jobs.iter().any(|j| j.tool == "table") {
        Some(
            library
                .analysis
                .clone()
                .ok_or("Review a CSV before adding a table operation.")?,
        )
    } else {
        None
    };
    let cloud = model.as_ref().filter(|m| online::is_online(&m.provider));
    let mut critical = BTreeSet::new();
    let mut domains = BTreeSet::new();
    let mut apps = BTreeSet::new();
    if let Some(m) = &model {
        apps.insert("configured-model".to_string());
        if m.provider.ends_with(" API") {
            domains.insert("127.0.0.1".to_owned());
        }
    }
    if let Some(m) = cloud {
        domains.insert(online::domain(&m.provider)?.to_owned());
        critical.extend(["external_send", "external_billing"].map(str::to_string));
    }
    for c in calls.values() {
        apps.insert(c.handle());
        if let Some(host) = c.domain()? {
            domains.insert(host);
        }
        critical.extend(["mcp", "mcp_call", "external_send"].map(str::to_string));
    }
    let mut files = Vec::new();
    let mut nodes = Vec::new();
    let mut grants = std::collections::BTreeSet::new();
    let run = token();
    let dir = base.join(format!("work-{run}"));
    let expires = now()?.checked_add(TTL).ok_or("Invalid plan lifetime.")?;
    for (i, j) in jobs.iter().enumerate() {
        let suffix = extension(&j.tool, source.as_ref())?;
        let file = format!("{:02}-{}-{}.{}", i + 1, j.role, j.tool, suffix);
        grants.insert(j.tool.to_owned());
        let source_pin = source
            .as_ref()
            .filter(|_| j.uses_source())
            .map(|p| &p.preview.plan_hash);
        let csv_pin = analysis
            .as_ref()
            .filter(|_| j.tool == "table")
            .map(|a| &a.anchor.final_hash);
        let binding = model
            .as_ref()
            .filter(|_| j.inference())
            .map(|m| (&m.id, &m.provider, &m.label, m.bytes, m.parts));
        let mut args = hash(bytes(&(
            "desktop.work.v1",
            j,
            &file,
            source_pin,
            csv_pin,
            binding,
        ))?);
        let gate = j.tool == "mcp" || j.inference() && cloud.is_some();
        if gate {
            critical.insert(j.tool.clone());
        }
        if let Some(call) = calls.get(&i) {
            args = commitment(i, j, &file, call)?;
        }
        let needs: Vec<String> = j
            .after
            .map(|p| format!("task-{}", p + 1))
            .into_iter()
            .collect();
        nodes.push(json!({"id":format!("task-{}",i+1),"agent":format!("{}-{}",j.role,i+1),
            "needs":needs,"actions":[{"tool":j.tool,"target":format!("out-{}",i+1),"arguments_hash":args,
              "assertion":hash("new-local-file/byte-readback/v1"),"critical":gate}]}));
        files.push(file)
    }
    // v1 cost is the amount SwarmOS may spend without a new human decision.
    // BYO online accounts always require a separate, bounded native decision.
    let dag = json!({"v":1,"run":run,"revision":0,"goal_hash":hash(&goal),
        "grant":{"roots":[format!("work-{run}")],"domains":domains,"apps":apps,"tools":grants,"critical":critical,
            "cost_micros":0,"bytes":BYTES*jobs.len(),"expires_utc_ms":expires},
        "nodes":nodes});
    let manifest = bytes(&dag)?;
    let mut note=String::from("Creates a new local folder. No email delivery, publishing, code execution or edits to the original file.");
    if !calls.is_empty() {
        note="Each connected agent calls one tool once. Only the displayed arguments go to that server. Apps can make external changes or incur charges. Check their state before retrying. Links to connected tasks only set order. Tool results stay out of prompts.".into();
    }
    if uses_model {
        note.push_str(" The chosen model receives the goal and each assigned task. A linked draft or table can be shared with a later model task. Links to and from file tools only set execution order. Source file contents stay local.");
        if let Some(m) = cloud {
            note.push_str(&format!(" {} receives this text. Your provider may charge for each assignment. Approval is required for this run.",m.provider));
        } else if model.as_ref().is_some_and(|m| m.provider.ends_with(" API")) {
            note.push_str(" A local API may forward requests elsewhere.")
        }
    }
    if let Some(s) = &source {
        note.push_str(&format!(
            " Selected file · {} · {} bytes.",
            s.preview.name, s.preview.bytes
        ));
    }
    if let Some(table) = &analysis {
        note.push_str(&format!(
            " Reviewed CSV · {} columns · receipt {:.12}.",
            table.columns.len(),
            table.anchor.final_hash
        ));
    }
    let preview = Preview {
        mcp: calls.values().map(|c| c.summary.clone()).collect(),
        plan_hash: hash(&manifest),
        folder: dir.to_string_lossy().into_owned(),
        files,
        jobs,
        note,
        model_label: model.as_ref().map(|m| m.label.clone()).unwrap_or_else(|| {
            if calls.is_empty() {
                "Local tools only".into()
            } else {
                "Connected tools · no model".into()
            }
        }),
        change: source.as_ref().and_then(|s| s.preview.change.clone()),
        expires_utc_ms: expires,
    };
    let mut plan = Plan {
        split: None,
        seal: String::new(),
        id: run,
        dir,
        goal,
        model,
        source,
        analysis,
        manifest,
        calls,
        preview,
    };
    plan.seal = plan.digest()?;
    Ok(plan)
}
fn check_calls(jobs: &[Lane], calls: &BTreeMap<usize, mcp::Bound>) -> Result<()> {
    if calls.len() != jobs.iter().filter(|j| j.tool == "mcp").count()
        || calls
            .iter()
            .any(|(i, c)| *i != c.summary.slot || !jobs.get(*i).is_some_and(|j| j.tool == "mcp"))
    {
        return Err("A connected app is bound to the wrong task.".into());
    }
    Ok(())
}
fn commitment(slot: usize, lane: &Lane, file: &str, call: &mcp::Bound) -> Result<String> {
    Ok(hash(bytes(&(
        "desktop.work.mcp.v1",
        slot,
        lane,
        file,
        &call.summary,
    ))?))
}
impl Plan {
    pub fn enable_split(&mut self, app: &tauri::AppHandle) -> Result<()> {
        self.verify_connections()?;
        if let Some(m) = &self.model {
            self.split = Some(app.clone());
            self.preview.note.push_str(" Role routing is enabled. Each worker request sent to a server or provider needs a separate text review.");
            self.preview.model_label = format!("{} · {}", m.label, m.provider);
            self.seal = self.digest()?;
        }
        Ok(())
    }
    pub(crate) fn handoff_scope(&self) -> (String, bool) {
        (self.goal.clone(), !self.calls.is_empty())
    }
    // Recompute before using the private execution inputs, including fields
    // deliberately omitted from the values returned to the renderer.
    fn digest(&self) -> Result<String> {
        Ok(hash(bytes(&(
            "work.execution.v1",
            self.split.is_some(),
            &self.id,
            &self.dir,
            &self.goal,
            self.model.as_ref().map(|m| (m, &m.path)),
            self.source.as_ref().map(|s| &s.preview),
            self.analysis
                .as_ref()
                .map(|a| (&a.anchor, &a.columns, &a.summary)),
            hash(&self.manifest),
            &self.preview,
            self.calls
                .iter()
                .map(|(i, c)| (i, &c.lock, &c.summary))
                .collect::<Vec<_>>(),
        ))?))
    }
    pub fn verify_connections(&self) -> Result<()> {
        if self.preview.jobs.len() != self.preview.files.len() || self.digest()? != self.seal {
            return Err("The approved work plan changed. Review again.".into());
        }
        check_calls(&self.preview.jobs, &self.calls)?;
        if bytes(&self.preview.mcp)?
            != bytes(&self.calls.values().map(|c| &c.summary).collect::<Vec<_>>())?
        {
            return Err("The tool preview changed.".into());
        }
        if self.calls.is_empty() {
            return Ok(());
        }
        let dag: serde_json::Value =
            serde_json::from_slice(&self.manifest).map_err(|_| "Invalid work plan.")?;
        for (i, c) in &self.calls {
            let node = &dag["nodes"][*i]["actions"][0];
            if node["tool"] != "mcp"
                || node["critical"] != true
                || node["arguments_hash"]
                    != commitment(*i, &self.preview.jobs[*i], &self.preview.files[*i], c)?
            {
                return Err("The connected job changed after review.".into());
            }
        }
        Ok(())
    }
    pub fn model_use(&self) -> Option<(&Model, usize)> {
        self.model.as_ref().map(|m| {
            (
                m,
                self.preview.jobs.iter().filter(|j| j.inference()).count(),
            )
        })
    }
}
impl Done {
    pub fn validated_outputs(&self, base: &Path) -> Result<&[Product]> {
        if self.seal != hash(bytes(self)?)
            || !self.complete
            || !self.issues.is_empty()
            || !(1..=LIMIT).contains(&self.results.len())
        {
            return Err("Choose a completed work plan.".into());
        }
        let path = base.join(format!("work-{}", self.anchor.run));
        directory(&path)?;
        let mut expected: BTreeSet<_> = self.results.iter().map(|r| r.file.clone()).collect();
        expected.extend(["plan.json", "anchor.json", "receipts.jsonl"].map(String::from));
        for entry in fs::read_dir(&path).map_err(|_| "Cannot inspect workspace.")? {
            let e = entry.map_err(|_| "Unreadable workspace entry.")?;
            let name = e
                .file_name()
                .into_string()
                .map_err(|_| "Unknown workspace entry.")?;
            if !expected.remove(&name) {
                return Err("There is an unreviewed item in this workspace.".into());
            }
        }
        if !expected.is_empty() {
            return Err("The workspace is missing a reviewed file.".into());
        }
        let manifest = execute::read(&path.join("plan.json"), BYTES)?;
        if hash(&manifest) != self.plan_hash
            || execute::read(&path.join("anchor.json"), 4096)? != bytes(&self.anchor)?
        {
            return Err("The work plan or receipt anchor has changed.".into());
        }
        let doc: serde_json::Value =
            serde_json::from_slice(&manifest).map_err(|_| "Invalid work plan.")?;
        let nodes = doc["nodes"].as_array().ok_or("Invalid work graph.")?;
        let rows = verify(
            &execute::read(&path.join("receipts.jsonl"), 1024 * 1024)?,
            &self.anchor,
        )?;
        let policy = hash(bytes(&doc["grant"])?);
        if nodes.len() != self.results.len()
            || doc["run"] != self.anchor.run
            || rows
                .iter()
                .any(|r| r.plan_hash != self.plan_hash || r.policy_proof != policy)
            || !rows
                .last()
                .is_some_and(|r| r.tool_invocations == ["work.complete"] && r.status == "verified")
        {
            return Err("The signed plan is incomplete.".into());
        }
        for (slot, r) in self.results.iter().enumerate() {
            let node = &nodes[slot];
            let name = format!("work.{slot}.{}.readback", r.tool);
            if slot != r.slot
                || node["agent"] != format!("{}-{}", r.role, slot + 1)
                || node["actions"][0]["tool"] != r.tool
                || !r
                    .file
                    .starts_with(&format!("{:02}-{}-{}.", slot + 1, r.role, r.tool))
                || r.file.contains(['/', '\\', ':'])
                || rows
                    .iter()
                    .filter(|row| {
                        row.status == "verified"
                            && row.tool_invocations == [name.as_str()]
                            && row.post_state_hash == r.hash
                    })
                    .count()
                    != 1
                || hash(execute::read(&path.join(&r.file), BYTES)?) != r.hash
            {
                return Err("A work output changed after verification.".into());
            }
        }
        Ok(&self.results)
    }
    pub fn review_targets(&self, base: &Path) -> Result<&[Product]> {
        let results = self.validated_outputs(base)?;
        if results.len() > 4 {
            return Err("Review one through four completed outputs on Windows.".into());
        }
        Ok(results)
    }
}
