// SPDX-License-Identifier: MIT
use crate::proof::*;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{
    collections::{BTreeMap, BTreeSet},
    fs,
    io::Read,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
    },
    path::{Path, PathBuf},
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, MoveFileExW, MOVEFILE_WRITE_THROUGH};

const LIMIT: u64 = 8 * 1024 * 1024;
pub fn token() -> String {
    hex::encode(rand::random::<[u8; 16]>())
}
fn io<T>(v: std::io::Result<T>) -> Result<T> {
    v.map_err(|x| x.to_string())
}
fn wide(p: &Path) -> Vec<u16> {
    p.as_os_str().encode_wide().chain([0]).collect()
}
fn move_new(from: &Path, to: &Path) -> Result<()> {
    if unsafe {
        MoveFileExW(
            wide(from).as_ptr(),
            wide(to).as_ptr(),
            MOVEFILE_WRITE_THROUGH,
        )
    } == 0
    {
        return Err(std::io::Error::last_os_error().to_string());
    }
    Ok(())
}
pub fn directory(p: &Path) -> Result<()> {
    let s = p.to_str().ok_or("Unsupported path")?;
    if !p.is_absolute()
        || s.as_bytes().get(1) != Some(&b':')
        || !s.is_char_boundary(3)
        || unsafe { GetDriveTypeW(wide(Path::new(&s[..3])).as_ptr()) } != 3
    {
        return Err("Choose a folder on a local fixed drive.".into());
    }
    for dir in p.ancestors() {
        let m = io(fs::symlink_metadata(dir))?;
        if !m.is_dir() || m.file_attributes() & 0x141400 != 0 {
            return Err("Links and cloud placeholders are unavailable.".into());
        }
    }
    Ok(())
}
fn read(p: &Path) -> Result<Vec<u8>> {
    directory(p.parent().ok_or("Expected a parent folder")?)?;
    let file = io(fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x200000)
        .open(p))?;
    let m = io(file.metadata())?;
    if !m.is_file() || m.file_attributes() & 0x141400 != 0 || m.len() > LIMIT {
        return Err("Only regular local files up to 8 MiB can be reviewed.".into());
    }
    let mut data = vec![];
    io(file.take(LIMIT + 1).read_to_end(&mut data))?;
    if data.len() as u64 != m.len() {
        return Err("File changed during review.".into());
    }
    Ok(data)
}
fn classify(name: &str) -> Result<&'static str> {
    let ext = name
        .rsplit_once('.')
        .ok_or("Select documents with file extensions.")?
        .1
        .to_ascii_lowercase();
    if name.len() > 112
        || name.contains([':', '\\', '/'])
        || name
            .chars()
            .any(|c| c.is_control() || matches!(c,'\u{202a}'..='\u{202e}'|'\u{2066}'..='\u{2069}'))
    {
        return Err("Unsupported filename.".into());
    }
    match ext.as_str() {
        "txt" | "md" | "rtf" | "docx" | "pdf" => Ok("Documents"),
        "xlsx" | "csv" | "tsv" | "json" => Ok("Data"),
        "png" | "jpg" | "jpeg" | "webp" => Ok("Images"),
        "pptx" => Ok("Slides"),
        _ => Err("Choose documents, images, spreadsheets or presentations.".into()),
    }
}
#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct Item {
    pub name: String,
    pub digest: String,
    pub size: usize,
    pub category: String,
    pub duplicate: bool,
    pub included: bool,
    pub worker: usize,
}
#[derive(Serialize, Clone)]
pub struct Preview {
    pub run: String,
    pub items: Vec<Item>,
    pub plan_hash: String,
    pub revision: u32,
    pub plan: Value,
    pub total: usize,
}
pub struct Plan {
    pub preview: Preview,
    sources: Vec<PathBuf>,
}
fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err("Stop requested. Inspect preserved copies before retrying.".into())
    } else {
        Ok(())
    }
}
pub fn inspect(mut sources: Vec<PathBuf>, stop: &AtomicBool) -> Result<Plan> {
    if !(1..=32).contains(&sources.len()) {
        return Err("Choose 1 to 32 files.".into());
    }
    sources.sort();
    let mut names = BTreeSet::new();
    for p in &sources {
        let n = p
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Unsupported filename.")?;
        classify(n)?;
        if !names.insert(n.to_lowercase()) {
            return Err("Choose files with unique names.".into());
        }
    }
    let count = std::thread::available_parallelism()
        .map_or(1, |n| n.get())
        .min(4)
        .min(sources.len());
    let mut entries = std::thread::scope(|s| -> Result<Vec<(usize, Item)>> {
        let mut handles = vec![];
        for worker in 0..count {
            let files = &sources;
            handles.push(s.spawn(move || -> Result<Vec<(usize, Item)>> {
                let mut rows = vec![];
                for i in (worker..files.len()).step_by(count) {
                    check(stop)?;
                    let p = &files[i];
                    let data = read(p)?;
                    let name = p
                        .file_name()
                        .and_then(|n| n.to_str())
                        .ok_or("File unavailable")?
                        .to_string();
                    rows.push((
                        i,
                        Item {
                            category: classify(&name)?.into(),
                            name,
                            digest: hash(&data),
                            size: data.len(),
                            duplicate: false,
                            included: true,
                            worker: worker + 1,
                        },
                    ));
                }
                Ok(rows)
            }));
        }
        let mut all = vec![];
        for h in handles {
            all.extend(h.join().map_err(|_| "Inventory worker stopped")??)
        }
        Ok(all)
    })?;
    entries.sort_by_key(|v| v.0);
    let mut items: Vec<_> = entries.into_iter().map(|v| v.1).collect();
    let mut seen = BTreeSet::new();
    for a in &mut items {
        a.duplicate = !seen.insert(a.digest.clone());
        if a.duplicate {
            a.category = "Duplicates".into()
        }
    }
    let mut p = Plan {
        sources,
        preview: Preview {
            run: token(),
            items,
            plan_hash: String::new(),
            revision: 0,
            plan: Value::Null,
            total: 0,
        },
    };
    p.compile()?;
    Ok(p)
}
impl Plan {
    pub fn revise(&mut self, included: Vec<bool>) -> Result<()> {
        if included.len() != self.preview.items.len() || !included.contains(&true) {
            return Err("Keep at least one file.".into());
        }
        let mut seen = BTreeSet::new();
        for (v, selected) in self.preview.items.iter_mut().zip(included) {
            v.included = selected;
            v.duplicate = selected && !seen.insert(v.digest.clone());
            v.category = if v.duplicate {
                "Duplicates".into()
            } else {
                classify(&v.name)?.into()
            };
        }
        self.preview.revision += 1;
        self.compile()
    }
    fn compile(&mut self) -> Result<()> {
        let p = &mut self.preview;
        let mut nodes = vec![];
        let mut imports = vec![];

        p.total = 0;
        let mut steps = vec![];
        for (i, (source, f)) in p
            .items
            .iter()
            .enumerate()
            .filter(|(_, v)| v.included)
            .enumerate()
        {
            let target = format!("item_{i}");
            p.total += f.size;
            let args = hash(bytes(&(
                &self.sources[source],
                &f.name,
                &f.category,
                &f.digest,
            ))?);
            let action = |tool: &str| json!({"target":target,"tool":tool,"arguments_hash":args,"assertion":f.digest,"critical":false});
            let id = format!("import_{i}");
            imports.push(id.clone());
            nodes.push(json!({"id":id,"agent":"importer","needs":[],"actions":[action("copy"),action("readback")]}));

            steps.push(json!({"id":format!("organize_{i}"),"agent":"organizer","needs":["checkpoint"],"actions":[action("move"),action("readback")]}));
        }
        let expected = hash(bytes(&p.items)?);
        nodes.push(json!({"id":"checkpoint","agent":"reviewer","needs":imports,"actions":[{"tool":"snapshot","target":"workspace","arguments_hash":expected,"assertion":expected,"critical":false}]}));
        nodes.extend(steps);
        let expires = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_err(|_| "Clock unavailable")?
            .as_millis() as u64
            + 600000;
        p.plan = json!({"v":1,"run":p.run,"revision":p.revision,"goal_hash":hash(b"workspace.organize.copies.v1"),"grant":{"roots":["selected_inputs","workspace"],"domains":[],"apps":[],"tools":["copy","readback","snapshot","move"],"critical":["external_send","delete","login","payment"],"cost_micros":0,"bytes":p.total*2,"expires_utc_ms":expires},"nodes":nodes});
        p.plan_hash = hash(bytes(&p.plan)?);
        Ok(())
    }
}
fn tree(p: &Path) -> Result<String> {
    directory(p)?;
    let mut out = BTreeMap::new();
    for e in io(fs::read_dir(p))? {
        let file = io(e)?.path();
        let name = file
            .file_name()
            .ok_or("Invalid entry")?
            .to_str()
            .ok_or("Unknown entry")?
            .to_string();
        if io(fs::symlink_metadata(&file))?.is_dir() {
            directory(&file)?;
            out.insert(format!("{name}/"), "directory".into());
            for e in io(fs::read_dir(&file))? {
                let q = io(e)?.path();
                let child = q
                    .file_name()
                    .and_then(|v| v.to_str())
                    .ok_or("Unknown entry")?;
                out.insert(format!("{name}/{child}"), hash(read(&q)?));
            }
        } else {
            out.insert(name, hash(read(&file)?));
        }
        if out.len() > 64 {
            return Err("Unexpected workspace contents".into());
        }
    }
    Ok(hash(bytes(&out)?))
}
#[derive(Serialize, Clone)]
pub struct Outcome {
    pub run: String,
    pub state: String,
    pub baseline: String,
    pub current: String,
    pub anchor: Anchor,
    pub path: String,
    pub events: Vec<Body>,
}
pub struct Job {
    pub base: PathBuf,
    pub plan: Plan,
    chain: Chain,
    nonce_policy: String,
    pub baseline: String,
    pub current: String,
    pub state: String,
    pub moved: Vec<usize>,
    conflicted: bool,
    dirs: Vec<String>,
}
impl Job {
    pub fn start(base: &Path, plan: Plan, nonce: &str) -> Result<Self> {
        directory(base)?;
        let p = &plan.preview;
        if hash(bytes(&p.plan)?) != p.plan_hash
            || p.plan["grant"]["expires_utc_ms"]
                .as_u64()
                .unwrap_or_default()
                < std::time::SystemTime::now()
                    .duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| "Clock unavailable")?
                    .as_millis() as u64
        {
            return Err("Review expired. Choose your inputs again.".into());
        }
        let folder = base.join(&p.run);
        let key = identity(base)?;
        io(fs::create_dir(&folder))?;
        let chain = Chain::new(&folder.join("receipts.jsonl"), &p.run, nonce, key)?;
        create(&folder.join("plan.json"), &bytes(&p.plan)?)?;
        let policy = hash(bytes(
            &json!({"grant":p.plan["grant"],"decision":"approved","plan_hash":p.plan_hash}),
        )?);
        Ok(Self {
            base: folder,
            plan,
            chain,
            nonce_policy: policy,
            baseline: String::new(),
            current: String::new(),
            state: "preparing".into(),
            moved: vec![],
            conflicted: false,
            dirs: vec![],
        })
    }
    fn files(&self) -> PathBuf {
        self.base.join("Files")
    }
    fn record(&mut self, tool: &str, status: &str, pre: &str, post: &str) -> Result<()> {
        self.chain.record(
            &self.plan.preview.plan_hash,
            &self.nonce_policy,
            pre,
            post,
            tool,
            status,
            if self.baseline.is_empty() {
                "none"
            } else {
                "Snapshot"
            },
        )
    }
    fn effect(&mut self, name: &str, do_it: impl FnOnce() -> Result<()>) -> Result<()> {
        let pre = tree(&self.files())?;
        if pre != self.current {
            return Err("Workspace changed. Nothing further was moved.".into());
        }
        self.record(name, "prepared", &pre, &pre)?;
        if let Err(e) = do_it() {
            self.record(name, "failed", &pre, &pre)?;
            return Err(e);
        }
        self.current = tree(&self.files())?;
        self.record(name, "applied", &pre, &self.current.clone())
    }
    pub fn apply(&mut self, stop: &AtomicBool) -> Result<Outcome> {
        let dir = self.files();
        let snapshot = self.base.join("Snapshot");
        io(fs::create_dir(&dir))?;
        io(fs::create_dir(&snapshot))?;
        self.current = tree(&dir)?;
        let initial = self.current.clone();
        self.record("workspace.open", "observed", &initial, &initial)?;
        let items = self.plan.preview.items.clone();
        for (i, (source, f)) in items
            .iter()
            .enumerate()
            .filter(|(_, v)| v.included)
            .enumerate()
        {
            check(stop)?;
            let data = read(&self.plan.sources[source])?;
            if hash(&data) != f.digest {
                self.record("input.recheck", "blocked", &f.digest, &hash(data))?;
                return Err("A source changed. Review again.".into());
            }
            let dest = dir.join(&f.name);
            self.effect(&format!("import.{i}"), || create(&dest, &data))?;
            if hash(read(&dest)?) != f.digest {
                return Err("Import verification failed.".into());
            }
        }
        self.baseline = tree(&dir)?;
        self.record(
            "snapshot",
            "prepared",
            &self.baseline.clone(),
            &self.baseline.clone(),
        )?;
        for (i, f) in items.iter().filter(|v| v.included).enumerate() {
            check(stop)?;
            let data = read(&dir.join(&f.name))?;
            if hash(&data) != f.digest {
                return Err("Workspace changed before snapshot.".into());
            }
            let dst = snapshot.join(&f.name);
            create(&dst, &data)?;
            let digest = hash(read(&dst)?);
            if digest != f.digest {
                return Err("Snapshot readback failed.".into());
            }
            self.record(
                &format!("snapshot.copy.{i}"),
                "verified",
                &f.digest,
                &digest,
            )?;
        }
        if tree(&snapshot)? != self.baseline || self.current != self.baseline {
            return Err("Checkpoint mismatch.".into());
        }
        self.record(
            "snapshot",
            "verified",
            &self.baseline.clone(),
            &self.baseline.clone(),
        )?;
        create(
            &self.base.join("inventory.json"),
            &bytes(&self.plan.preview.items)?,
        )?;
        self.state = "partial".into();
        for (i, f) in items.iter().filter(|v| v.included).enumerate() {
            check(stop)?;
            let group = dir.join(&f.category);
            let target = group.join(&f.name);
            if !self.dirs.contains(&f.category) {
                self.effect(&format!("folder.{}", f.category), || {
                    io(fs::create_dir(&group))
                })?;
                self.dirs.push(f.category.clone());
            }
            let src = dir.join(&f.name);
            self.effect(&format!("organize.{i}"), || move_new(&src, &target))?;
            self.moved.push(i);
            if hash(read(&target)?) != f.digest {
                return Err("Readback failed. Preserve snapshot.".into());
            }
        }
        if tree(&dir)? != self.current {
            return Err("Unexpected change. Inspect the saved files.".into());
        }
        self.record(
            "workspace.verify",
            "verified",
            &self.current.clone(),
            &self.current.clone(),
        )?;
        self.state = "organized".into();
        self.outcome()
    }
    pub fn undo(&mut self) -> Result<Outcome> {
        if !matches!(self.state.as_str(), "organized" | "partial") {
            return Err("No reversible workspace in this session.".into());
        }
        let dir = self.files();
        let observed = tree(&dir)?;
        let saved = tree(&self.base.join("Snapshot"))?;
        if observed != self.current || saved != self.baseline {
            self.conflicted = true;
            if observed != self.current {
                self.record("rollback.check", "blocked", &observed, &observed)?;
            }
            if saved != self.baseline {
                self.record("rollback.snapshot.check", "blocked", &saved, &saved)?;
            }
            return Err("Files changed. Restore refused to preserve your edits.".into());
        }
        if self.conflicted {
            self.record("rollback.snapshot.recheck", "verified", &saved, &saved)?;
            self.record("rollback.recheck", "verified", &observed, &observed)?;
            self.conflicted = false;
        }
        while let Some(&i) = self.moved.last() {
            let f = self
                .plan
                .preview
                .items
                .iter()
                .filter(|f| f.included)
                .nth(i)
                .ok_or("Invalid recorded file index")?
                .clone();
            let target = dir.join(&f.name);
            let src = dir.join(&f.category).join(&f.name);
            self.effect(&format!("restore.{i}"), || move_new(&src, &target))?;
            self.moved.pop();
        }
        while let Some(name) = self.dirs.last().cloned() {
            self.effect(&format!("remove.empty.{name}"), || {
                io(fs::remove_dir(dir.join(&name)))
            })?;
            self.dirs.pop();
        }
        if tree(&dir)? != self.baseline {
            return Err("Restored tree differs from the snapshot.".into());
        }
        self.record(
            "rollback.verify",
            "restored",
            &self.current.clone(),
            &self.baseline.clone(),
        )?;
        self.state = "restored".into();
        self.outcome()
    }
    pub fn outcome(&self) -> Result<Outcome> {
        let a = self.chain.anchor.clone();
        let events = verify(&io(fs::read(self.base.join("receipts.jsonl")))?, &a)?;
        let pin = self.base.join(format!("anchor-{}.json", a.count));
        if !pin.exists() {
            create(&pin, &bytes(&a)?)?
        }
        Ok(Outcome {
            run: a.run.clone(),
            state: self.state.clone(),
            baseline: self.baseline.clone(),
            current: self.current.clone(),
            anchor: a,
            path: self.files().display().to_string(),
            events,
        })
    }
}
