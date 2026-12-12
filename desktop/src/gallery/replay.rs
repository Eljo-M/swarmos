// SPDX-License-Identifier: MIT
//! A separate signed sidecar keeps the original gallery receipt format intact.
//! Replay reads only pinned artifacts and never calls the network or consumes
//! a ticket. Sequence numbers and times refer to the actual host emissions.
use super::*;
use std::{
    collections::HashSet,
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

const MISMATCH: &str = "Gallery evidence changed or is incomplete. Replay unavailable.";
const REPLAY_POLICY: &str = "commons.timeline.v1";
const MAX: usize = 1024 * 1024;
const FLAGS: u32 = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL;
const UNSAFE: u32 = 0x400 | 0x1000 | 0x40000 | 0x100000 | 0x400000;
fn require(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(MISMATCH.into())
    }
}
fn directory_handle(path: &Path) -> Result<fs::File> {
    let f = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(3)
        .custom_flags(FLAGS | FILE_FLAG_BACKUP_SEMANTICS)
        .open(path)
        .map_err(|_| MISMATCH)?;
    let m = f.metadata().map_err(|_| MISMATCH)?;
    require(m.is_dir() && m.file_attributes() & UNSAFE == 0)?;
    Ok(f)
}
pub(super) fn read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    let dir = path.parent().ok_or(MISMATCH)?;
    let _held = directory_handle(dir)?;
    let mut f = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(FLAGS)
        .open(path)
        .map_err(|_| MISMATCH)?;
    let m = f.metadata().map_err(|_| MISMATCH)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    require(
        m.is_file()
            && m.file_attributes() & UNSAFE == 0
            && m.len() <= limit as u64
            && unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } != 0
            && info.nNumberOfLinks == 1,
    )?;
    let mut out = Vec::new();
    (&mut f)
        .take(limit as u64 + 1)
        .read_to_end(&mut out)
        .map_err(|_| MISMATCH)?;
    require(out.len() as u64 == m.len())?;
    Ok(out)
}
fn inventory(dir: &Path, names: impl IntoIterator<Item = String>) -> Result<()> {
    let mut allowed: HashSet<_> = names.into_iter().collect();
    for entry in fs::read_dir(dir).map_err(|_| MISMATCH)? {
        let name = entry.map_err(|_| MISMATCH)?.file_name();
        require(allowed.remove(name.to_str().ok_or(MISMATCH)?))?;
    }
    require(allowed.is_empty())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Event {
    seq: usize,
    elapsed_ms: u64,
    slot: usize,
    agent: usize,
    stage: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Source {
    slot: usize,
    agent: usize,
    title: String,
    author: String,
    license: String,
    source: String,
    hash: String,
}
#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Recording {
    version: u8,
    anchor: Anchor,
    query: String,
    count: usize,
    workers: usize,
    complete: bool,
    events: Vec<Event>,
    sources: Vec<Source>,
}
#[derive(Clone)]
pub struct ReplayPin {
    gallery: Anchor,
    sidecar: Anchor,
    plan: String,
    primary_bytes: String,
    sidecar_bytes: String,
}
pub(super) struct Recorder {
    start: Instant,
    events: Mutex<Vec<Event>>,
}
impl Recorder {
    pub(super) fn new() -> Self {
        Self {
            start: Instant::now(),
            events: Mutex::new(Vec::new()),
        }
    }
    pub(super) fn emit(&self, step: Step, emit: &impl Fn(Step) -> Result<()>) -> Result<()> {
        // Serialize timestamp + emission. Worker fetches and ticket waits still
        // overlap. An unsuccessful emission does not become a replay event.
        let mut events = self.events.lock().map_err(|_| MISMATCH)?;
        let event = Event {
            seq: events.len() + 1,
            elapsed_ms: self.start.elapsed().as_millis() as u64,
            slot: step.slot,
            agent: step.agent,
            stage: step.stage.to_owned(),
        };
        emit(step)?;
        events.push(event);
        Ok(())
    }
    pub(super) fn seal(
        self,
        base: &Path,
        request: &Request,
        photos: &[Photo],
        complete: bool,
        anchor: &Anchor,
        key: ed25519_dalek::SigningKey,
        plan: &str,
        original: &[u8],
    ) -> Result<ReplayPin> {
        let recording = Recording {
            version: 1,
            anchor: anchor.clone(),
            query: request.query.clone(),
            count: request.count,
            workers: request.workers,
            complete,
            events: self.events.into_inner().map_err(|_| MISMATCH)?,
            sources: photos
                .iter()
                .map(|p| {
                    let m = &p.meta;
                    Source {
                        slot: m.slot,
                        agent: m.agent,
                        title: m.title.clone(),
                        author: m.author.clone(),
                        license: m.license.clone(),
                        source: m.source.clone(),
                        hash: m.hash.clone(),
                    }
                })
                .collect(),
        };
        let side_id = format!("replay-{}", anchor.run);
        let dir = base.join(&side_id);
        fs::create_dir(&dir).map_err(|_| "Cannot create the gallery timeline.")?;
        let _guard = directory_handle(&dir)?;
        let timeline = write_checked(&dir, "timeline.json", &bytes(&recording)?)?;
        let receipts = dir.join("receipts.jsonl");
        let mut chain = Chain::new(&receipts, &side_id, &hash(rand::random::<[u8; 32]>()), key)?;
        chain.record(
            plan,
            &hash(REPLAY_POLICY),
            &anchor.final_hash,
            &timeline,
            "gallery.timeline",
            "observed",
            "none",
        )?;
        let sidecar = chain.anchor.clone();
        drop(chain);
        write_checked(&dir, "anchor.json", &bytes(&sidecar)?)?;
        let pin = ReplayPin {
            gallery: anchor.clone(),
            sidecar,
            plan: plan.into(),
            primary_bytes: hash(original),
            sidecar_bytes: hash(read(&receipts, 65536)?),
        };
        // A successful live result includes only a replay already verified
        // through the same cold file path used by the later IPC command.
        pin.open(base, &anchor.run, &AtomicBool::new(false))?;
        Ok(pin)
    }
}

impl ReplayPin {
    pub(crate) fn open(&self, base: &Path, run: &str, stop: &AtomicBool) -> Result<Recording> {
        running(stop)?;
        require(
            run == self.gallery.run
                && run.len() == 32
                && run
                    .bytes()
                    .all(|c| c.is_ascii_digit() || matches!(c, b'a'..=b'f'))
                && self.sidecar.run == format!("replay-{run}")
                && self.sidecar.count == 1
                && self.sidecar.public_key == self.gallery.public_key,
        )?;
        audit::directory(base)?;
        let _base = directory_handle(base)?;
        let dir = base.join(format!("photos-{run}"));
        let side = base.join(format!("replay-{run}"));
        let _gallery = directory_handle(&dir)?;
        let _replay = directory_handle(&side)?;
        inventory(
            &side,
            ["timeline.json", "receipts.jsonl", "anchor.json"].map(String::from),
        )?;
        require(
            read(&dir.join("anchor.json"), 4096)? == bytes(&self.gallery)?
                && read(&side.join("anchor.json"), 4096)? == bytes(&self.sidecar)?,
        )?;
        let primary = read(&dir.join("receipts.jsonl"), MAX)?;
        let proof = read(&side.join("receipts.jsonl"), 65536)?;
        require(hash(&primary) == self.primary_bytes && hash(&proof) == self.sidecar_bytes)?;
        let signed = proof::verify(&proof, &self.sidecar)?;
        let record = &signed[0];
        let timeline = read(&side.join("timeline.json"), MAX)?;
        require(
            record.plan_hash == self.plan
                && record.pre_state_hash == self.gallery.final_hash
                && record.post_state_hash == hash(&timeline)
                && record.policy_proof == hash(REPLAY_POLICY)
                && record.tool_invocations == ["gallery.timeline"]
                && record.status == "observed",
        )?;
        let movie: Recording = serde_json::from_slice(&timeline).map_err(|_| MISMATCH)?;
        require(movie.version == 1 && bytes(&movie.anchor)? == bytes(&self.gallery)?)?;
        let request = Request {
            query: movie.query.clone(),
            count: movie.count,
            workers: movie.workers,
        };
        commons::check(&request)?;
        let plan = read(&dir.join("plan.json"), 4096)?;
        let expected = bytes(
            &json!({"v":1,"provider":"Wikimedia Commons","query":movie.query,"count":movie.count,"workers":movie.workers,"policy":POLICY}),
        )?;
        require(hash(&plan) == self.plan && plan == expected)?;
        running(stop)?;
        let log = proof::verify(&primary, &self.gallery)?;
        let first = log.first().ok_or(MISMATCH)?;
        let last = log.last().ok_or(MISMATCH)?;
        let policy = hash(POLICY);
        require(
            log.iter()
                .all(|r| r.plan_hash == self.plan && r.policy_proof == policy)
                && first.tool_invocations == ["gallery.search"]
                && first.pre_state_hash == self.plan
                && first.post_state_hash == hash(read(&dir.join("candidates.json"), MAX)?)
                && last.tool_invocations == ["gallery.finish"]
                && last.pre_state_hash == self.plan
                && last.post_state_hash == hash(read(&dir.join("photos.json"), MAX)?)
                && last.status == if movie.complete { "verified" } else { "failed" },
        )?;
        let mut ready = HashSet::new();
        let mut elapsed = 0;
        for (i, event) in movie.events.iter().enumerate() {
            require(
                event.seq == i + 1
                    && event.elapsed_ms >= elapsed
                    && event.slot < movie.count
                    && event.agent == event.slot % movie.workers
                    && matches!(
                        event.stage.as_str(),
                        "search" | "target" | "fetch" | "retry" | "ready" | "failed"
                    ),
            )?;
            if event.stage == "ready" {
                require(ready.insert(event.slot))?;
            }
            elapsed = event.elapsed_ms;
        }
        let mut names = [
            "anchor.json",
            "plan.json",
            "candidates.json",
            "photos.json",
            "receipts.jsonl",
        ]
        .map(String::from)
        .to_vec();
        for item in &movie.sources {
            running(stop)?;
            require(
                item.slot < movie.count
                    && item.agent == item.slot % movie.workers
                    && ready.remove(&item.slot)
                    && commons::allowed(&item.source, true),
            )?;
            let filename = format!("{:02}.jpg", item.slot + 1);
            let tool = format!("gallery.write.{}.{}", item.slot, item.agent);
            require(
                log.iter().any(|r| {
                    r.tool_invocations == [tool.as_str()]
                        && r.status == "verified"
                        && r.post_state_hash == item.hash
                }) && hash(read(&dir.join(&filename), 4 * MAX)?) == item.hash,
            )?;
            names.push(filename);
        }
        require(ready.is_empty() && (!movie.complete || movie.sources.len() == movie.count))?;
        inventory(&dir, names)?;
        running(stop)?;
        Ok(movie)
    }
}

#[cfg(test)]
mod tests;
