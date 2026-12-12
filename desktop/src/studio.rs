// SPDX-License-Identifier: MIT
//! A local, typed, two-phase project. No imported code runs and there is no
//! printer, mail transport, network or pre-existing workspace capability.
use crate::{
    audit::{directory, token},
    fabrication::{build, Tray},
    proof::*,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::Read,
    os::windows::fs::MetadataExt,
    path::{Path, PathBuf},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
};

mod review;
#[cfg(test)]
mod tests;
pub use review::inspect;

#[derive(Clone, Serialize, Deserialize, Debug)]
#[serde(deny_unknown_fields)]
pub struct Request {
    pub title: String,
    pub width: u16,
    pub depth: u16,
    pub height: u16,
    pub recipient: String,
}
#[derive(Serialize, Clone)]
pub struct Draft {
    pub subject: String,
    pub body: String,
    pub recipient: String,
}
#[derive(Serialize, Clone)]
pub struct Code {
    pub path: &'static str,
    pub text: String,
    pub tests: &'static str,
}
#[derive(Serialize, Clone)]
pub struct Preview {
    pub plan_hash: String,
    pub folder: String,
    pub vertices: Vec<[f64; 3]>,
    pub triangles: Vec<[u32; 3]>,
    pub volume_mm3: f64,
    pub draft: Draft,
    pub code: Code,
    pub files: Vec<&'static str>,
}
#[derive(Serialize)]
pub struct Done {
    pub folder: String,
    pub message: String,
    pub anchor: Anchor,
    pub files: Vec<&'static str>,
}
#[derive(Serialize, Clone)]
pub struct Step {
    pub slot: usize,
    pub stage: &'static str,
    pub message: &'static str,
}
#[derive(Clone)]
pub struct Plan {
    id: String,
    dir: PathBuf,
    request: Request,
    manifest: Vec<u8>,
    digests: Vec<String>,
    pub preview: Preview,
}
pub struct Project {
    pub plan: Plan,
    pub anchor: Anchor,
}

/// Only publish the exact app-generated planner and its two adjacent assets.
/// Rebuild the JS prefix from typed request fields, never from edited files.
pub(crate) fn browser_source(base:&Path, project:&Project) -> Result<(Vec<u8>,Vec<u8>,Vec<u8>,u16,u16)> {
    let p=&project.plan;
    let anchor=&project.anchor;
    let invalid="The signed Studio project has changed.";
    if p.id!=anchor.run || p.dir!=base.join(format!("studio-{}",p.id)) || hash(&p.manifest)!=p.preview.plan_hash {
        return Err(invalid.into());
    }
    directory(&p.dir)?;
    let rows=verify(&path_read(&p.dir.join("receipts.jsonl"),256*1024)?,anchor)?;
    if path_read(&p.dir.join("anchor.json"),4096)?!=bytes(anchor)?
        || path_read(&p.dir.join("plan.json"),8192)?!=p.manifest
        || rows.iter().any(|row| row.plan_hash!=p.preview.plan_hash || row.policy_proof!=hash(POLICY))
        || !rows.last().is_some_and(|row|row.tool_invocations==["studio.complete"] && row.status=="verified") {
        return Err(invalid.into());
    }
    p.request.validate()?;
    let app=p.request.code(build(&p.request.tray())?.radius_mm)?.text.into_bytes();
    if p.read(2)?!=app || p.read(3)?!=INDEX.as_bytes() || p.read(4)?!=CSS.as_bytes() {
        return Err(invalid.into());
    }
    Ok((INDEX.as_bytes().to_vec(),CSS.as_bytes().to_vec(),app,p.request.width,p.request.depth))
}

const PATHS: [&str; 6] = [
    "Organizer.3mf",
    "Handoff.eml",
    "code/app.js",
    "code/index.html",
    "code/style.css",
    "code/app.test.cjs",
];
const NAMES: [&str; 3] = ["geometry", "draft", "code"];
const INDEX: &str = include_str!("../studio/index.html");
const CSS: &str = include_str!("../studio/style.css");
const JS: &str = include_str!("../studio/app.js");
const TESTS: &str = include_str!("../studio/app.test.cjs");
const POLICY: &str = "studio.local.v1/create-new-only/no-send/no-print/no-eval";
const WORK: [&str; 3] = [
    "Building and measuring the tray…",
    "Preparing the unsent draft…",
    "Writing the batch planner and tests…",
];
const VERIFIED: [&str; 3] = [
    "3MF bytes match the approved geometry.",
    "Draft saved locally. No message sent.",
    "Source and test files match the plan.",
];

fn safe_title(s: &str) -> bool {
    !s.is_empty() && s==s.trim() && s.chars().count()<=72 && !s.chars().any(|c| c.is_control() ||
         matches!(c,'\u{2028}'..='\u{202e}'|'\u{2066}'..='\u{2069}'|'\u{200b}'..='\u{200f}'|'\u{feff}'))
}
fn recipient(s: &str) -> bool {
    if s.is_empty() {
        return true;
    }
    let Some((name, domain)) = s.split_once('@') else {
        return false;
    };
    s.len() <= 254
        && (1..=64).contains(&name.len())
        && !name.starts_with('.')
        && !name.ends_with('.')
        && !name.contains("..")
        && name
            .bytes()
            .all(|v| v.is_ascii_alphanumeric() || b"._+-".contains(&v))
        && domain.contains('.')
        && domain.split('.').all(|part| {
            (1..=63).contains(&part.len())
                && !part.starts_with('-')
                && !part.ends_with('-')
                && part.bytes().all(|v| v.is_ascii_alphanumeric() || v == b'-')
        })
}
impl Request {
    fn validate(&self) -> Result<()> {
        if !safe_title(&self.title) {
            return Err("Use a single-line title of 1 to 72 characters.".into());
        }
        if !recipient(&self.recipient) {
            return Err("Enter one email address or leave the recipient blank.".into());
        }
        if !(20..=300).contains(&self.width)
            || !(20..=300).contains(&self.depth)
            || !(4..=180).contains(&self.height)
        {
            return Err("Check the tray dimensions in millimeters.".into());
        }
        Ok(())
    }
    fn tray(&self) -> Tray {
        Tray {
            length_mm: self.width.into(),
            width_mm: self.depth.into(),
            height_mm: self.height.into(),
            floor_mm: 2.,
            wall_mm: 2.,
        }
    }
    fn draft(&self) -> Draft {
        Draft{recipient:self.recipient.clone(),subject:format!("Design review · {}",self.title),
            body:format!("Hi,\n\nCould you review the {} organizer? Its outside dimensions are {} × {} × {} mm, with 2 mm walls and a 2 mm floor.\n\nPlease check the fit, clearances and corner radius in the 3MF file before we decide on a first print. The local batch planner compares two layouts on a rectangular build plate.\n\nLet me know what you would change.\n\nThanks", self.title,self.width,self.depth,self.height)}
    }
    fn code(&self, radius: f64) -> Result<Code> {
        let settings=serde_json::to_string(&serde_json::json!({"title":self.title,"width":self.width,"depth":self.depth,"height":self.height,"radius":radius})).map_err(|e|e.to_string())?;
        // Data is encoded as JSON in a separate script. Never interpolate the
        // title into markup, a file path, a command or an email header.
        Ok(Code {
            path: PATHS[2],
            text: format!(
                "const tray = Object.freeze({settings})\n{}",
                JS.replace("\r\n", "\n")
            ),
            tests: TESTS,
        })
    }
}
fn subject(value: &str) -> String {
    let mut words = vec![];
    let mut chunk = String::new();
    for c in value.chars() {
        if chunk.len() + c.len_utf8() > 42 {
            words.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(&chunk)));
            chunk.clear()
        }
        chunk.push(c)
    }
    words.push(format!("=?UTF-8?B?{}?=", STANDARD.encode(chunk)));
    words.join("\r\n ")
}
impl Draft {
    fn encode(&self) -> Result<Vec<u8>> {
        if !recipient(&self.recipient)
            || self.body.trim().is_empty()
            || self.body.len() > 64000
            || self
                .body
                .chars()
                .any(|c| c.is_control() && !matches!(c, '\n' | '\t'))
        {
            return Err("Invalid email draft.".into());
        }
        let mut headers = "X-Unsent: 1\r\n".to_string();
        if !self.recipient.is_empty() {
            headers.push_str(&format!("To: {}\r\n", self.recipient));
        }
        headers.push_str(&format!("Subject: {}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n",subject(&self.subject)));
        let mut out = headers.into_bytes();
        for line in STANDARD
            .encode(self.body.replace('\n', "\r\n"))
            .as_bytes()
            .chunks(76)
        {
            out.extend_from_slice(line);
            out.extend_from_slice(b"\r\n");
        }
        Ok(out)
    }
}

fn payloads(model: &[u8], mail: &[u8], code: &Code) -> [String; 6] {
    [
        hash(model),
        hash(mail),
        hash(&code.text),
        hash(INDEX),
        hash(CSS),
        hash(code.tests),
    ]
}

pub fn prepare(base: &Path, request: Request) -> Result<Plan> {
    directory(base)?;
    request.validate()?;
    let model = build(&request.tray())?;
    let id = token();
    let dir = base.join(format!("studio-{id}"));
    let draft = request.draft();
    let code = request.code(model.radius_mm)?;
    let digests = payloads(&model.bytes, &draft.encode()?, &code).to_vec();
    let manifest = bytes(&(
        "swarmos.studio.v1",
        &id,
        hash(bytes(&request)?),
        POLICY,
        PATHS,
        &digests,
    ))?;
    let preview = Preview {
        plan_hash: hash(&manifest),
        folder: dir.to_string_lossy().into_owned(),
        volume_mm3: model.volume_mm3,
        vertices: model.vertices,
        triangles: model.triangles,
        draft,
        code,
        files: PATHS.to_vec(),
    };
    Ok(Plan {
        id,
        dir,
        request,
        manifest,
        digests,
        preview,
    })
}
fn path_read(path: &Path, limit: usize) -> Result<Vec<u8>> {
    directory(path.parent().ok_or("Missing folder")?)?;
    let meta = fs::symlink_metadata(path).map_err(|_| "Project file is unavailable.")?;
    if !meta.is_file() || meta.file_attributes() & 0x541400 != 0 || meta.len() > limit as u64 {
        return Err("Unsafe or oversized project file.".into());
    }
    let mut data = Vec::new();
    fs::File::open(path)
        .and_then(|f| f.take(limit as u64 + 1).read_to_end(&mut data))
        .map_err(|_| "Cannot read a project file.")?;
    if data.len() > limit {
        return Err("Project file changed size.".into());
    }
    Ok(data)
}
impl Plan {
    fn read(&self, i: usize) -> Result<Vec<u8>> {
        let data = path_read(&self.dir.join(PATHS[i]), 128 * 1024)?;
        if hash(&data) != self.digests[i] {
            return Err(format!(
                "{} changed. Review the saved project before continuing.",
                PATHS[i]
            ));
        }
        Ok(data)
    }
    fn materialize(&self, slot: usize, stop: &AtomicBool) -> Result<Vec<usize>> {
        let emit_file = |i: usize, body: &[u8]| -> Result<()> {
            if stop.load(Ordering::SeqCst) {
                return Err("Project stopped.".into());
            }
            if hash(body) != self.digests[i] {
                return Err("Generated content differs from the approved plan.".into());
            }
            let path = self.dir.join(PATHS[i]);
            directory(path.parent().ok_or("Missing project folder")?)?;
            create(&path, body)?;
            if self.read(i)? != body {
                return Err("Saved bytes differ from the plan.".into());
            }
            Ok(())
        };
        match slot {
            0 => {
                let model = build(&self.request.tray())?;
                if model.vertices != self.preview.vertices
                    || model.triangles != self.preview.triangles
                {
                    return Err("Preview differs from model.".into());
                }
                emit_file(0, &model.bytes)?;
                Ok(vec![0])
            }
            1 => {
                emit_file(1, &self.request.draft().encode()?)?;
                Ok(vec![1])
            }
            2 => {
                for (i, body) in [
                    self.preview.code.text.as_str(),
                    INDEX,
                    CSS,
                    self.preview.code.tests,
                ]
                .iter()
                .enumerate()
                {
                    emit_file(2 + i, body.as_bytes())?;
                }
                Ok(vec![2, 3, 4, 5])
            }
            _ => Err("Invalid project operation.".into()),
        }
    }
}

pub fn run(
    base: &Path,
    plan: Plan,
    approval: &str,
    stop: &AtomicBool,
    emit: impl Fn(Step),
) -> Result<(Done, Project)> {
    directory(base)?;
    if approval != plan.preview.plan_hash
        || hash(&plan.manifest) != approval
        || plan.dir != base.join(format!("studio-{}", plan.id))
        || stop.load(Ordering::SeqCst)
    {
        return Err("Project changed or cancelled. Preview the project again.".into());
    }
    let key = identity(base)?;
    fs::create_dir(&plan.dir).map_err(|_| "Cannot create the new project folder.")?;
    directory(&plan.dir)?;
    fs::create_dir(plan.dir.join("code")).map_err(|_| "Cannot create a folder for the code.")?;
    create(&plan.dir.join("plan.json"), &plan.manifest)?;
    let mut chain = Chain::new(
        &plan.dir.join("receipts.jsonl"),
        &plan.id,
        &hash(rand::random::<[u8; 32]>()),
        key,
    )?;
    let policy = hash(POLICY);
    let mut state = approval.to_string();
    for slot in 0..3 {
        let op = format!("studio.{}.prepare", NAMES[slot]);
        chain.record(approval, &policy, &state, &state, &op, "prepared", "none")?;
    }
    let completed = thread::scope(|scope| -> Result<()> {
        let (tx, rx) = mpsc::channel();
        let mut failed = None;
        for slot in 0..3 {
            let tx = tx.clone();
            let plan = &plan;
            emit(Step {
                slot,
                stage: "working",
                message: WORK[slot],
            });
            scope.spawn(move || {
                let result = std::panic::catch_unwind(|| plan.materialize(slot, stop))
                    .unwrap_or_else(|_| Err("Project worker interrupted.".into()));
                let _ = tx.send((slot, result));
            });
        }
        drop(tx);
        for (slot, result) in rx {
            match result {
                Ok(indices) => {
                    for i in indices {
                        let op = format!("studio.{}.{}", NAMES[slot], PATHS[i]);
                        chain.record(
                            approval,
                            &policy,
                            &state,
                            &plan.digests[i],
                            &op,
                            "verified",
                            "none",
                        )?;
                        state = plan.digests[i].clone();
                    }
                    emit(Step {
                        slot,
                        stage: "verified",
                        message: VERIFIED[slot],
                    });
                }
                Err(e) => {
                    stop.store(true, Ordering::SeqCst);
                    chain.record(
                        approval,
                        &policy,
                        &state,
                        &state,
                        &format!("studio.{}.stop", NAMES[slot]),
                        "failed",
                        "none",
                    )?;
                    emit(Step {
                        slot,
                        stage: "failed",
                        message: "Project stopped. Check the output folder.",
                    });
                    failed.get_or_insert(e);
                }
            }
        }
        if let Some(reason) = failed {
            return Err(reason);
        }
        for i in 0..PATHS.len() {
            plan.read(i)?;
        }
        Ok(())
    });
    let complete = completed.is_ok() && !stop.load(Ordering::SeqCst);
    chain.record(
        approval,
        &policy,
        &state,
        &state,
        if complete {
            "studio.complete"
        } else {
            "studio.partial"
        },
        if complete { "verified" } else { "failed" },
        "none",
    )?;
    let anchor = chain.anchor.clone();
    let proof = path_read(&plan.dir.join("receipts.jsonl"), 256 * 1024)?;
    verify(&proof, &anchor)?;
    create(&plan.dir.join("anchor.json"), &bytes(&anchor)?)?;
    if !complete {
        return Err(format!(
            "{} Check the files already created in {}.",
            completed.err().unwrap_or_else(|| "Project stopped.".into()),
            plan.preview.folder
        ));
    }
    let done = Done {
        anchor: anchor.clone(),
        files: PATHS.to_vec(),
        folder: plan.preview.folder.clone(),
        message: "6 files verified · Draft unsent · No print job".to_string(),
    };
    Ok((done, Project { plan, anchor }))
}
