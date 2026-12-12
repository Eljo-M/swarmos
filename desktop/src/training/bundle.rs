// SPDX-License-Identifier: MIT
use super::*;
use std::{
    io::Read,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION, FILE_FLAG_BACKUP_SEMANTICS,
    FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT, FILE_READ_ATTRIBUTES,
};

fn guard(dir: &Path) -> Result<fs::File> {
    directory(dir).map_err(|_| BAD)?;
    let f = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(3)
        .custom_flags(
            FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL | FILE_FLAG_BACKUP_SEMANTICS,
        )
        .open(dir)
        .map_err(|_| BAD)?;
    let m = f.metadata().map_err(|_| BAD)?;
    check(m.is_dir() && m.file_attributes() & 0x541400 == 0)?;
    Ok(f)
}
fn hold(path: &Path, max: u64) -> Result<fs::File> {
    let f = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL)
        .open(path)
        .map_err(|_| BAD)?;
    let m = f.metadata().map_err(|_| BAD)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    check(
        m.is_file()
            && m.file_attributes() & 0x541400 == 0
            && m.len() <= max
            && unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } != 0
            && info.nNumberOfLinks == 1,
    )?;
    Ok(f)
}
pub(super) fn pin_source(base: &Path, d: &dispatch::Done) -> Result<Vec<fs::File>> {
    let dir = base.join(format!("work-{}", d.anchor.run));
    let mut locks = vec![guard(&dir)?];
    for name in ["plan.json", "anchor.json", "receipts.jsonl"]
        .into_iter()
        .chain(d.results.iter().map(|r| r.file.as_str()))
    {
        check(name.len() <= 96 && !name.contains(['/', '\\', ':']) && !name.starts_with('.'))?;
        locks.push(hold(&dir.join(name), 1024 * 1024)?)
    }
    Ok(locks)
}
fn read(path: &Path, max: u64) -> Result<Vec<u8>> {
    let file = hold(path, max)?;
    let size = file.metadata().map_err(|_| BAD)?.len();
    let mut out = Vec::new();
    file.take(max + 1).read_to_end(&mut out).map_err(|_| BAD)?;
    check(out.len() as u64 == size)?;
    Ok(out)
}
fn files(m: &Manifest) -> Vec<(&'static str, &str)> {
    let mut out = vec![("sft.jsonl", m.sft_sha256.as_str())];
    if let Some(h) = &m.holdout_sha256 {
        out.push(("holdout.jsonl", h))
    }
    out
}
type Event = (&'static str, &'static str, String);
fn expected(m: &Manifest) -> Result<Vec<Event>> {
    let mut out = vec![("training.approve", "prepared", hash(bytes(m)?))];
    for (name, h) in files(m) {
        let operation = if name == "sft.jsonl" {
            "training.sft.readback"
        } else {
            "training.holdout.readback"
        };
        out.push((operation, "verified", h.to_owned()))
    }
    out.push(("training.finish", "verified", hash(bytes(&files(m))?)));
    Ok(out)
}
fn sources(
    base: &Path,
    w: &Workspace,
    ids: &[String],
    m: &Manifest,
    signer: &str,
    stop: &AtomicBool,
) -> Result<()> {
    check(ids.len() == m.sources.len())?;
    for (id, binding) in ids.iter().zip(&m.sources) {
        running(stop)?;
        let (c, _) = projection::source(base, w, id)?;
        let done = w.finished.get(id).ok_or(BAD)?;
        check(
            done.plan_hash == binding.source_plan_hash
                && done.anchor.public_key == signer
                && hash(bytes(&done.anchor)?) == binding.source_anchor_hash
                && done.anchor.final_hash == binding.source_final_hash
                && c.schema == binding.schema,
        )?;
    }
    Ok(())
}
pub(super) fn validate(
    base: &Path,
    dir: &Path,
    w: &Workspace,
    pin: &Pin,
    stop: &AtomicBool,
) -> Result<()> {
    running(stop)?;
    let m = &pin.manifest;
    let a = &pin.summary.anchor;
    let _guard = guard(dir)?;
    let mut names = BTreeSet::from(["manifest.json", "anchor.json", "receipts.jsonl"]);
    names.extend(files(m).iter().map(|(path, _)| *path));
    for entry in fs::read_dir(dir).map_err(|_| BAD)? {
        check(names.remove(entry.map_err(|_| BAD)?.file_name().to_str().ok_or(BAD)?))?
    }
    check(
        names.is_empty()
            && a.run == m.run
            && pin.summary.run == m.run
            && pin.summary.folder == format!("training-{}", m.run),
    )?;
    check(
        read(&dir.join("manifest.json"), 65536)? == bytes(m)?
            && read(&dir.join("anchor.json"), 4096)? == bytes(a)?,
    )?;
    let chain = verify(&read(&dir.join("receipts.jsonl"), 65536)?, a).map_err(|_| BAD)?;
    let mut before = hash(bytes(&m.sources)?);
    let plan = hash(bytes(m)?);
    let policy = hash(POLICY);
    let events = expected(m)?;
    check(chain.len() == events.len())?;
    for (evt, (action, status, after)) in chain.iter().zip(events) {
        check(
            evt.tool_invocations == [action]
                && evt.status == status
                && evt.pre_state_hash == before
                && evt.post_state_hash == after
                && evt.plan_hash == plan
                && evt.policy_proof == policy
                && evt.rollback_pointer == "none",
        )?;
        before = after
    }
    for (name, h) in files(m) {
        let raw = read(&dir.join(name), LIMIT as u64 * 8192)?;
        let split = if name == "sft.jsonl" {
            Split::Train
        } else {
            Split::Holdout
        };
        let expected: Vec<_> = m
            .sources
            .iter()
            .filter(|row| row.split == split)
            .map(|b| &b.row_hash)
            .collect();
        let actual: Vec<_> = raw.split_inclusive(|b| *b == b'\n').map(hash).collect();
        check(
            !actual.is_empty()
                && raw.last() == Some(&b'\n')
                && hash(&raw) == h
                && expected.iter().copied().eq(actual.iter()),
        )?
    }
    sources(base, w, &pin.source_ids, m, &a.public_key, stop)?;
    running(stop)
}

pub(super) fn export(
    base: &Path,
    w: &Workspace,
    p: Pending,
    stop: &AtomicBool,
    authorize: impl Fn(&str) -> Result<()>,
) -> Result<Pin> {
    let _parent = guard(base)?;
    p.live(stop)?;
    let mut latest = projection::prepare(base, w, p.selected.clone(), stop)?;
    latest.manifest.run = p.manifest.run.clone();
    latest.manifest.issued_utc_ms = p.manifest.issued_utc_ms;
    latest.manifest.expires_utc_ms = p.manifest.expires_utc_ms;
    check(
        bytes(&latest.manifest)? == bytes(&p.manifest)?
            && bytes(&latest.preview.rows)? == bytes(&p.preview.rows)?,
    )?;
    let m = &p.manifest;
    let folder = format!("training-{}", m.run);
    let target = base.join(&folder);
    let preview = &p.preview;
    check(preview.folder == folder)?;
    let notice=format!("Create {folder} in the local SwarmOS workspace?\n\n{} training and {} held-out examples. {} contain your edits.\nUse only for local planner training and evaluation. No training, model loading, network or upload.\n\nI have reviewed all text, removed private information and have the right to reuse it. Exported files are plain text.\n\nReview fingerprint\n{}\n\nCreate this copy once?",preview.train,preview.holdout,preview.rows.iter().filter(|r|r.edited).count(),preview.approval);
    p.live(stop)?;
    authorize(&notice)?;
    p.live(stop)?;
    let signer = identity(base)?;
    let ids: Vec<_> = p.selected.iter().map(|s| s.run.clone()).collect();
    sources(base, w, &ids, m, &signer.public_key(), stop)?;
    let payload = projection::files(&preview.rows)?;
    let staging = base.join(format!("export-pending-{}", token()));
    p.live(stop)?;
    fs::create_dir(&staging).map_err(|_| BAD)?;
    let dir = guard(&staging)?;
    create(&staging.join("manifest.json"), &bytes(m)?).map_err(|_| BAD)?;
    let mut chain = Chain::new(
        &staging.join("receipts.jsonl"),
        &m.run,
        &hash(rand::random::<[u8; 32]>()),
        signer,
    )?;
    let policy = hash(POLICY);
    let mut state = hash(bytes(&m.sources)?);
    let outputs = files(m);
    for (i, (action, status, after)) in expected(m)?.into_iter().enumerate() {
        p.live(stop)?;
        if i > 0 && i <= outputs.len() {
            let dest = staging.join(outputs[i - 1].0);
            let src = &payload[i - 1];
            check(hash(src) == after)?;
            create(&dest, src).map_err(|_| BAD)?;
            check(read(&dest, LIMIT as u64 * 8192)? == *src)?;
        }
        chain.record(
            &preview.approval,
            &policy,
            &state,
            &after,
            action,
            status,
            "none",
        )?;
        state = after;
    }
    let anchor = chain.anchor.clone();
    drop(chain);
    create(&staging.join("anchor.json"), &bytes(&anchor)?).map_err(|_| BAD)?;
    let summary = Summary {
        run: m.run.clone(),
        folder,
        hash: m.sft_sha256.clone(),
        holdout_hash: m.holdout_sha256.clone(),
        train: preview.train,
        holdout: preview.holdout,
        anchor,
    };
    let pin = Pin {
        summary,
        manifest: m.clone(),
        source_ids: ids,
    };
    validate(base, &staging, w, &pin, stop)?;
    p.live(stop)?;
    drop(dir);
    // Windows MoveFileW refuses replacement. Publish only a fully read-back bundle.
    use std::os::windows::ffi::OsStrExt;
    let wide = |s: &Path| s.as_os_str().encode_wide().chain([0]).collect::<Vec<_>>();
    let from = wide(&staging);
    let to = wide(&target);
    check(
        unsafe { windows_sys::Win32::Storage::FileSystem::MoveFileW(from.as_ptr(), to.as_ptr()) }
            != 0,
    )?;
    validate(base, &target, w, &pin, stop)?;
    Ok(pin)
}
