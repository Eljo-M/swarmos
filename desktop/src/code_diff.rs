// SPDX-License-Identifier: MIT
//! A reviewed, immutable original and a separate working text copy. Names,
//! destinations and editor arguments are chosen here, never by a model.
use crate::{
    audit::{directory, token},
    dispatch::read_output,
    proof::{bytes, create, hash, identity, verify, Anchor, Chain, Result},
    source_tool,
};
use serde::Serialize;
use std::{
    fs,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
mod editor;
mod portable;
const BEFORE: &str = "Before.txt";
const PROPOSED: &str = "Proposed.txt";
const SAVED: &str = "Reviewed.txt";
const LIMIT: usize = 256 * 1024;
const MAX_AGE: Duration = Duration::from_secs(300);
const STALE: &str = "The source, editor or approval changed. Review both copies again.";
const BAD: &str = "The review workspace changed or is unavailable. Start a fresh review.";
const STOPPED: &str = "Review stopped. Any copies already saved remain available.";
const PERSIST: &str =
    "Could not verify the saved review. Inspect the local workspace before retrying.";

#[derive(Clone, Serialize)]
pub struct Status {
    pub ready: bool,
    pub reason: String,
}
#[derive(Clone, Serialize)]
pub struct Preview {
    pub run: String,
    pub approval: String,
    pub open: bool,
    pub expires_utc_ms: u64,
    pub name: String,
    pub original_hash: String,
    pub proposed_hash: String,
    pub diff: String,
    pub files: Vec<String>,
}
pub struct Plan {
    pub preview: Preview,
    source: source_tool::Plan,
    editor: Option<String>,
    seal: String,
    start: Instant,
}
#[derive(Clone, Serialize)]
pub struct Handoff {
    pub run: String,
    pub open: bool,
    pub status: &'static str,
    pub anchor: Anchor,
    #[serde(skip)]
    source: source_tool::Plan,
    #[serde(skip)]
    plan_hash: String,
    #[serde(skip)]
    base: PathBuf,
}
#[derive(Clone, Serialize)]
pub struct Review {
    pub run: String,
    pub changed: bool,
    pub digest: String,
    pub bytes: usize,
    pub anchor: Anchor,
    pub file: String,
    pub content: String,
}
pub fn status() -> Result<Status> {
    Ok(match editor::installed(None) {
        Ok(_) => Status {
            ready: true,
            reason: "Opening VS Code can take focus. The editor may use its own network services."
                .into(),
        },
        Err(_) => Status {
            ready: false,
            reason: editor::UNAVAILABLE.into(),
        },
    })
}
fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| STALE)?
        .as_millis()
        .try_into()
        .map_err(|_| STALE.into())
}
fn active(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        return Err(STOPPED.into());
    }
    Ok(())
}
fn path(base: &Path, run: &str) -> Result<PathBuf> {
    if run.len() != 32
        || !run
            .bytes()
            .all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase())
    {
        return Err(BAD.into());
    }
    directory(base).map_err(|_| BAD)?;
    Ok(base.join(format!("code-{run}")))
}
fn fresh(base: &Path, run: &str) -> Result<PathBuf> {
    let dir = path(base, run)?;
    fs::create_dir(&dir).map_err(|_| BAD)?;
    directory(&dir).map_err(|_| BAD)?;
    Ok(dir)
}
fn save(path: &Path, data: &[u8]) -> Result<()> {
    if data.len() > LIMIT {
        return Err(PERSIST.into());
    }
    directory(path.parent().ok_or(BAD)?).map_err(|_| BAD)?;
    create(path, data).map_err(|_| PERSIST)?;
    if read_output(path, LIMIT)? != data {
        return Err(PERSIST.into());
    }
    Ok(())
}
fn policy(open: bool) -> Result<String> {
    Ok(hash(bytes(&(
        "windows.code-diff.v1",
        open,
        "plain-text-copies-only",
        "no-input",
        "never-replace-source",
        editor::policy()?,
    ))?))
}
impl Plan {
    fn manifest(&self, base: &Path) -> Result<Vec<u8>> {
        let mut public = self.preview.clone();
        public.approval.clear();
        let p = &self.source.preview;
        let c = p.change.as_ref().ok_or(STALE)?;
        if public.open != self.editor.is_some()
            || public.name != p.name
            || public.original_hash != p.digest
            || public.proposed_hash != c.updated_digest
            || public.files != [BEFORE, PROPOSED]
            || public.diff != c.unified
        {
            return Err(STALE.into());
        }
        // Never write the selected path, original display name or edit text to a receipt.
        bytes(&serde_json::json!({
          "schema":"windows.code-diff.v1","run":public.run,
          "destination":hash(path(base,&public.run)?.to_str().ok_or(BAD)?),
          "preview":hash(bytes(&public)?),"source":p.plan_hash,
          "before":p.digest,"proposed":c.updated_digest,"files":public.files,
          "open":public.open,"editor":self.editor,"policy":policy(public.open)?,
          "expires_utc_ms":public.expires_utc_ms
        }))
    }
    fn check(&self, base: &Path, approval: &str) -> Result<Vec<u8>> {
        let manifest = self.manifest(base)?;
        if self.seal != approval
            || self.preview.approval != approval
            || hash(&manifest) != approval
            || self.start.elapsed() >= MAX_AGE
            || now()? >= self.preview.expires_utc_ms
        {
            return Err(STALE.into());
        }
        Ok(manifest)
    }
}
pub fn prepare(base: &Path, source: &source_tool::Plan, open: bool) -> Result<Plan> {
    let src = &source.preview;
    let edit = src
        .change
        .as_ref()
        .ok_or("Review one exact replacement first.")?;
    source.approved_bytes(&src.plan_hash)?.ok_or(STALE)?;
    let editor = if open {
        Some(editor::installed(None)?.pin)
    } else {
        None
    };
    let mut p = Plan {
        source: source.clone(),
        editor,
        seal: String::new(),
        start: Instant::now(),
        preview: Preview {
            run: token(),
            approval: String::new(),
            open,
            expires_utc_ms: now()?
                .checked_add(MAX_AGE.as_millis() as u64)
                .ok_or(STALE)?,
            name: src.name.clone(),
            original_hash: src.digest.clone(),
            proposed_hash: edit.updated_digest.clone(),
            diff: edit.unified.clone(),
            files: vec![BEFORE.into(), PROPOSED.into()],
        },
    };
    p.seal = hash(p.manifest(base)?);
    p.preview.approval = p.seal.clone();
    Ok(p)
}

struct Journal {
    dir: PathBuf,
    chain: Chain,
    approval: String,
    policy: String,
    previous: String,
}
impl Journal {
    fn start(base: &Path, run: &str, manifest: &[u8], policy: String) -> Result<Self> {
        let dir = fresh(base, run)?;
        save(&dir.join("plan.json"), manifest)?;
        let chain = Chain::new(
            &dir.join("receipts.jsonl"),
            run,
            &hash(rand::random::<[u8; 32]>()),
            identity(base)?,
        )
        .map_err(|_| PERSIST)?;
        Ok(Self {
            dir,
            chain,
            approval: hash(manifest),
            policy,
            previous: hash("code-diff.initial"),
        })
    }
    fn step(&mut self, op: &str, state: &str, after: &str) -> Result<()> {
        self.chain
            .record(
                &self.approval,
                &self.policy,
                &self.previous,
                after,
                op,
                state,
                "none",
            )
            .map_err(|_| PERSIST)?;
        self.previous = after.into();
        Ok(())
    }
    fn finish(self) -> Result<Anchor> {
        let anchor = self.chain.anchor.clone();
        drop(self.chain);
        if hash(read_output(&self.dir.join("plan.json"), 65536)?) != self.approval {
            return Err(PERSIST.into());
        }
        verify(
            &read_output(&self.dir.join("receipts.jsonl"), 65536)?,
            &anchor,
        )?;
        save(&self.dir.join("anchor.json"), &bytes(&anchor)?)?;
        Ok(anchor)
    }
}
/// Caller consumes this single-use preview and obtains native launch consent
/// when opening the editor. A rejected launch never turns into a silent export.
pub fn run(base: &Path, plan: Plan, approval: &str, stop: &AtomicBool) -> Result<Handoff> {
    active(stop)?;
    let manifest = plan.check(base, approval)?;
    let p = &plan.preview;
    let checked = if p.open {
        Some(editor::installed(Some(stop))?)
    } else {
        None
    };
    if checked.as_ref().map(|c| &c.pin) != plan.editor.as_ref() {
        return Err(STALE.into());
    }
    let before = plan.source.recheck()?;
    let after = plan
        .source
        .approved_bytes(&plan.source.preview.plan_hash)?
        .ok_or(STALE)?;
    active(stop)?;
    plan.check(base, approval)?;
    let mut audit = Journal::start(base, &p.run, &manifest, policy(p.open)?)?;
    audit.step("code.review", "prepared", approval)?;
    let action = (|| -> Result<&'static str> {
        for (file, data, op) in [
            (BEFORE, before.as_bytes(), "code.before"),
            (PROPOSED, after.as_slice(), "code.proposed"),
        ] {
            active(stop)?;
            save(&audit.dir.join(file), data)?;
            audit.step(op, "verified", &hash(data))?;
        }
        if let Some(editor) = checked {
            editor::configure(&audit.dir)?;
            plan.check(base, approval)?;
            plan.source.recheck()?;
            if hash(read_output(&audit.dir.join(BEFORE), LIMIT)?) != p.original_hash
                || hash(read_output(&audit.dir.join(PROPOSED), LIMIT)?) != p.proposed_hash
            {
                return Err(BAD.into());
            }
            active(stop)?;
            editor.start(&audit.dir)?;
            audit.step("code.launch", "observed", &editor.pin)?;
            Ok("launch_requested")
        } else {
            Ok("copies_verified")
        }
    })();
    let status = match action {
        Ok(s) => s,
        Err(err) => {
            audit.step("code.incomplete", "failed", &hash(&err))?;
            audit.finish()?;
            return Err(err);
        }
    };
    let anchor = audit.finish()?;
    Ok(Handoff {
        run: p.run.clone(),
        open: p.open,
        status,
        anchor,
        source: plan.source,
        plan_hash: approval.into(),
        base: base.to_owned(),
    })
}
fn validate(base: &Path, h: &Handoff) -> Result<PathBuf> {
    if h.base != base || h.run != h.anchor.run {
        return Err(BAD.into());
    }
    let dir = path(base, &h.run)?;
    let anchor = read_output(&dir.join("anchor.json"), 8192)?;
    let manifest = read_output(&dir.join("plan.json"), 65536)?;
    if anchor != bytes(&h.anchor)? || hash(&manifest) != h.plan_hash {
        return Err(BAD.into());
    }
    let records = verify(&read_output(&dir.join("receipts.jsonl"), 65536)?, &h.anchor)?;
    let src = &h.source.preview;
    let p = policy(h.open)?;
    if records.len() != 3 + usize::from(h.open)
        || records
            .iter()
            .any(|r| r.plan_hash != h.plan_hash || r.policy_proof != p)
        || records[1].post_state_hash != src.digest
        || records[2].post_state_hash != src.change.as_ref().ok_or(BAD)?.updated_digest
        || hash(read_output(&dir.join(BEFORE), LIMIT)?) != src.digest
    {
        return Err(BAD.into());
    }
    h.source.recheck()?;
    Ok(dir)
}
fn read_revision(file: &Path) -> Result<String> {
    use windows_sys::Win32::Storage::FileSystem::{
        GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
    };
    let guard = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00300000)
        .open(file)
        .map_err(|_| BAD)?;
    let metadata = guard.metadata().map_err(|_| BAD)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: the live read handle owns the checked regular file. Reject links
    // so a revised copy cannot stand in for another document in the workspace.
    if !metadata.is_file()
        || metadata.file_attributes() & 0x541400 != 0
        || metadata.len() > LIMIT as u64
        || unsafe { GetFileInformationByHandle(guard.as_raw_handle(), &mut info) } == 0
        || info.nNumberOfLinks != 1
    {
        return Err(BAD.into());
    }
    source_tool::prepare(file.to_owned(), None)?.recheck()
}
/// An explicit return snapshots only the on-disk Proposed.txt. Unsaved buffer
/// contents remain private. This never claims which application made an edit.
pub fn collect(base: &Path, h: &Handoff, stop: &AtomicBool) -> Result<Review> {
    active(stop)?;
    let dir = validate(base, h)?;
    let content = read_revision(&dir.join(PROPOSED))?;
    let digest = hash(&content);
    let changed = digest != h.source.preview.change.as_ref().ok_or(BAD)?.updated_digest;
    let run = token();
    let manifest = bytes(&serde_json::json!({
      "schema":"windows.code-review.v1","run":run,"handoff":hash(bytes(&h.anchor)?),
      "approved":h.plan_hash,"file":SAVED,"changed":changed,"digest":digest
    }))?;
    active(stop)?;
    let mut audit = Journal::start(
        base,
        &run,
        &manifest,
        hash("windows.code-review.v1.disk-only"),
    )?;
    audit.step("code.read-saved", "observed", &digest)?;
    save(&audit.dir.join(SAVED), content.as_bytes())?;
    audit.step("code.snapshot", "verified", &digest)?;
    let anchor = audit.finish()?;
    Ok(Review {
        run,
        changed,
        digest,
        bytes: content.len(),
        anchor,
        file: SAVED.into(),
        content,
    })
}
#[cfg(test)]
mod tests;
