// SPDX-License-Identifier: MIT
//! Local, picker-scoped search. Only the selected run's opaque IDs can reveal
//! containing folders. Receipts store commitments, never paths, queries or text.
use crate::{
    audit::{directory, token},
    dispatch::read_output,
    proof::*,
    root, work, Session,
};
use serde::{Deserialize, Serialize};
use std::{
    collections::{BTreeMap, HashMap},
    fs::{self, File},
    io::Read,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};
use tauri::Emitter;
use windows_sys::Win32::{
    Storage::FileSystem::{
        GetFileInformationByHandle, GetFinalPathNameByHandleW, BY_HANDLE_FILE_INFORMATION,
        FILE_FLAG_BACKUP_SEMANTICS, FILE_FLAG_OPEN_NO_RECALL, FILE_FLAG_OPEN_REPARSE_POINT,
        FILE_READ_ATTRIBUTES,
    },
    System::SystemInformation::GetSystemWindowsDirectoryW,
};

const ENTRIES: usize = 4096;
const DEPTH: usize = 6;
const PAGE: usize = 200;
const MIB: u64 = 1024 * 1024;
const MAX_READ: u64 = 128 * MIB;
const EXPIRY: Duration = Duration::from_secs(15 * 60);
const STOPPED: &str = "Local search stopped.";
const UNSAFE: &str = "Choose a regular local folder outside hidden, protected or cloud storage.";
const STALE: &str = "This result changed or expired. Search again.";

#[derive(Clone, Copy, Serialize, Deserialize, Debug, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
enum Mode {
    Names,
    Text,
    Duplicates,
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Request {
    mode: Mode,
    query: String,
    recursive: bool,
    workers: usize,
}
impl Request {
    fn check(&self) -> Result<()> {
        if self.workers > 4
            || self.query.chars().count() > 160
            || self.query.chars().any(unsafe_char)
            || (self.query.trim().is_empty() && self.mode != Mode::Duplicates)
        {
            return Err(
                "Enter a literal search up to 160 characters and choose Auto or 1–4 workers."
                    .into(),
            );
        }
        Ok(())
    }
}
#[derive(Serialize, Debug)]
struct Hit {
    id: String,
    name: String,
    relative: String,
    size: u64,
    worker: usize,
    digest: String,
    group: usize,
    lines: Vec<usize>,
    count: usize,
}

#[derive(Serialize)]
struct Findings {
    run: String,
    folder: String,
    mode: Mode,
    scanned: usize,
    skipped: usize,
    truncated: bool,
    workers: usize,
    groups: usize,
    total: usize,
    hits: Vec<Hit>,
}
#[derive(Serialize)]
pub struct Results {
    #[serde(flatten)]
    findings: Findings,
    anchor: Anchor,
}

#[derive(Clone, Serialize)]
struct Step<'a> {
    run: &'a str,
    worker: usize,
    stage: Mode,
    relative: &'a str,
}

#[derive(Default)]
pub struct State {
    current: Option<Selection>,
}
struct Selection {
    run: String,
    folder: PathBuf,
    observed: Instant,
    targets: HashMap<String, Candidate>,
}

fn running(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(STOPPED.into())
    } else {
        Ok(())
    }
}
fn unsafe_char(c: char) -> bool {
    c.is_control()
        || matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')
}
fn allowed_name(name: &str) -> bool {
    if name.is_empty()
        || name.starts_with(['.', '~', '$', ' '])
        || name.ends_with(['.', ' '])
        || name.contains(['/', '\\', ':', '"', '<', '>', '|', '?', '*'])
        || name.chars().any(unsafe_char)
    {
        return false;
    }
    let name = name.to_lowercase();
    let stem = name.split('.').next().unwrap_or_default().trim_end();
    let compact: String = name.chars().filter(|c| c.is_alphanumeric()).collect();
    !(matches!(
        stem,
        "con"
            | "prn"
            | "aux"
            | "nul"
            | "conin$"
            | "conout$"
            | "appdata"
            | "windows"
            | "programdata"
            | "program files"
            | "program files (x86)"
            | "system volume information"
            | "node_modules"
            | "env"
            | "ntuser"
            | "security"
            | "shadow"
            | "passwd"
            | "login data"
            | "cookies"
            | "history"
            | "vault"
            | "keychain"
            | "onedrive"
            | "dropbox"
            | "icloud"
            | "google drive"
    ) || ["lpt", "com"].iter().any(|p| {
        stem.strip_prefix(p).is_some_and(|s| {
            s.len() == 1 && s.as_bytes()[0].is_ascii_digit() || matches!(s, "¹" | "²" | "³")
        })
    }) || [
        "credential",
        "password",
        "passphrase",
        "secret",
        "token",
        "apikey",
        "privatekey",
        "wallet",
        "keyring",
        "keychain",
        "idrsa",
        "iddsa",
        "idecdsa",
        "ided25519",
        "authdata",
        "recoverycode",
        "onedrive",
        "icloud",
        "dropbox",
        "googledrive",
        "logindata",
        "sessionstore",
        "sshkey",
        "clientkey",
        "browserprofile",
    ]
    .iter()
    .any(|p| compact.contains(p))
        || name.split('.').any(|p| {
            matches!(
                p,
                "env"
                    | "key"
                    | "pem"
                    | "der"
                    | "p12"
                    | "pfx"
                    | "asc"
                    | "crt"
                    | "cer"
                    | "ovpn"
                    | "ppk"
                    | "keystore"
                    | "jks"
                    | "kdb"
                    | "kdbx"
                    | "gpg"
                    | "pgp"
                    | "dpapi"
                    | "lnk"
                    | "url"
                    | "scf"
                    | "website"
                    | "library-ms"
                    | "search-ms"
            )
        }))
}
fn normal(m: &fs::Metadata) -> bool {
    // Hidden, system, reparse, offline, encrypted, recall-on-open/access,
    // pinned and unpinned placeholders. Check before opening any data stream.
    m.file_attributes()
        & (0x2 | 0x4 | 0x400 | 0x1000 | 0x4000 | 0x40000 | 0x80000 | 0x100000 | 0x400000)
        == 0
}
const FLAGS: u32 = FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_OPEN_NO_RECALL;
fn exact(f: &File, p: &Path) -> bool {
    let mut buf = [0u16; 1024];
    let n = unsafe {
        GetFinalPathNameByHandleW(f.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32, 0)
    } as usize;
    n > 0
        && n < buf.len()
        && String::from_utf16(&buf[..n]).ok().and_then(|s| {
            s.strip_prefix(r"\\?\")
                .map(|s| s.eq_ignore_ascii_case(p.to_str().unwrap_or_default()))
        }) == Some(true)
}
fn guard(p: &Path) -> Result<File> {
    if !p
        .file_name()
        .and_then(|s| s.to_str())
        .is_some_and(allowed_name)
        || !fs::symlink_metadata(p).is_ok_and(|m| m.is_dir() && normal(&m))
    {
        return Err(UNSAFE.into());
    }
    let f = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(3)
        .custom_flags(FLAGS | FILE_FLAG_BACKUP_SEMANTICS)
        .open(p)
        .map_err(|_| UNSAFE)?;
    if !f.metadata().is_ok_and(|m| m.is_dir() && normal(&m)) || !exact(&f, p) {
        return Err(UNSAFE.into());
    }
    Ok(f)
}
// Validate and keep every parent open without FILE_SHARE_DELETE. Validate
// prefixes before consulting metadata so a UNC path cannot trigger a lookup.
fn guards(p: &Path) -> Result<Vec<File>> {
    let path = p.to_str().ok_or(UNSAFE)?;
    let b = path.as_bytes();
    if b.len() < 4
        || !b[0].is_ascii_alphabetic()
        || &b[1..3] != b":\\"
        || path.len() > 900
        || !path[3..].split('\\').all(allowed_name)
    {
        return Err(UNSAFE.into());
    }
    directory(Path::new(&path[..3])).map_err(|_| UNSAFE)?;
    let mut prefix = PathBuf::from(&path[..3]);
    let mut held = Vec::new();
    for part in path[3..].split('\\') {
        prefix.push(part);
        held.push(guard(&prefix)?);
    }
    Ok(held)
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Pin {
    volume: u32,
    index: u64,
    written: u64,
    size: u64,
}
fn pin(f: &File, path: &Path) -> Option<Pin> {
    let m = f.metadata().ok()?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    if !m.is_file()
        || !normal(&m)
        || !exact(f, path)
        || unsafe { GetFileInformationByHandle(f.as_raw_handle(), &mut info) } == 0
        || info.nNumberOfLinks != 1
    {
        return None;
    }
    Some(Pin {
        volume: info.dwVolumeSerialNumber,
        index: (info.nFileIndexHigh as u64) << 32 | info.nFileIndexLow as u64,
        written: m.last_write_time(),
        size: m.len(),
    })
}
fn attributes(p: &Path) -> Option<Pin> {
    let f = fs::OpenOptions::new()
        .access_mode(FILE_READ_ATTRIBUTES)
        .share_mode(1)
        .custom_flags(FLAGS)
        .open(p)
        .ok()?;
    pin(&f, p)
}
#[derive(Clone)]
struct Candidate {
    relative: String,
    pin: Pin,
}
fn text_document(name: &str) -> bool {
    name.rsplit_once('.').is_some_and(|(_, ext)| {
        matches!(
            ext.to_ascii_lowercase().as_str(),
            "txt"
                | "md"
                | "markdown"
                | "rst"
                | "csv"
                | "tsv"
                | "tex"
                | "srt"
                | "vtt"
                | "adoc"
                | "org"
        )
    })
}

#[derive(Default)]
struct Inventory {
    entries: usize,
    skipped: usize,
    truncated: bool,
    candidates: Vec<Candidate>,
}
impl Inventory {
    fn walk(
        &mut self,
        root: &Path,
        dir: &Path,
        depth: usize,
        request: &Request,
        stop: &AtomicBool,
    ) -> Result<()> {
        running(stop)?;
        let Ok(entries) = fs::read_dir(dir) else {
            if depth == 0 {
                return Err("Windows could not read the selected folder.".into());
            }
            self.skipped += 1;
            return Ok(());
        };
        for item in entries {
            running(stop)?;
            if self.entries >= ENTRIES {
                self.truncated = true;
                break;
            }
            self.entries += 1;
            let Ok(item) = item else {
                self.skipped += 1;
                continue;
            };
            let path = item.path();
            let Some(name) = path
                .file_name()
                .and_then(|s| s.to_str())
                .filter(|s| allowed_name(s))
            else {
                self.skipped += 1;
                continue;
            };
            let Some(relative) = path.strip_prefix(root).ok().and_then(|p| p.to_str()) else {
                self.skipped += 1;
                continue;
            };
            if path.as_os_str().len() > 900 {
                self.skipped += 1;
                continue;
            }
            let Ok(m) = item.metadata() else {
                self.skipped += 1;
                continue;
            };
            if !normal(&m) {
                self.skipped += 1;
                continue;
            }
            if m.is_dir() {
                if !request.recursive {
                    continue;
                }
                if depth >= DEPTH {
                    self.skipped += 1;
                    self.truncated = true;
                    continue;
                }
                let Ok(_held) = guard(&path) else {
                    self.skipped += 1;
                    continue;
                };
                self.walk(root, &path, depth + 1, request, stop)?;
                continue;
            }
            // "Sam" is an ordinary profile directory. Exclude registry hive
            // files and their backup copies after establishing the entry type.
            if !m.is_file()
                || name
                    .split('.')
                    .next()
                    .is_some_and(|s| s.eq_ignore_ascii_case("sam"))
                || request.mode == Mode::Text && !text_document(name)
            {
                self.skipped += 1;
                continue;
            }
            let Some(pin) = attributes(&path) else {
                self.skipped += 1;
                continue;
            };
            if request.mode == Mode::Text && pin.size > MIB
                || request.mode == Mode::Duplicates && pin.size > 16 * MIB
            {
                self.skipped += 1;
                self.truncated = true;
                continue;
            }
            self.candidates.push(Candidate {
                relative: relative.into(),
                pin,
            });
        }
        Ok(())
    }
}

// A second open is required for content. Reject replacements before reading,
// deny sharing for writes/deletes, and keep bounded reads interruptible.
fn content(root: &Path, c: &Candidate, stop: &AtomicBool) -> Option<Vec<u8>> {
    let path = root.join(&c.relative);
    let _held = guards(path.parent()?).ok()?;
    let mut file = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(FLAGS)
        .open(&path)
        .ok()?;
    if pin(&file, &path)? != c.pin || c.pin.size > 16 * MIB {
        return None;
    }
    let mut data = vec![0; c.pin.size as usize];
    for chunk in data.chunks_mut(64 * 1024) {
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        file.read_exact(chunk).ok()?;
    }
    (pin(&file, &path)? == c.pin).then_some(data)
}
fn text_lines(data: &[u8], query: &str) -> Option<(usize, Vec<usize>)> {
    let text = std::str::from_utf8(data)
        .ok()?
        .trim_start_matches('\u{feff}');
    if text
        .chars()
        .any(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
    {
        return None;
    }
    let lower = text.to_lowercase();
    if [
        "private key-----",
        "authorization:",
        "client_secret",
        "password=",
        "password:",
        "api_key",
        "api-key:",
        "bearer ",
        "access_token",
        "ghp_",
        "github_pat_",
        "sk-proj-",
    ]
    .iter()
    .any(|key| lower.contains(key))
    {
        return None;
    }
    let mut lines = Vec::new();
    let mut count = 0;
    for (line, s) in lower.lines().enumerate() {
        if s.contains(query) {
            count += 1;
            if lines.len() < 8 {
                lines.push(line + 1);
            }
        }
    }
    Some((count, lines))
}

fn filename(c: &Candidate) -> &str {
    c.relative.rsplit('\\').next().unwrap_or_default()
}
struct Search<'a> {
    folder: &'a Path,
    run: &'a str,
    mode: Mode,
    query: String,
    stop: &'a AtomicBool,
    progress: &'a (dyn Fn(Step<'_>) + Sync),
}

#[derive(Default)]
struct Batch {
    hits: Vec<(Hit, Candidate)>,
    skipped: usize,
}
impl Search<'_> {
    fn run_worker(&self, jobs: &[Candidate], worker: usize, workers: usize) -> Result<Batch> {
        let mut batch = Batch::default();
        let mut last = None::<Instant>;
        for c in jobs.iter().skip(worker - 1).step_by(workers) {
            running(self.stop)?;
            let name = filename(c);
            let (digest, count, lines) = match self.mode {
                Mode::Names => (
                    String::new(),
                    usize::from(name.to_lowercase().contains(&self.query)),
                    vec![],
                ),
                Mode::Text | Mode::Duplicates => {
                    let Some(data) = content(self.folder, c, self.stop) else {
                        batch.skipped += 1;
                        continue;
                    };
                    if self.mode == Mode::Text {
                        let Some((count, lines)) = text_lines(&data, &self.query) else {
                            batch.skipped += 1;
                            continue;
                        };
                        (
                            if count != 0 {
                                hash(&data)
                            } else {
                                String::new()
                            },
                            count,
                            lines,
                        )
                    } else {
                        (hash(&data), 1, vec![])
                    }
                }
            };
            running(self.stop)?;
            if last.is_none_or(|t| t.elapsed() >= Duration::from_millis(125)) {
                (self.progress)(Step {
                    run: self.run,
                    worker,
                    stage: self.mode,
                    relative: if count > 0 && self.mode != Mode::Duplicates {
                        &c.relative
                    } else {
                        ""
                    },
                });
                last = Some(Instant::now());
            }
            if count > 0 {
                let hit = Hit {
                    id: token(),
                    name: name.into(),
                    relative: c.relative.clone(),
                    size: c.pin.size,
                    worker,
                    digest,
                    group: 0,
                    lines,
                    count: if self.mode == Mode::Text { count } else { 0 },
                };
                batch.hits.push((hit, c.clone()));
            }
        }
        running(self.stop)?;
        Ok(batch)
    }
}

fn scan(
    folder: &Path,
    request: &Request,
    run: &str,
    stop: &AtomicBool,
    progress: &(dyn Fn(Step<'_>) + Sync),
) -> Result<(Findings, Selection)> {
    running(stop)?;
    request.check()?;
    let _held = guards(folder)?;
    let mut inv = Inventory::default();
    inv.walk(folder, folder, 0, request, stop)?;
    let query = request.query.trim().to_lowercase();
    let mut jobs = inv.candidates;
    jobs.sort_by(|a, b| a.relative.cmp(&b.relative));
    let initial = jobs.len();
    if request.mode == Mode::Duplicates {
        // A unique file length rules out exact duplicates without accessing content.
        jobs.retain(|c| filename(c).to_lowercase().contains(&query));
        let mut sizes = HashMap::new();
        for c in &jobs {
            *sizes.entry(c.pin.size).or_insert(0usize) += 1;
        }
        jobs.retain(|c| sizes[&c.pin.size] > 1);
    }
    let mut scanned = initial;
    if request.mode != Mode::Names {
        let mut remaining = MAX_READ;
        jobs.retain(|c| {
            if c.pin.size > remaining {
                inv.truncated = true;
                inv.skipped += 1;
                scanned -= 1;
                false
            } else {
                remaining -= c.pin.size;
                true
            }
        });
    }
    let workers = if request.workers == 0 {
        thread::available_parallelism()
            .map_or(1, |n| n.get())
            .min(4)
    } else {
        request.workers
    }
    .min(jobs.len());
    let search = Search {
        folder,
        run,
        mode: request.mode,
        query,
        stop,
        progress,
    };
    let mut matches = Vec::new();
    thread::scope(|scope| -> Result<()> {
        let mut pool = Vec::new();
        let (search, jobs) = (&search, &jobs);
        for n in 1..=workers {
            pool.push(scope.spawn(move || search.run_worker(jobs, n, workers)));
        }
        for handle in pool {
            let batch = handle.join().map_err(|_| "Local worker interrupted.")??;
            scanned -= batch.skipped;
            inv.skipped += batch.skipped;
            matches.extend(batch.hits);
        }
        Ok(())
    })?;
    matches.sort_by(|(a, _), (b, _)| a.relative.cmp(&b.relative));
    let mut hits = Vec::new();
    let mut targets = HashMap::new();
    let mut groups = 0;
    let mut total = 0;
    if request.mode == Mode::Duplicates {
        let mut by_digest = BTreeMap::new();
        for pair in matches {
            by_digest
                .entry(pair.0.digest.clone())
                .or_insert_with(Vec::new)
                .push(pair);
        }
        for group in by_digest.into_values().filter(|g| g.len() >= 2) {
            groups += 1;
            total += group.len();
            if PAGE - hits.len() < 2 {
                continue;
            }
            for (mut hit, candidate) in group.into_iter().take(PAGE - hits.len()) {
                hit.group = groups;
                targets.insert(hit.id.clone(), candidate);
                hits.push(hit);
            }
        }
    } else {
        total = matches.len();
        for (hit, candidate) in matches.into_iter().take(PAGE) {
            targets.insert(hit.id.clone(), candidate);
            hits.push(hit);
        }
    }
    running(stop)?;
    let found = Findings {
        run: run.into(),
        folder: folder
            .file_name()
            .and_then(|p| p.to_str())
            .ok_or(UNSAFE)?
            .into(),
        mode: request.mode,
        scanned,
        skipped: inv.skipped,
        truncated: inv.truncated || total > hits.len(),
        workers,
        groups,
        total,
        hits,
    };
    Ok((
        found,
        Selection {
            run: run.into(),
            folder: folder.into(),
            observed: Instant::now(),
            targets,
        },
    ))
}

// Sign only commitments. The current process retains each reveal capability;
// there is no request parameter for a path or program to open.
fn signed<T>(
    base: &Path,
    run: &str,
    tool: &str,
    plan: String,
    operation: impl FnOnce() -> Result<(T, String)>,
) -> Result<(T, Anchor)> {
    directory(base)?;
    let dir = base.join(format!("find-{run}"));
    fs::create_dir(&dir).map_err(|_| "Could not create the search receipt.")?;
    directory(&dir)?;
    let path = dir.join("receipts.jsonl");
    let mut chain = Chain::new(
        &path,
        run,
        &hash(rand::random::<[u8; 32]>()),
        identity(base)?,
    )?;
    let policy =
        hash(b"local-search/v1;fixed-local;picker-only;attributes;deny-links;read-only;no-network");
    chain.record(
        &plan,
        &policy,
        &hash(b"pending"),
        &plan,
        tool,
        "prepared",
        "none",
    )?;
    let result = operation();
    let (digest, status) = match &result {
        Ok((_, commitment)) => (commitment.clone(), "observed"),
        Err(_) => (hash(b"operation-incomplete"), "failed"),
    };
    chain.record(&plan, &policy, &plan, &digest, tool, status, "none")?;
    let anchor = chain.anchor.clone();
    drop(chain);
    let records = verify(&read_output(&path, 65536)?, &anchor)?;
    if records
        .last()
        .is_none_or(|r| r.post_state_hash != digest || r.plan_hash != plan)
    {
        return Err("Search commitment mismatch.".into());
    }
    create(&dir.join("anchor.json"), &bytes(&anchor)?)?;
    Ok((result?.0, anchor))
}
fn separate(folder: &Path, workspace: &Path) -> Result<()> {
    let f = PathBuf::from(folder.to_str().ok_or(UNSAFE)?.to_lowercase());
    let w = PathBuf::from(workspace.to_str().ok_or(UNSAFE)?.to_lowercase());
    if f.starts_with(&w) || w.starts_with(&f) {
        return Err("Choose a folder separate from SwarmOS app storage.".into());
    }
    Ok(())
}
fn find(
    base: &Path,
    folder: &Path,
    request: &Request,
    stop: &AtomicBool,
    progress: &(dyn Fn(Step<'_>) + Sync),
) -> Result<(Results, Selection)> {
    separate(folder, base)?;
    let run = token();
    let plan = hash(bytes(&("local-find/v1", &run, folder, request))?);
    let ((findings, selection), anchor) = signed(base, &run, "local.find", plan, || {
        let result = scan(folder, request, &run, stop, progress)?;
        let commitment = hash(bytes(&result.0)?);
        Ok((result, commitment))
    })?;
    Ok((Results { findings, anchor }, selection))
}
impl Selection {
    fn reveal(
        &self,
        run: &str,
        id: &str,
        stop: &AtomicBool,
        launch: impl FnOnce(&Path) -> Result<()>,
    ) -> Result<()> {
        running(stop)?;
        if self.run != run || self.observed.elapsed() > EXPIRY {
            return Err(STALE.into());
        }
        let c = self.targets.get(id).ok_or(STALE)?;
        let path = self.folder.join(&c.relative);
        let parent = path
            .parent()
            .filter(|p| p.starts_with(&self.folder))
            .ok_or(STALE)?;
        let _held = guards(parent)?;
        if attributes(&path) != Some(c.pin) {
            return Err(STALE.into());
        }
        // Refuse Explorer command/namespace and environment expansion syntax.
        if parent.to_str().ok_or(STALE)?.contains(['%', ',', '{', '}']) {
            return Err("Open this containing folder manually.".into());
        }
        running(stop)?;
        launch(parent)
    }
}
fn explorer(parent: &Path) -> Result<()> {
    let mut buf = [0u16; 512];
    let n = unsafe { GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    if n == 0 || n >= buf.len() {
        return Err("Windows Explorer unavailable.".into());
    }
    let exe =
        PathBuf::from(String::from_utf16(&buf[..n]).map_err(|_| "Windows Explorer unavailable.")?)
            .join("explorer.exe");
    Command::new(exe)
        .arg(parent)
        .spawn()
        .map_err(|_| "Windows Explorer could not start.")?;
    Ok(())
}

#[tauri::command]
pub async fn local_find(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    request: Request,
) -> Result<Option<Results>> {
    work(state, move |t, stop| {
        t.local_search = State::default();
        request.check()?;
        let title = match request.mode {
            Mode::Names => "Search filenames only",
            Mode::Text => "Read small UTF-8 documents for matching lines",
            Mode::Duplicates => "Compare local file contents by SHA-256",
        };
        let Some(folder) = crate::windows::focus::pick(stop, || rfd::FileDialog::new()
            .set_title(format!(
                "{title} · {}",
                if request.recursive {
                    "Include subfolders"
                } else {
                    "This folder only"
                }
            ))
            .pick_folder())?
        else {
            return Ok(None);
        };
        running(stop)?;
        let _held = guards(&folder)?;
        use tauri::Manager;
        separate(
            &folder,
            &app.path()
                .app_local_data_dir()
                .map_err(|_| "Local storage unavailable.")?
                .join("Workspaces"),
        )?;
        let (results, selection) = find(&root(&app)?, &folder, &request, stop, &|step| {
            let _ = app.emit("local-find-step", step);
        })?;
        t.local_search.current = Some(selection);
        if request.mode == Mode::Names && !results.findings.truncated && !stop.load(Ordering::SeqCst) {
            t.handoffs.local(&request.query, results.findings.total, &results.anchor);
        }
        Ok(Some(results))
    })
    .await
}

#[tauri::command]
pub async fn local_reveal(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    run: String,
    id: String,
) -> Result<Anchor> {
    work(state, move |t, stop| {
        let selection = t.local_search.current.as_ref().ok_or(STALE)?;
        if selection.run != run || !selection.targets.contains_key(&id) {
            return Err(STALE.into());
        }
        let reveal_run = token();
        let plan = hash(bytes(&("local-reveal/v1", &reveal_run, &run, &id))?);
        let (_, anchor) = signed(
            &root(&app)?,
            &reveal_run,
            "local.explorer.request",
            plan,
            || {
                selection.reveal(&run, &id, stop, explorer)?;
                Ok(((), hash(b"explorer-process-started")))
            },
        )?;
        Ok(anchor)
    })
    .await
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::{os::windows::ffi::OsStrExt, sync::Mutex};
    struct Temp {
        dir: PathBuf,
        root: PathBuf,
        base: PathBuf,
    }
    impl Temp {
        fn new() -> Self {
            let repo = Path::new(env!("CARGO_MANIFEST_DIR")).parent().unwrap();
            let scratch = repo.join("work");
            let parent = if scratch.is_dir() { &scratch } else { repo };
            let dir = parent.join(format!("local-find-test-{}", token()));
            fs::create_dir(&dir).unwrap();
            let root = dir.join("Selected");
            let base = dir.join("Receipts");
            fs::create_dir(&root).unwrap();
            fs::create_dir(&base).unwrap();
            Self { dir, root, base }
        }
        fn add(&self, name: &str, data: impl AsRef<[u8]>) -> PathBuf {
            let p = self.root.join(name);
            fs::create_dir_all(p.parent().unwrap()).unwrap();
            create(&p, data.as_ref()).unwrap();
            p
        }
        fn search(&self, mode: Mode, query: &str) -> (Findings, Selection) {
            scan(
                &self.root,
                &request(mode, query),
                "run",
                &AtomicBool::new(false),
                &|_| {},
            )
            .unwrap()
        }
    }
    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.dir);
        }
    }
    fn request(mode: Mode, query: &str) -> Request {
        Request {
            mode,
            query: query.into(),
            recursive: true,
            workers: 3,
        }
    }
    #[test]
    fn request_and_path_checks_precede_access() {
        for p in [
            r"\\host\share\folder",
            r"\\?\C:\folder",
            r"C:\",
            r"C:\..\no",
            r"C:\folder:file",
            r"folder",
        ] {
            assert!(guards(Path::new(p)).is_err());
        }
        for q in ["", "   ", "\n", "a\u{202e}b", &"x".repeat(161)] {
            assert!(request(Mode::Text, q).check().is_err());
        }
        assert!(request(Mode::Duplicates, "").check().is_ok());
        let mut req = request(Mode::Names, "ok");
        req.workers = 5;
        assert!(req.check().is_err());
        let forged =
            r#"{"query":"x","mode":"text","recursive":false,"workers":0,"folder":"other"}"#;
        assert!(serde_json::from_str::<Request>(forged).is_err());
        assert!(separate(Path::new(r"C:\App"), Path::new(r"C:\app\work")).is_err());
        assert!(separate(Path::new(r"C:\App2"), Path::new(r"C:\App")).is_ok());
    }
    #[test]
    fn filters_sensitive_names_and_aliases() {
        for n in [
            "~draft",
            "hidden.",
            "LPT1.txt",
            "NUL",
            "a:stream",
            "a/../x",
            "credentials.csv",
            "OneDrive - Team",
            "id_ed25519",
            "API-key.txt",
            "user.pfx",
            "device.dpapi",
            ".git",
            "logins.env.old",
            "A\u{2066}B",
            "Shortcut.LNK",
            "website.URL",
            "p.key.bak",
        ] {
            assert!(!allowed_name(n), "{n}");
        }
        for n in ["Research Notes.csv", "ReadMe.MD", "食事.txt", "Quarter 2"] {
            assert!(allowed_name(n));
        }
    }
    #[test]
    fn profile_directories_do_not_match_registry_hive_exclusions() {
        let t = Temp::new();
        t.add(r"Sam\Documents\invoice.txt", "fixture");
        t.add(r"Sam\SAM", "excluded");
        t.add(r"Sam\SAM.save", "excluded");
        let (f, _) = t.search(Mode::Text, "fixture");
        assert_eq!((f.scanned, f.total, f.skipped), (1, 1, 2));
        assert_eq!(f.hits[0].relative, r"Sam\Documents\invoice.txt");
        let (names, _) = t.search(Mode::Names, "sam");
        assert_eq!((names.total, names.skipped), (0, 2));
    }
    #[test]
    fn names_are_literal_case_insensitive_and_content_free() {
        let t = Temp::new();
        let p = t.add("Sprint[2].pdf", b"\xff\x00");
        t.add(r"two\Sprint[2].txt", "second");
        t.add("Sprint2.txt", "Sprint[2]");
        t.add("irrelevant.txt", "Sprint[2]");
        let mut req = request(Mode::Names, "sPRiNT[2]");
        req.recursive = false;
        let stop = AtomicBool::new(false);
        let (top, _) = scan(&t.root, &req, "run", &stop, &|_| {}).unwrap();
        assert_eq!((top.total, top.scanned), (1, 3));
        assert!(top.hits[0].digest.is_empty());
        assert_eq!(top.hits[0].size, 2);
        let (all, _) = t.search(Mode::Names, &req.query);
        assert_eq!(all.total, 2);
        assert_eq!(all.hits[1].relative, r"two\Sprint[2].txt");
        assert_eq!(fs::read(p).unwrap(), b"\xff\x00");
    }
    #[test]
    fn text_only_returns_matching_line_numbers_and_a_digest() {
        let t = Temp::new();
        let data = "\u{feff}ÅBC åbc\r\nnone\r\nÅbc\nÅbc\nÅbc\nÅbc\nÅbc\nÅbc\nÅbc\nÅbc\n";
        t.add("memo.MD", data);
        t.add("empty.csv", "");
        t.add("notes.txt", "Åbc\npassword=fixture");
        t.add("broken.txt", b"test\xff");
        t.add("binary.txt", b"test\0");
        t.add("book.xlsx", data);
        t.add(".hidden.txt", data);
        let (f, _) = t.search(Mode::Text, "åbc");
        assert_eq!((f.scanned, f.total, f.skipped), (2, 1, 5));
        assert_eq!(f.hits[0].lines, [1, 3, 4, 5, 6, 7, 8, 9]);
        assert_eq!(f.hits[0].count, 9);
        assert_eq!(f.hits[0].digest, hash(data));
        assert!(!String::from_utf8(bytes(&f).unwrap())
            .unwrap()
            .contains("ÅBC"));
    }
    #[test]
    fn duplicate_pairs_require_real_identical_bytes_and_respect_filter() {
        let t = Temp::new();
        for (name, data) in [
            ("one-a.bin", "xyz"),
            (r"more\one-b.bin", "xyz"),
            ("other.bin", "zyx"),
            ("two-a.bin", ""),
            ("two-b.bin", ""),
            ("two-c.bin", "new size"),
        ] {
            t.add(name, data);
        }
        let (f, _) = t.search(Mode::Duplicates, "");
        assert_eq!((f.groups, f.total), (2, 4));
        for pair in f.hits.chunks_exact(2) {
            assert_eq!(pair[0].digest, pair[1].digest);
            assert_eq!(pair[0].group, pair[1].group);
        }
        let (only, _) = t.search(Mode::Duplicates, "ONE-");
        assert_eq!((only.groups, only.total), (1, 2));
        assert!(only.hits.iter().all(|h| h.digest == hash("xyz")));
        let (none, _) = t.search(Mode::Duplicates, "one-A");
        assert_eq!((none.groups, none.workers, none.total), (0, 0, 0));
    }
    #[test]
    fn hidden_system_and_multilink_files_are_excluded() {
        use windows_sys::Win32::Storage::FileSystem::SetFileAttributesW;
        let t = Temp::new();
        let p = t.add("visible.txt", "abc");
        fs::hard_link(p, t.root.join("link.txt")).unwrap();
        for (name, attr) in [("hidden.txt", 2), ("system.txt", 4)] {
            let path = t.add(name, "abc");
            let wide: Vec<_> = path.as_os_str().encode_wide().chain([0]).collect();
            assert_ne!(unsafe { SetFileAttributesW(wide.as_ptr(), attr) }, 0);
        }
        t.add(r"OneDrive\copy.txt", "abc");
        let (f, _) = t.search(Mode::Names, "txt");
        assert_eq!((f.total, f.skipped), (0, 5));
    }
    #[test]
    fn fixture_symlinks_never_escape_if_supported() {
        use std::os::windows::fs::{symlink_dir, symlink_file};
        let t = Temp::new();
        create(&t.base.join("outside.txt"), b"outside").unwrap();
        let _ = symlink_dir(&t.base, t.root.join("outside"));
        let _ = symlink_file(t.base.join("outside.txt"), t.root.join("other.txt"));
        let (f, _) = t.search(Mode::Text, "outside");
        assert_eq!((f.total, f.scanned), (0, 0));
    }
    #[test]
    fn stop_interrupts_real_parallel_work_and_progress_hides_nonmatches() {
        let t = Temp::new();
        for n in 1..=8 {
            t.add(&format!("note-{n}.txt"), "quiet");
        }
        let stop = AtomicBool::new(false);
        let workers = Mutex::new(vec![]);
        let req = request(Mode::Text, "absent");
        let (f, _) = scan(&t.root, &req, "run", &stop, &|event| {
            assert_eq!(event.relative, "");
            workers.lock().unwrap().push(event.worker);
        })
        .unwrap();
        assert_eq!((f.workers, f.scanned), (3, 8));
        for n in 1..=3 {
            assert!(workers.lock().unwrap().contains(&n));
        }
        assert!(scan(&t.root, &req, "run", &stop, &|_| stop
            .store(true, Ordering::SeqCst))
        .is_err());
        assert!(scan(&t.root, &req, "run", &stop, &|_| panic!()).is_err());
    }
    #[test]
    fn truncation_is_explicit_for_size_depth_and_page() {
        let t = Temp::new();
        for n in 0..=PAGE {
            t.add(&format!("{n}.txt"), "needle");
        }
        t.add(r"a\b\c\d\e\f\g\deep.txt", "needle");
        t.add("big.txt", vec![b'a'; (MIB + 1) as usize]);
        let (f, sel) = t.search(Mode::Text, "needle");
        assert_eq!(
            (f.hits.len(), f.total, sel.targets.len(), f.skipped),
            (PAGE, PAGE + 1, PAGE, 2)
        );
        assert!(f.truncated);
    }
    #[test]
    fn reveal_only_pinned_current_result_parent_without_executing() {
        let t = Temp::new();
        let p = t.add(r"notes\letter.txt", "old");
        let (f, mut sel) = t.search(Mode::Names, "letter");
        let id = &f.hits[0].id;
        let stop = AtomicBool::new(false);
        sel.reveal("run", id, &stop, |dir| {
            assert_eq!(dir, t.root.join("notes"));
            Ok(())
        })
        .unwrap();
        assert!(sel.reveal("old", id, &stop, |_| panic!()).is_err());
        assert!(sel.reveal("run", "../other", &stop, |_| panic!()).is_err());
        fs::rename(&p, t.root.join("previous.txt")).unwrap();
        t.add(r"notes\letter.txt", "new");
        assert!(sel.reveal("run", id, &stop, |_| panic!()).is_err());
        sel.observed -= EXPIRY;
        assert!(sel.reveal("run", id, &stop, |_| panic!()).is_err());
    }
    #[test]
    fn signed_commitment_binds_actual_findings_without_persisting_raw_names_or_text() {
        let t = Temp::new();
        t.add("customer.txt", "synthetic phrase");
        let (mut result, _) = find(
            &t.base,
            &t.root,
            &request(Mode::Text, "synthetic"),
            &AtomicBool::new(false),
            &|_| {},
        )
        .unwrap();
        let dir = t.base.join(format!("find-{}", result.findings.run));
        let bytes_on_disk = fs::read(dir.join("receipts.jsonl")).unwrap();
        let records = verify(&bytes_on_disk, &result.anchor).unwrap();
        assert_eq!(records.len(), 2);
        let body = String::from_utf8(bytes(&records).unwrap()).unwrap();
        for value in ["Selected", "customer.txt", "synthetic"] {
            assert!(!body.contains(value));
        }
        assert_eq!(
            records[1].post_state_hash,
            hash(bytes(&result.findings).unwrap())
        );
        result.findings.hits[0].count += 1;
        assert_ne!(
            records[1].post_state_hash,
            hash(bytes(&result.findings).unwrap())
        );
        assert_eq!(fs::read_dir(&t.root).unwrap().count(), 1);
    }
}
