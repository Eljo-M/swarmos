// SPDX-License-Identifier: MIT
//! One public Commons lookup, then bounded independent image workers. A worker
//! cannot begin a download until the UI consumes its current one-shot ticket.
mod commons;
mod replay;
pub use replay::{Recording, ReplayPin};
#[cfg(test)]
mod tests;
use crate::{
    audit,
    proof::{self, bytes, create, hash, Anchor, Chain, Result},
    root, work, Session,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use serde_json::json;
use std::{
    collections::{HashMap, VecDeque},
    fs,
    path::Path,
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex,
    },
    time::{Duration, Instant},
};
use tauri::{Emitter, State};

const POLICY: &str = "commons.thumbnails.v1";
const STOPPED: &str = "Search stopped.";
fn running(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(STOPPED.into())
    } else {
        Ok(())
    }
}
#[derive(Deserialize, Debug, Clone)]
#[serde(deny_unknown_fields)]
pub struct Request {
    query: String,
    count: usize,
    workers: usize,
}
#[derive(Serialize, Clone, Debug)]
struct Candidate {
    title: String,
    author: String,
    license: String,
    source: String,
    thumbnail: String,
}
#[derive(Clone, Serialize)]
struct Meta {
    slot: usize,
    agent: usize,
    source: String,
    title: String,
    author: String,
    license: String,
    file: String,
    hash: String,
    input_hash: String,
    width: u32,
    height: u32,
}
#[derive(Clone, Serialize)]
struct Photo {
    #[serde(flatten)]
    meta: Meta,
    preview: String,
}
#[derive(Clone, Serialize)]
pub struct Done {
    timeline_version: u8,
    #[serde(skip)]
    pin: ReplayPin,
    anchor: Anchor,
    photos: Vec<Photo>,
    folder: String,
    query: String,
    count: usize,
    message: String,
}
#[derive(Clone, Serialize)]
pub(crate) struct Step {
    run: String,
    slot: usize,
    agent: usize,
    stage: &'static str,
    message: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    ticket: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    photo: Option<Photo>,
}

type TicketMap = HashMap<(String, usize), (String, mpsc::SyncSender<()>)>;
#[derive(Clone, Default)]
pub struct Picks(Arc<Mutex<TicketMap>>);
impl Picks {
    fn pick(&self, run: String, slot: usize, ticket: String) -> Result<()> {
        let mut pending = self.0.lock().map_err(|_| "Selection queue unavailable.")?;
        let key = (run, slot);
        if pending.get(&key).is_none_or(|(t, _)| *t != ticket) {
            return Err("This picture selection is no longer active.".into());
        }
        let (_, tx) = pending.remove(&key).ok_or("Stale selection.")?;
        tx.try_send(())
            .map_err(|_| "This worker stopped waiting.".into())
    }
    fn wait(&self, s: &Step, stop: &AtomicBool, emit: &impl Fn(Step) -> Result<()>) -> Result<()> {
        let key = (s.run.clone(), s.slot);
        let ticket = audit::token();
        let (tx, rx) = mpsc::sync_channel(1);
        let mut target = s.clone();
        target.ticket = Some(ticket.clone());
        {
            let mut map = self.0.lock().map_err(|_| "Selection queue unavailable.")?;
            if map.contains_key(&key) {
                return Err("Duplicate selection.".into());
            }
            map.insert(key.clone(), (ticket, tx));
        }
        let result = (|| {
            running(stop)?;
            emit(target)?;
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(8) {
                running(stop)?;
                match rx.recv_timeout(Duration::from_millis(40)) {
                    Ok(()) => return running(stop),
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                }
            }
            Err("No selection received from the desktop.".into())
        })();
        self.0
            .lock()
            .map_err(|_| "Selection queue unavailable.")?
            .remove(&key);
        result
    }
}
#[tauri::command]
pub fn gallery_pick(state: State<Session>, run: String, slot: usize, ticket: String) -> Result<()> {
    running(&state.stop)?;
    state.picks.pick(run, slot, ticket)
}
struct Log {
    plan: String,
    policy: String,
    chain: Mutex<Chain>,
}
impl Log {
    fn record(&self, tool: &str, status: &str, before: &str, after: &str) -> Result<()> {
        self.chain
            .lock()
            .map_err(|_| "Gallery proof unavailable.")?
            .record(
                &self.plan,
                &self.policy,
                before,
                after,
                tool,
                status,
                "none",
            )
    }
}
struct Pool<'a> {
    log: &'a Log,
    run: &'a str,
    dir: &'a Path,
    stop: &'a AtomicBool,
    picks: &'a Picks,
    unavailable: AtomicBool,
    manifest: &'a str,
    taken: Mutex<Vec<(String, u64)>>,
    spares: Mutex<VecDeque<&'a Candidate>>,
}
impl Pool<'_> {
    fn one(
        &self,
        slot: usize,
        agent: usize,
        candidate: Option<&Candidate>,
        emit: &impl Fn(Step) -> Result<()>,
        get: &impl Fn(&str) -> Result<commons::Picture>,
    ) -> Result<Option<Photo>> {
        let event = |stage, message: String, photo| Step {
            run: self.run.into(),
            stage,
            slot,
            agent,
            message,
            ticket: None,
            photo,
        };
        let tool = |op: &str| format!("gallery.{op}.{slot}.{agent}");
        let mut next = candidate;
        let mut reason = "No additional matching photos found.".to_string();
        for _ in 0..3 {
            running(self.stop)?;
            if self.unavailable.load(Ordering::SeqCst) {
                reason = commons::BUSY.into();
                break;
            }
            let Some(item) = next.take() else { break };
            let url_hash = hash(&item.source);
            if let Err(e) =
                self.picks
                    .wait(&event("target", item.title.clone(), None), self.stop, emit)
            {
                self.log
                    .record(&tool("pick"), "blocked", self.manifest, self.manifest)?;
                reason = e;
                break;
            }
            self.log
                .record(&tool("pick"), "applied", self.manifest, &url_hash)?;
            running(self.stop)?;
            emit(event("fetch", item.title.clone(), None))?;
            let result = get(&item.thumbnail);
            let mut retry = true;
            match result {
                Err(e) => {
                    self.log
                        .record(&tool("fetch"), "failed", &url_hash, &url_hash)?;
                    if e == commons::BUSY {
                        self.unavailable.store(true, Ordering::SeqCst);
                        retry = false
                    }
                    if e == STOPPED {
                        retry = false
                    }
                    reason = e;
                }
                Ok(pic) => {
                    self.log
                        .record(&tool("fetch"), "observed", &url_hash, &pic.input_hash)?;
                    running(self.stop)?;
                    let digest = hash(&pic.data);
                    let unique = {
                        let mut seen = self.taken.lock().map_err(|_| "Image index unavailable.")?;
                        if seen
                            .iter()
                            .any(|(d, f)| *d == digest || (f ^ pic.finger).count_ones() <= 4)
                        {
                            false
                        } else {
                            seen.push((digest.clone(), pic.finger));
                            true
                        }
                    };
                    if unique {
                        let file = format!("{:02}.jpg", slot + 1);
                        let path = self.dir.join(&file);
                        let result = (|| -> Result<()> {
                            running(self.stop)?;
                            audit::directory(self.dir)?;
                            create(&path, &pic.data)?;
                            if replay::read(&path, 4 * 1024 * 1024)? != pic.data {
                                return Err("Photo changed during save.".into());
                            }
                            Ok(())
                        })();
                        if let Err(e) = result {
                            self.log.record(
                                &tool("write"),
                                "failed",
                                &pic.input_hash,
                                &pic.input_hash,
                            )?;
                            return Err(e);
                        }
                        self.log
                            .record(&tool("write"), "verified", &pic.input_hash, &digest)?;
                        let photo = Photo {
                            meta: Meta {
                                slot,
                                agent,
                                source: item.source.clone(),
                                title: item.title.clone(),
                                author: item.author.clone(),
                                license: item.license.clone(),
                                file,
                                hash: digest,
                                input_hash: pic.input_hash,
                                width: pic.width,
                                height: pic.height,
                            },
                            preview: format!(
                                "data:image/jpeg;base64,{}",
                                STANDARD.encode(pic.data)
                            ),
                        };
                        emit(event(
                            "ready",
                            photo.meta.title.clone(),
                            Some(photo.clone()),
                        ))?;
                        return Ok(Some(photo));
                    }
                    self.log.record(
                        &tool("duplicate"),
                        "blocked",
                        &pic.input_hash,
                        &pic.input_hash,
                    )?;
                    reason = "Too similar to another picture.".into()
                }
            }
            if !retry {
                break;
            }
            next = self
                .spares
                .lock()
                .map_err(|_| "Photo queue unavailable.")?
                .pop_front();
            if next.is_some() {
                emit(event("retry", reason.clone(), None))?
            }
        }
        emit(event("failed", reason, None))?;
        Ok(None)
    }
}
fn write_checked(dir: &Path, name: &str, data: &[u8]) -> Result<String> {
    audit::directory(dir)?;
    let path = dir.join(name);
    create(&path, data)?;
    if replay::read(&path, data.len())? != data {
        return Err("Saved record changed.".into());
    }
    Ok(hash(data))
}

fn execute(
    base: &Path,
    r: &Request,
    picks: &Picks,
    stop: &AtomicBool,
    emit: impl Fn(Step) -> Result<()> + Sync,
    search: impl FnOnce() -> Result<Vec<Candidate>>,
    fetch: impl Fn(&str) -> Result<commons::Picture> + Sync,
) -> Result<Done> {
    commons::check(r)?;
    running(stop)?;
    let run = audit::token();
    let folder = format!("photos-{run}");
    let dir = base.join(&folder);
    let key = proof::identity(base)?;
    fs::create_dir(&dir).map_err(|_| "Cannot create a picture folder.")?;
    let plan = bytes(
        &json!({"v":1,"provider":"Wikimedia Commons","query":r.query,"count":r.count,"workers":r.workers,"policy":POLICY}),
    )?;
    let ph = write_checked(&dir, "plan.json", &plan)?;
    let receipts = dir.join("receipts.jsonl");
    let chain = Chain::new(&receipts, &run, &hash(audit::token()), key.clone())?;
    let recorder = replay::Recorder::new();
    let emit = |step: Step| recorder.emit(step, &emit);
    let log = Log {
        plan: ph.clone(),
        policy: hash(POLICY),
        chain: Mutex::new(chain),
    };
    for slot in 0..r.count.min(r.workers) {
        emit(Step {
            run: run.clone(),
            slot,
            agent: slot,
            stage: "search",
            message: "Searching Wikimedia Commons".into(),
            ticket: None,
            photo: None,
        })?
    }
    let mut failure = None;
    let items = search().unwrap_or_else(|error| {
        failure = Some(error);
        vec![]
    });
    let manifest = write_checked(&dir, "candidates.json", &bytes(&json!(items))?)?;
    log.record(
        "gallery.search",
        if failure.is_some() {
            "failed"
        } else {
            "observed"
        },
        &ph,
        &manifest,
    )?;
    let pool = Pool {
        log: &log,
        run: &run,
        dir: &dir,
        stop,
        picks,
        unavailable: AtomicBool::new(false),
        manifest: &manifest,
        taken: Mutex::new(vec![]),
        spares: Mutex::new(items.iter().skip(r.count).collect()),
    };
    let mut photos = vec![];
    std::thread::scope(|scope| {
        let mut jobs = vec![];
        for agent in 0..r.workers {
            let (pool, emit, fetch, items) = (&pool, &emit, &fetch, &items);
            jobs.push(scope.spawn(move || {
                let mut found = vec![];
                let mut error = None;
                for slot in (agent..r.count).step_by(r.workers) {
                    if stop.load(Ordering::SeqCst) {
                        break;
                    }
                    match pool.one(slot, agent, items.get(slot), emit, fetch) {
                        Ok(Some(p)) => found.push(p),
                        Ok(None) => {}
                        Err(e) => {
                            error = Some(e);
                            break;
                        }
                    }
                }
                (found, error)
            }))
        }
        for job in jobs {
            match job.join() {
                Ok((mut rows, err)) => {
                    photos.append(&mut rows);
                    if err.is_some() {
                        failure = err
                    }
                }
                Err(_) => failure = Some("A picture worker ended early.".into()),
            }
        }
    });
    photos.sort_by_key(|p| p.meta.slot);
    if pool.unavailable.load(Ordering::SeqCst) {
        failure = Some(commons::BUSY.into())
    }
    if stop.load(Ordering::SeqCst) {
        failure = Some(STOPPED.into())
    }
    let metadata = photos.iter().map(|p| &p.meta).collect::<Vec<_>>();
    let mh = write_checked(&dir, "photos.json", &bytes(&json!(metadata))?)?;
    let complete = failure.is_none() && photos.len() == r.count;
    log.record(
        "gallery.finish",
        if complete { "verified" } else { "failed" },
        &ph,
        &mh,
    )?;
    let anchor = log
        .chain
        .into_inner()
        .map_err(|_| "Could not finalize the gallery.")?
        .anchor;
    let original = replay::read(&receipts, 1024 * 1024)?;
    proof::verify(&original, &anchor)?;
    write_checked(&dir, "anchor.json", &bytes(&anchor)?)?;
    let pin = recorder.seal(base, r, &photos, complete, &anchor, key, &ph, &original)?;
    let status = failure.unwrap_or_else(|| {
        if complete {
            "Saved with sources in this workspace.".into()
        } else {
            "No more distinct matches were confirmed. Try another search.".into()
        }
    });
    let message = format!("{} of {} pictures · {}", photos.len(), r.count, status);
    Ok(Done {
        timeline_version: 1,
        pin,
        anchor,
        photos,
        folder,
        query: r.query.clone(),
        count: r.count,
        message,
    })
}

impl Request {
    pub(crate) fn for_read(query: &str, count: usize, workers: usize) -> Result<Self> {
        let request = Self {
            query: query.to_owned(),
            count,
            workers,
        };
        commons::check(&request)?;
        Ok(request)
    }
}

impl Done {
    pub(crate) fn anchor(&self) -> &Anchor {
        &self.anchor
    }
    pub(crate) fn delivered(&self) -> usize {
        self.photos.len()
    }
    pub(crate) fn retain(&self, task: &mut crate::Task, base: &Path) {
        for photo in &self.photos {
            task.gallery_links.insert(
                (self.anchor.run.clone(), photo.meta.slot),
                photo.meta.source.clone(),
            );
        }
        task.gallery_replays
            .insert(self.anchor.run.clone(), self.pin.clone());
        task.chat
            .exports
            .insert(self.folder.clone(), base.join(&self.folder));
    }
}

/// The caller must already have obtained native approval for this exact request.
pub(crate) fn approved_read(
    base: &Path,
    request: &Request,
    picks: &Picks,
    stop: &AtomicBool,
    emit: impl Fn(Step) -> Result<()> + Sync,
) -> Result<Done> {
    commons::check(request)?;
    running(stop)?;
    let client = commons::client()?;
    execute(
        base,
        request,
        picks,
        stop,
        emit,
        || commons::lookup(&client, &request.query, stop),
        |url| commons::fetch(&client, url, stop),
    )
}

#[tauri::command]
pub async fn gallery_run(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    request: Request,
) -> Result<Done> {
    let picks = state.picks.clone();
    work(state,move|t,stop|{
        commons::check(&request)?;
        crate::permissions::approve(&app,"Find public pictures?",&format!(
            "Search Wikimedia Commons for “{}”?\n\n{} picture(s) · {} worker(s)\n\nOnly the search subject and standard network metadata go to Wikimedia. Fetch public thumbnails and save JPEG previews and sources in this workspace. No messages, files or model keys are attached.\n\nAllow this search once?",request.query,request.count,request.workers),stop)?;
        let base=root(&app)?;
        let done=approved_read(&base,&request,&picks,stop,
            |s|app.emit("gallery-step",s).map_err(|_|"Desktop connection interrupted.".into()))?;
        done.retain(t,&base);
        if done.photos.len()==request.count && !stop.load(Ordering::SeqCst){
            t.handoffs.photos(&request.query,request.count,&done.anchor);
        }
        Ok(done)
    }).await
}

#[tauri::command]
pub async fn gallery_replay(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    run: String,
) -> Result<Recording> {
    work(state, move |t, stop| {
        let pin = t
            .gallery_replays
            .get(&run)
            .ok_or("This gallery is no longer available in this session.")?;
        pin.open(&root(&app)?, &run, stop)
    })
    .await
}

#[tauri::command]
pub async fn gallery_source(state: State<'_, Session>, run: String, slot: usize) -> Result<()> {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    work(state, move |t, stop| {
        let url = t
            .gallery_links
            .get(&(run, slot))
            .ok_or("No verified photo source for this session.")?;
        if !commons::allowed(url, true) {
            return Err("Source unavailable.".into());
        }
        let _focus = crate::windows::focus::acquire(stop)?;
        running(stop)?;
        let wide = |s: &str| s.encode_utf16().chain([0]).collect::<Vec<_>>();
        let rc = unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                wide("open").as_ptr(),
                wide(url).as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
        if rc as isize <= 32 {
            return Err("Windows could not open the source.".into());
        }
        Ok(())
    })
    .await
}
