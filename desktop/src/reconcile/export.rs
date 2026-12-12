// SPDX-License-Identifier: MIT
//! One-shot local release with deterministic file readback and a separate
//! trust boundary before any later optional native Office handoff.
use super::*;
use std::sync::mpsc;

fn write(dir: &Path, name: &str, data: &[u8]) -> Result<()> {
    if data.is_empty() || data.len() > LIMIT {
        return Err(FAILED.into());
    }
    directory(dir)?;
    create(&dir.join(name), data)?;
    if read_output(&dir.join(name), LIMIT)? != data {
        return Err(FAILED.into());
    }
    Ok(())
}
struct Journal {
    chain: Chain,
    state: String,
    approval: String,
}
impl Journal {
    fn record(&mut self, name: &str, status: &str, digest: &str) -> Result<()> {
        self.chain.record(
            &self.approval,
            &hash(POLICY),
            &self.state,
            digest,
            name,
            status,
            "none",
        )?;
        self.state = digest.to_owned();
        Ok(())
    }
}

fn produce(
    dir: &Path,
    view: &View,
    log: &mut Journal,
    stop: &AtomicBool,
    emit: impl Fn(usize, &'static str),
) -> Result<Vec<FileInfo>> {
    let renderers: [fn(&View) -> Result<Vec<u8>>; 3] =
        [render::workbook, render::brief, render::mail];
    let mut files = Vec::new();
    thread::scope(|scope| -> Result<()> {
        let (tx, rx) = mpsc::channel();
        for (slot, render) in renderers.into_iter().enumerate() {
            running(stop)?;
            emit(slot, "render");
            let result = tx.clone();
            scope.spawn(move || {
                let output = std::panic::catch_unwind(|| render(view))
                    .unwrap_or_else(|_| Err(FAILED.into()));
                let _ = result.send((slot, output));
            });
        }
        drop(tx);
        for (slot, output) in rx {
            running(stop)?;
            let data = output?;
            let name = NAMES[slot];
            let digest = hash(&data);
            let prefix = format!("reconcile.{slot}");
            log.record(&format!("{prefix}.render"), "observed", &digest)?;
            log.record(&format!("{prefix}.write"), "prepared", &digest)?;
            running(stop)?;
            write(dir, name, &data)?;
            log.record(&format!("{prefix}.readback"), "verified", &digest)?;
            files.push((
                slot,
                FileInfo {
                    name,
                    hash: digest,
                    bytes: data.len(),
                },
            ));
            emit(slot, "verified")
        }
        Ok(())
    })?;
    if files.len() != 3 {
        return Err(FAILED.into());
    }
    files.sort_by_key(|(i, _)| *i);
    let items: Vec<_> = files.into_iter().map(|(_, f)| f).collect();
    running(stop)?;
    write(dir, "files.json", &bytes(&items)?)?;
    for item in &items {
        if hash(read_output(&dir.join(item.name), LIMIT)?) != item.hash {
            return Err(FAILED.into());
        }
    }
    Ok(items)
}

pub(super) fn execute(
    base: &Path,
    p: Plan,
    approval: &str,
    stop: &AtomicBool,
    emit: impl Fn(usize, &'static str),
) -> Result<Done> {
    p.check(approval)?;
    running(stop)?;
    directory(base)?;
    source::validate(&p.paths)?;
    let view = &p.preview.view;
    for (path, input) in p.paths.iter().zip(&view.sources) {
        running(stop)?;
        let data = source::load(path)?;
        if data.len() != input.bytes || hash(&data) != input.hash {
            return Err(STALE.into());
        }
    }
    let key = identity(base)?;
    let plan = manifest(view, &p.guest_hash)?;
    let folder = format!("reconcile-{}", view.run);
    let dir = base.join(&folder);
    p.check(approval)?;
    running(stop)?;
    fs::create_dir(&dir).map_err(|_| "A new local workspace could not be created.")?;
    directory(&dir)?;
    let mut log = Journal {
        chain: Chain::new(&dir.join("receipts.jsonl"), &view.run, &hash(token()), key)?,
        state: hash("reconcile.v1"),
        approval: approval.into(),
    };
    log.record("reconcile.approve", "prepared", approval)?;
    let result = (|| {
        write(&dir, "plan.json", &plan)?;
        log.record("reconcile.statement", "verified", &view.sources[0].hash)?;
        log.record("reconcile.ledger", "verified", &view.sources[1].hash)?;
        log.record("reconcile.rows", "observed", &hash(bytes(&view.rows)?))?;
        let files = produce(&dir, view, &mut log, stop, emit)?;
        running(stop)?;
        Ok::<_, String>(files)
    })();
    let (status, digest) = match &result {
        Ok(files) => ("verified", hash(bytes(files)?)),
        Err(_) => ("failed", log.state.clone()),
    };
    log.record("reconcile.unsent", status, &digest)?;
    let anchor = log.chain.anchor.clone();
    drop(log);
    write(&dir, "anchor.json", &bytes(&anchor)?)?;
    let done = Done {
        anchor,
        folder,
        files: result?,
        mail: "unsent",
        reviewed: p.preview.view,
        plan,
    };
    verify_files(base, &done)?;
    Ok(done)
}

pub(super) fn verify_files(base: &Path, done: &Done) -> Result<()> {
    let run = &done.anchor.run;
    if done.mail != "unsent"
        || run.len() != 32
        || !run.bytes().all(|b| b.is_ascii_hexdigit())
        || &done.reviewed.run != run
        || done.anchor.count != 14
        || done.folder != format!("reconcile-{run}")
        || done.files.len() != 3
    {
        return Err(FAILED.into());
    }
    let dir = base.join(&done.folder);
    directory(&dir)?;
    if fs::read_dir(&dir).map_err(|_| FAILED)?.count() != 7
        || read_output(&dir.join("anchor.json"), 4096)? != bytes(&done.anchor)?
        || read_output(&dir.join("plan.json"), LIMIT)? != done.plan
        || read_output(&dir.join("files.json"), LIMIT)? != bytes(&done.files)?
    {
        return Err(FAILED.into());
    }
    let manifest: serde_json::Value = serde_json::from_slice(&done.plan).map_err(|_| FAILED)?;
    if manifest["view_hash"] != hash(bytes(&done.reviewed)?) {
        return Err(FAILED.into());
    }
    let records = verify(
        &read_output(&dir.join("receipts.jsonl"), 65536)?,
        &done.anchor,
    )?;
    let approval = hash(&done.plan);
    let inventory = hash(bytes(&done.files)?);
    if !records.iter().all(|row| {
        row.plan_hash == approval
            && row.policy_proof == hash(POLICY)
            && row.rollback_pointer == "none"
    }) || records.last().is_none_or(|row| {
        row.status != "verified"
            || row.tool_invocations != ["reconcile.unsent"]
            || row.post_state_hash != inventory
    }) {
        return Err(FAILED.into());
    }
    for (slot, f) in done.files.iter().enumerate() {
        if f.name != NAMES[slot] {
            return Err(FAILED.into());
        }
        let got = read_output(&dir.join(f.name), LIMIT)?;
        if got.len() != f.bytes || hash(got) != f.hash {
            return Err(FAILED.into());
        }
    }
    Ok(())
}
