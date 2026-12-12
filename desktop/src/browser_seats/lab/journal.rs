// SPDX-License-Identifier: MIT
//! The supervisor owns all paths, identities and receipt order. A failed
//! assertion is a valid observation, not an authorization to export a project.
use super::*;
use std::io::Write;

pub(super) struct Log {
    pub dir: PathBuf,
    chain: Chain,
    policy: String,
    plan: String,
    state: String,
}
impl Log {
    pub fn open(
        base: &Path,
        folder: &str,
        run: &str,
        manifest: &[u8],
        policy: &str,
        parent: Option<&Anchor>,
    ) -> Result<Self> {
        directory(base)?;
        check(
            hex_id(run, 32)
                && hex_id(policy, 64)
                && matches!(folder, "lab" | "lab-test" | "lab-draft"),
        )?;
        let key = identity(base)?;
        if let Some(previous) = parent {
            if previous.public_key != key.public_key() || run == previous.run {
                return Err(CHANGED.into());
            }
        }
        let dir = base.join(format!("{folder}-{run}"));
        fs::create_dir(&dir).map_err(|_| "Cannot create a new project workspace.")?;
        directory(&dir)?;
        put(&dir.join("plan.json"), manifest)?;
        let plan = hash(manifest);
        let chain = Chain::new(
            &dir.join("receipts.jsonl"),
            run,
            &hash(rand::random::<[u8; 32]>()),
            key,
        )?;
        Ok(Self {
            dir,
            chain,
            policy: policy.to_owned(),
            state: plan.clone(),
            plan,
        })
    }
    pub fn push(&mut self, tool: &str, status: &str, after: String) -> Result<()> {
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
    pub fn finish(self) -> Result<Anchor> {
        let anchor = self.chain.anchor.clone();
        drop(self.chain);
        let rows = verify(
            &read_output(&self.dir.join("receipts.jsonl"), 1024 * 1024)?,
            &anchor,
        )?;
        let mut before = &self.plan;
        for row in &rows {
            check(
                row.plan_hash == self.plan
                    && row.policy_proof == self.policy
                    && row.rollback_pointer == "none"
                    && &row.pre_state_hash == before,
            )?;
            before = &row.post_state_hash;
        }
        check(
            before == &self.state
                && hash(read_output(&self.dir.join("plan.json"), 65536)?) == self.plan,
        )?;
        put(&self.dir.join("anchor.json"), &bytes(&anchor)?)?;
        Ok(anchor)
    }
    pub fn interrupted(mut self) {
        if self
            .push("lab.interrupted", "failed", self.state.clone())
            .is_ok()
        {
            let _ = self.finish();
        }
    }
}
pub(super) fn put(path: &Path, data: &[u8]) -> Result<()> {
    directory(path.parent().ok_or(BAD)?)?;
    create(path, data)?;
    check(read_output(path, data.len())? == data)
}

const ARTIFACTS: [&str; 6] = [
    "anchor.json",
    "receipts.jsonl",
    "draft.json",
    "plan.json",
    "seat-0.json",
    "seat-1.json",
];
fn inventory(dir: &Path, files: &[&str]) -> Result<()> {
    directory(dir)?;
    let mut names = std::collections::BTreeSet::new();
    for entry in fs::read_dir(dir).map_err(|_| CHANGED)? {
        let name = entry
            .map_err(|_| CHANGED)?
            .file_name()
            .into_string()
            .map_err(|_| CHANGED)?;
        check(files.contains(&name.as_str()) && names.insert(name))?;
    }
    check(names.len() == files.len())
}
fn events(view: &View) -> Result<Vec<(String, &'static str, String)>> {
    let slot = view.slot;
    let mut events = Vec::new();
    for (idx, row) in view.results.iter().enumerate() {
        let tool = format!("lab.{slot}.{idx}.{}", row.op);
        let state = if row.ok { "verified" } else { "failed" };
        events.push((tool, state, hash(bytes(&(slot, idx, row))?)));
    }
    events.push((
        format!("lab.{slot}.result"),
        view.status(),
        hash(bytes(view)?),
    ));
    Ok(events)
}

pub(super) fn load(base: &Path, pin: &Pin) -> Result<(Draft, [View; 2])> {
    let anchor = &pin.anchor;
    if !hex_id(&anchor.run, 32) {
        return Err(CHANGED.into());
    }
    let dir = base.join(format!("lab-test-{}", anchor.run));
    inventory(&dir, &ARTIFACTS)?;
    check(read_output(&dir.join("anchor.json"), 4096)? == bytes(anchor)?)?;
    let raw = read_output(&dir.join("draft.json"), 1024 * 1024)?;
    let draft: Draft = serde_json::from_slice(&raw).map_err(|_| CHANGED)?;
    let plan = Plan::new(&anchor.run, &draft, pin.parent.as_ref())?;
    let manifest = read_output(&dir.join("plan.json"), 8192)?;
    check(raw == bytes(&draft)? && manifest == bytes(&plan)? && hash(manifest) == pin.plan_hash)?;
    let read = |slot: usize| -> Result<View> {
        let raw = read_output(&dir.join(format!("seat-{slot}.json")), 2_000_000)?;
        check(hash(&raw) == pin.sealed[slot])?;
        let view: View = serde_json::from_slice(&raw).map_err(|_| CHANGED)?;
        check(raw == bytes(&view)?)?;
        view.validate(slot, &draft)?;
        Ok(view)
    };
    let views = [read(0)?, read(1)?];
    check(pin.passed == views.iter().all(View::passed) && matches!(pin.order, [0, 1] | [1, 0]))?;
    let mut expected = vec![("lab.review".to_string(), "prepared", plan.draft_hash)];
    for slot in pin.order {
        expected.extend(events(&views[slot])?);
    }
    expected.push((
        "lab.finish".into(),
        if pin.passed { "verified" } else { "failed" },
        hash(bytes(&(pin.passed, &pin.sealed))?),
    ));
    let records = verify(
        &read_output(&dir.join("receipts.jsonl"), 1024 * 1024)?,
        anchor,
    )?;
    check(records.len() == expected.len())?;
    let mut current = pin.plan_hash.clone();
    for (row, (op, status, after)) in records.iter().zip(expected) {
        if row.pre_state_hash != current
            || row.post_state_hash != after
            || row.plan_hash != pin.plan_hash
            || row.policy_proof != plan.policy
            || row.rollback_pointer != "none"
            || row.tool_invocations != [op]
            || row.status != status
        {
            return Err(CHANGED.into());
        }
        current = after;
    }
    Ok((draft, views))
}

pub(super) fn execute(
    base: &Path,
    draft: &Draft,
    plan: &Plan<'_>,
    stop: &AtomicBool,
    emit: impl Fn(&str, &str),
) -> Result<(Pin, Report)> {
    let data = draft.payload()?;
    let manifest = bytes(plan)?;
    check(bytes(&Plan::new(plan.run, draft, plan.parent)?)? == manifest)?;
    let mut log = Log::open(
        base,
        "lab-test",
        plan.run,
        &manifest,
        &plan.policy,
        plan.parent,
    )?;
    put(&log.dir.join("draft.json"), &bytes(draft)?)?;
    log.push("lab.review", "prepared", plan.draft_hash.clone())?;
    let mut order = Vec::new();
    let mut sealed = [String::new(), String::new()];
    let mut passed = true;
    let action = guest::run_project(stop, &data, |slot, stage, line| {
        running(stop)?;
        let name = *["Desktop", "Mobile"].get(slot).ok_or(BAD)?;
        if stage == 0 {
            emit(name, "working");
            return Ok(());
        }
        check(stage == 1 && !order.contains(&slot))?;
        let view = View::decode(slot, draft, &line)?;
        let raw = bytes(&view)?;
        put(&log.dir.join(format!("seat-{slot}.json")), &raw)?;
        for (op, status, after) in events(&view)? {
            log.push(&op, status, after)?;
        }
        order.push(slot);
        sealed[slot] = hash(raw);
        passed &= view.passed();
        emit(name, if view.passed() { "done" } else { "failed" });
        Ok(())
    });
    if let Err(error) = action
        .and_then(|_| running(stop))
        .and_then(|_| check(order.len() == 2))
    {
        log.interrupted();
        return Err(error);
    }
    log.push(
        "lab.finish",
        if passed { "verified" } else { "failed" },
        hash(bytes(&(passed, &sealed))?),
    )?;
    let pin = Pin {
        anchor: log.finish()?,
        export_run: passed.then(token),
        parent: plan.parent.cloned(),
        plan_hash: hash(manifest),
        order: order.try_into().map_err(|_| BAD)?,
        sealed,
        passed,
    };
    let (_, mut seats) = load(base, &pin)?;
    let replay_version = wire::available(&seats).then_some(1);
    for seat in &mut seats {
        seat.omit_recording();
    }
    let report = Report {
        replay_version,
        anchor: pin.anchor.clone(),
        export_run: pin.export_run.clone(),
        plan_hash: pin.plan_hash.clone(),
        draft_hash: plan.draft_hash.clone(),
        policy: plan.policy.clone(),
        parent: pin.parent.as_ref().map(|a| a.run.clone()),
        passed,
        seats,
    };
    Ok((pin, report))
}

// No shell association is invoked. Mark the fixed output names as untrusted
// before writing any project content, including a .js file Windows might
// otherwise offer to Windows Script Host. Refuse volumes without named streams.
const ZONE: &[u8] = b"[ZoneTransfer]\r\nZoneId=3\r\n";
fn marked(path: &Path) -> PathBuf {
    let mut value = path.as_os_str().to_owned();
    value.push(":Zone.Identifier");
    value.into()
}
fn project_file(path: &Path, content: &[u8]) -> Result<()> {
    directory(path.parent().ok_or(BAD)?)?;
    let mut writer = fs::File::create_new(path).map_err(|_| "Cannot create a new project file.")?;
    put(&marked(path), ZONE)
        .map_err(|_| "Cannot mark project code as untrusted. Keep this workspace on local NTFS.")?;
    writer
        .write_all(content)
        .and_then(|_| writer.sync_all())
        .map_err(|_| "Cannot save this project.")?;
    drop(writer);
    check(read_output(path, content.len())? == content && read_output(&marked(path), 512)? == ZONE)
}
pub(super) fn save(
    base: &Path,
    pin: &Pin,
    stop: &AtomicBool,
    approve: impl FnOnce(&str) -> Result<()>,
) -> Result<Saved> {
    if !pin.passed {
        return Err(FRESH.into());
    }
    let (draft, _) = load(base, pin)?;
    let run = pin
        .export_run
        .as_deref()
        .filter(|id| hex_id(id, 32) && *id != pin.anchor.run)
        .ok_or(CHANGED)?;
    let folder = format!("lab-{run}");
    if base.join(&folder).try_exists().map_err(|_| CHANGED)? {
        return Err(
            "There is already a folder for this test. Nothing has been overwritten.".into(),
        );
    }
    let policy = hash("swarmos.lab.export.v1/local-new-only/zone3/no-launch");
    let signed = hash(bytes(&draft)?);
    let manifest = bytes(&(
        "swarmos.lab.export.v1",
        &run,
        &pin.anchor,
        &signed,
        FILES,
        draft.hashes(),
        &policy,
    ))?;
    let brief=format!("Save index.html, style.css and app.js to a new local folder with signed records?\n\nFolder   {folder}\nDraft SHA-256\n{signed}\n\nDesktop and mobile passed the selected checks. This is untrusted code. A local browser or script host can have more access than the isolated tests. Inspect it before use. No files will be launched or overwritten.\n\nSave once?");
    running(stop)?;
    approve(&brief)?;
    running(stop)?;
    load(base, pin)?;
    let mut log = Log::open(base, "lab", run, &manifest, &policy, Some(&pin.anchor))?;
    log.push("lab.export", "prepared", pin.anchor.final_hash.clone())?;
    let result = (|| -> Result<()> {
        for (name, content) in FILES.into_iter().zip(draft.sources()) {
            running(stop)?;
            let path = log.dir.join(name);
            project_file(&path, content.as_bytes())?;
            log.push(&format!("lab.save.{name}"), "verified", hash(content))?;
        }
        load(base, pin)?;
        for (name, content) in FILES.into_iter().zip(draft.sources()) {
            let path = log.dir.join(name);
            check(
                read_output(&path, 49152)? == content.as_bytes()
                    && read_output(&marked(&path), 512)? == ZONE,
            )?;
        }
        running(stop)
    })();
    if let Err(error) = result {
        log.interrupted();
        return Err(error);
    }
    log.push("lab.saved", "verified", hash(bytes(&draft.hashes())?))?;
    let dir = log.dir.clone();
    let anchor = log.finish()?;
    inventory(
        &dir,
        &[
            "anchor.json",
            "receipts.jsonl",
            "plan.json",
            "index.html",
            "style.css",
            "app.js",
        ],
    )?;
    Ok(Saved {
        anchor,
        folder,
        files: FILES,
    })
}
