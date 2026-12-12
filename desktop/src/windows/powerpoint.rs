// SPDX-License-Identifier: MIT
//! Render only the last verified research deck in a dedicated PowerPoint
//! process, read-only. There is deliberately no path or URL parameter.
use super::{executable, focus, office};
use crate::{
    audit::{directory, token},
    dispatch::read_output,
    permissions,
    proof::*,
    research_export::{powerpoint_source, Done},
    root, work, Session,
};
use base64::{engine::general_purpose::STANDARD, Engine};
use serde::Serialize;
use std::{
    collections::HashSet,
    fs,
    path::Path,
    process::Command,
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};
use tauri::Emitter;

const INVALID: &str = "PowerPoint could not verify every slide. Inspect any incomplete outputs.";
const CHANGED: &str = "Choose the latest verified research export. No other deck can be used.";
const STOP: &str = "PowerPoint rendering stopped. Check for any open dialogs or partial images.";
const LIMIT: usize = 8 * 1024 * 1024;
const SIZE: [u32; 2] = [1600, 900];
const POLICY: &str =
    "research.powerpoint.v1/verified-local-deck/read-only/hidden/macro-disabled/no-repair/png-only";

#[derive(Clone, Serialize)]
struct Picture {
    name: String,
    hash: String,
    bytes: usize,
}
#[derive(Clone, Serialize)]
pub struct Report {
    anchor: Anchor,
    folder: String,
    source_run: String,
    source_hash: String,
    width: u32,
    height: u32,
    files: Vec<Picture>,
}

/// Only successful renders from the current conversation are addressable.
/// Pins contain the original reviewed brief and hashes, never cached images.
#[derive(Default)]
pub(crate) struct History(std::collections::VecDeque<(Done, Report)>);

impl History {
    fn remember(&mut self, source: Done, report: Report) {
        if self.0.len() >= 16 {
            self.0.pop_front();
        }
        self.0.push_back((source, report));
    }
    fn get(&self, run: &str) -> Result<&(Done, Report)> {
        self.0
            .iter()
            .find(|(_, r)| r.anchor.run == run)
            .ok_or_else(|| "These slides are no longer pinned in this conversation.".into())
    }
}

#[derive(Serialize)]
pub struct Slide {
    anchor: Anchor,
    source_run: String,
    source_hash: String,
    slide: usize,
    total: usize,
    width: u32,
    height: u32,
    file: Picture,
    image: String,
}
#[derive(Clone, Serialize)]
struct Step<'a> {
    source_run: &'a str,
    stage: &'static str,
    slide: usize,
    total: usize,
}

fn check(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(INVALID.into())
    }
}
fn running(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(STOP.into())
    } else {
        Ok(())
    }
}
fn failure(code: Option<i32>) -> String {
    match code{
        Some(5)=>STOP,
        Some(10)=>"PowerPoint became visible or another window appeared. Inspect the application before retrying.",
        Some(12)=>"PowerPoint must be closed before starting. No existing session is authorized.",
        Some(13)=>"Could not validate the signature and machine registration of desktop PowerPoint 16.",
        Some(15)=>"PowerPoint timed out. Inspect any open application and incomplete output.",
        _=>INVALID
    }.into()
}

// 8-bit indexed PowerPoint exports can have fewer than 256 entries. Some
// decoders fill out-of-range palette indices with black. Check the original
// scanlines before passing the exact same bytes to the normal image decoder.
fn indexed_samples(compressed: &[u8], entries: usize) -> Result<()> {
    check((1..=256).contains(&entries))?;
    let width = SIZE[0] as usize;
    let size = (width + 1) * SIZE[1] as usize;
    let mut inflated = vec![0; size + 1];
    let mut decoder = flate2::Decompress::new(true);
    let status = decoder
        .decompress(compressed, &mut inflated, flate2::FlushDecompress::Finish)
        .map_err(|_| INVALID)?;
    check(
        status == flate2::Status::StreamEnd
            && decoder.total_in() == compressed.len() as u64
            && decoder.total_out() == size as u64,
    )?;
    let mut previous = vec![0u8; width];
    for row in inflated[..size].chunks_exact(width + 1) {
        let (mut left, mut upper_left) = (0u8, 0u8);
        for (&sample, above) in row[1..].iter().zip(&mut previous) {
            let prediction = match row[0] {
                0 => 0,
                1 => left,
                2 => *above,
                3 => ((left as u16 + *above as u16) / 2) as u8,
                4 => {
                    let a = *above as i16 - upper_left as i16;
                    let b = left as i16 - upper_left as i16;
                    let c = (a + b).abs();
                    if a.abs() <= b.abs() && a.abs() <= c {
                        left
                    } else if b.abs() <= c {
                        *above
                    } else {
                        upper_left
                    }
                }
                _ => return Err(INVALID.into()),
            };
            left = sample.wrapping_add(prediction);
            check((left as usize) < entries)?;
            upper_left = *above;
            *above = left;
        }
    }
    Ok(())
}

fn image_check(raw: &[u8]) -> Result<()> {
    check(raw.len() <= LIMIT && raw.len() >= 45 && raw.starts_with(b"\x89PNG\r\n\x1a\n"))?;
    let mut data = &raw[8..];
    let mut first = true;
    let mut pixels = false;
    let mut indexed = false;
    let mut seen = HashSet::new();
    let mut palette = 0;
    let mut compressed = Vec::new();
    loop {
        check(data.len() >= 12)?;
        let count = u32::from_be_bytes(data[..4].try_into().map_err(|_| INVALID)?) as usize;
        check(count <= data.len() - 12)?;
        let tag = &data[4..8];
        let content = &data[8..8 + count];
        check(crc32fast::hash(&data[4..8 + count]).to_be_bytes() == data[8 + count..12 + count])?;
        data = &data[12 + count..];
        if first {
            check(
                tag == b"IHDR"
                    && count == 13
                    && content[..4] == SIZE[0].to_be_bytes()
                    && content[4..8] == SIZE[1].to_be_bytes()
                    && content[8] == 8
                    && matches!(content[9], 2 | 3 | 6)
                    && content[10..] == [0, 0, 0],
            )?;
            indexed = content[9] == 3;
            first = false;
        } else if tag == b"IDAT" {
            if indexed {
                check(palette != 0)?;
                compressed.extend_from_slice(content);
            }
            pixels = true;
        } else if tag == b"IEND" {
            check(count == 0 && pixels && data.is_empty())?;
            break;
        } else if tag == b"PLTE" {
            check(
                indexed && !pixels && palette == 0 && (3..=768).contains(&count) && count % 3 == 0,
            )?;
            palette = count / 3;
        } else {
            check(
                !pixels
                    && seen.insert(tag)
                    && match tag {
                        b"sRGB" => palette == 0 && count == 1 && content[0] <= 3,
                        b"pHYs" => count == 9 && content[8] <= 1,
                        b"gAMA" => palette == 0 && count == 4 && content != [0; 4],
                        b"cHRM" => palette == 0 && count == 32,
                        b"bKGD" if indexed => count == 1 && (content[0] as usize) < palette,
                        b"bKGD" => count == 6 && content.iter().step_by(2).all(|&v| v == 0),
                        _ => false,
                    },
            )?;
        }
    }
    if indexed {
        indexed_samples(&compressed, palette)?;
    }
    let rgb = image::load_from_memory_with_format(raw, image::ImageFormat::Png)
        .map_err(|_| INVALID)?
        .into_rgba8();
    let initial = *rgb.get_pixel(0, 0);
    check(
        rgb.pixels()
            .filter(|p| p[3] > 0 && **p != initial)
            .take(128)
            .count()
            == 128,
    )
}

fn picture(dir: &Path, slide: usize, expected: &str) -> Result<Picture> {
    let name = format!("Slide-{slide:02}.png");
    let raw = read_output(&dir.join(&name), LIMIT)?;
    let actual = hash(&raw);
    check(actual == expected)?;
    image_check(&raw)?;
    Ok(Picture {
        name,
        hash: actual,
        bytes: raw.len(),
    })
}

struct Log {
    chain: Chain,
    policy: String,
    plan: String,
    current: String,
}
impl Log {
    fn event(&mut self, tool: &str, status: &str, post: String) -> Result<()> {
        self.chain.record(
            &self.plan,
            &self.policy,
            &self.current,
            &post,
            tool,
            status,
            "none",
        )?;
        self.current = post;
        Ok(())
    }
    fn finish(self, dir: &Path) -> Result<Anchor> {
        let anchor = self.chain.anchor.clone();
        drop(self.chain);
        let records = verify(
            &read_output(&dir.join("receipts.jsonl"), 128 * 1024)?,
            &anchor,
        )?;
        check(
            hash(read_output(&dir.join("plan.json"), 16384)?) == self.plan
                && records
                    .last()
                    .is_some_and(|r| r.post_state_hash == self.current),
        )?;
        create(&dir.join("anchor.json"), &bytes(&anchor)?)?;
        check(read_output(&dir.join("anchor.json"), 4096)? == bytes(&anchor)?)?;
        Ok(anchor)
    }
}

#[derive(Default)]
struct Progress {
    open: bool,
    closed: bool,
    files: Vec<Picture>,
}
impl Progress {
    fn receive(
        &mut self,
        line: &str,
        dir: &Path,
        digest: &str,
        count: usize,
    ) -> Result<(&'static str, usize, String)> {
        let fields: Vec<_> = line.split('|').collect();
        let ["powerpoint", stage, n, proof] = fields.as_slice() else {
            return Err(INVALID.into());
        };
        check(!self.closed)?;
        match *stage {
            "open" if !self.open && *n == count.to_string() && *proof == digest => {
                self.open = true;
                Ok(("opened", 0, digest.to_owned()))
            }
            "slide" if self.open && self.files.len() < count => {
                let index = self.files.len() + 1;
                check(*n == index.to_string() && !self.files.iter().any(|f| f.hash == *proof))?;
                let file = picture(dir, index, proof)?;
                self.files.push(file);
                Ok(("rendered", index, (*proof).to_owned()))
            }
            "closed"
                if self.open
                    && self.files.len() == count
                    && *n == count.to_string()
                    && *proof == digest =>
            {
                self.closed = true;
                Ok(("closed", 0, digest.to_owned()))
            }
            _ => Err(INVALID.into()),
        }
    }
}

fn manifest(id: &str, source: &Anchor, digest: &str, total: usize) -> Result<(Vec<u8>, String)> {
    let policy = hash(bytes(&(POLICY, option_env!("SWARM_HOST_SHA256")))?);
    let manifest = bytes(&(
        "research.powerpoint.v1",
        id,
        source,
        digest,
        total,
        SIZE,
        &policy,
    ))?;
    Ok((manifest, policy))
}

fn export(
    base: &Path,
    done: &Done,
    run: &str,
    stop: &AtomicBool,
    approve: impl FnOnce(&focus::Lease, &str) -> Result<()>,
    emit: impl Fn(Step<'_>),
) -> Result<Report> {
    running(stop)?;
    let (source, digest, total) = powerpoint_source(base, done, run)?;
    let id = token();
    let folder = format!("slides-{id}");
    let dir = base.join(&folder);
    if dir.as_os_str().to_string_lossy().encode_utf16().count() > 188 {
        return Err("Choose a shorter local workspace for PowerPoint.".into());
    }
    let (manifest, policy) = manifest(&id, &source, &digest, total)?;
    let plan = hash(&manifest);
    let lease = focus::acquire(stop)?;
    let detail=format!("Render {total} slides from the latest signed Briefing.pptx as 1600 × 900 PNG files in a new local folder?\n\nSource SHA-256\n{digest}\n\nExport folder   {folder}\n\nDesktop PowerPoint must be closed. SwarmOS requests a new hidden, read-only session and checks the saved images. No original edits, presentation mode or uploads requested. PowerPoint may still show prompts or use its own services. Esc stops the operation. Review any partial files after interruption.\n\nAllow this once?");
    approve(&lease, &detail)?;
    running(stop)?;
    let recheck = || -> Result<()> {
        let (s, d, n) = powerpoint_source(base, done, run)?;
        check(bytes(&s)? == bytes(&source)? && digest == d && total == n)
    };
    recheck()?;
    let key = identity(base)?;
    check(key.public_key() == source.public_key && id != source.run && (1..=20).contains(&total))?;
    let mut cmd = Command::new(executable()?);
    cmd.arg("powerpoint").current_dir(&dir);
    fs::create_dir(&dir).map_err(|_| INVALID)?;
    directory(&dir)?;
    create(&dir.join("plan.json"), &manifest)?;
    let mut log = Log {
        chain: Chain::new(&dir.join("receipts.jsonl"), &id, &hash(token()), key)?,
        policy,
        plan: plan.clone(),
        current: source.final_hash.clone(),
    };
    log.event("powerpoint.review", "prepared", plan)?;
    let mut progress = Progress::default();
    let operation = (|| -> Result<()> {
        check(read_output(&dir.join("plan.json"), 16384)? == manifest)?;
        let input = format!("{run}\n{digest}\n").into_bytes();
        office::supervise(
            cmd,
            input,
            stop,
            Duration::from_secs(81),
            failure,
            |line, _| {
                running(stop)?;
                let (stage, slide, d) = progress.receive(line, &dir, &digest, total)?;
                let (tool, status) = if slide == 0 {
                    (format!("powerpoint.{stage}"), "observed")
                } else {
                    (format!("powerpoint.slide.{slide}"), "verified")
                };
                log.event(&tool, status, d)?;
                emit(Step {
                    source_run: run,
                    stage,
                    slide,
                    total,
                });
                Ok(None)
            },
        )?;
        running(stop)?;
        check(progress.closed && progress.files.len() == total)?;
        recheck()?;
        for (i, file) in progress.files.iter().enumerate() {
            running(stop)?;
            check(bytes(&picture(&dir, i + 1, &file.hash)?)? == bytes(file)?)?;
        }
        let expected: HashSet<_> = progress
            .files
            .iter()
            .map(|f| f.name.as_str())
            .chain(["plan.json", "receipts.jsonl"])
            .collect();
        for item in fs::read_dir(&dir).map_err(|_| INVALID)? {
            let name = item.map_err(|_| INVALID)?.file_name();
            check(expected.contains(name.to_str().ok_or(INVALID)?))?;
        }
        let files = bytes(&progress.files)?;
        create(&dir.join("files.json"), &files)?;
        check(read_output(&dir.join("files.json"), 16384)? == files)?;
        running(stop)?;
        log.event("powerpoint.finish", "verified", hash(&files))
    })();
    if operation.is_err() {
        log.event("powerpoint.stop", "failed", log.current.clone())?;
    }
    let anchor = log.finish(&dir)?;
    operation?;
    check(anchor.count == total + 4)?;
    running(stop)?;
    Ok(Report {
        anchor,
        folder,
        source_run: source.run,
        source_hash: digest,
        width: SIZE[0],
        height: SIZE[1],
        files: progress.files,
    })
}

#[tauri::command]
pub async fn powerpoint_export(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    run: String,
) -> Result<Report> {
    work(state, move |t, stop| {
        let base = root(&app)?;
        let done = t.powerpoint.as_ref().ok_or(CHANGED)?;
        let result = export(
            &base,
            done,
            &run,
            stop,
            |lease, detail| {
                permissions::approve_leased(
                    lease,
                    &app,
                    "Render with Microsoft PowerPoint?",
                    detail,
                    stop,
                )
            },
            |event| {
                let _ = app.emit("powerpoint-step", event);
            },
        )?;
        t.chat
            .exports
            .insert(result.folder.clone(), base.join(&result.folder));
        t.slide_history
            .remember(t.powerpoint.take().ok_or(CHANGED)?, result.clone());
        Ok(result)
    })
    .await
}

/// A caller receives one verified PNG. No path or user-supplied file name
/// enters this command and it cannot start another rendering session.
fn inspect(
    base: &Path,
    source: &Anchor,
    report: &Report,
    slide: usize,
    stop: &AtomicBool,
) -> Result<Slide> {
    running(stop)?;
    let id = &report.anchor.run;
    let total = report.files.len();
    check(
        id.len() == 32
            && id.bytes().all(|b| b.is_ascii_hexdigit())
            && report.folder == format!("slides-{id}")
            && (1..=20).contains(&total)
            && (1..=total).contains(&slide)
            && [report.width, report.height] == SIZE
            && source.run == report.source_run
            && source.run != *id
            && source.public_key == report.anchor.public_key
            && report.anchor.count == total + 4,
    )?;
    let dir = base.join(&report.folder);
    directory(&dir)?;
    let (data, policy) = manifest(id, source, &report.source_hash, total)?;
    let plan = hash(&data);
    let files = bytes(&report.files)?;
    check(
        read_output(&dir.join("plan.json"), 16384)? == data
            && read_output(&dir.join("files.json"), 16384)? == files
            && read_output(&dir.join("anchor.json"), 4096)? == bytes(&report.anchor)?,
    )?;
    let records = verify(
        &read_output(&dir.join("receipts.jsonl"), 128 * 1024)?,
        &report.anchor,
    )?;
    let mut expected = vec![
        ("powerpoint.review".into(), "prepared", plan.clone()),
        (
            "powerpoint.opened".into(),
            "observed",
            report.source_hash.clone(),
        ),
    ];
    for (i, item) in report.files.iter().enumerate() {
        check(item.name == format!("Slide-{:02}.png", i + 1) && (1..=LIMIT).contains(&item.bytes))?;
        expected.push((
            format!("powerpoint.slide.{}", i + 1),
            "verified",
            item.hash.clone(),
        ));
    }
    expected.push((
        "powerpoint.closed".into(),
        "observed",
        report.source_hash.clone(),
    ));
    expected.push(("powerpoint.finish".into(), "verified", hash(files)));
    check(records.len() == expected.len())?;
    let mut previous = source.final_hash.clone();
    for (record, (tool, status, next)) in records.iter().zip(expected) {
        check(
            record.policy_proof == policy
                && record.plan_hash == plan
                && record.tool_invocations == [tool]
                && record.status == status
                && record.rollback_pointer == "none"
                && record.pre_state_hash == previous
                && record.post_state_hash == next,
        )?;
        previous = next;
    }
    running(stop)?;
    let file = &report.files[slide - 1];
    let raw = read_output(&dir.join(&file.name), LIMIT)?;
    check(raw.len() == file.bytes && hash(&raw) == file.hash)?;
    image_check(&raw)?;
    running(stop)?;
    Ok(Slide {
        anchor: report.anchor.clone(),
        source_run: source.run.clone(),
        source_hash: report.source_hash.clone(),
        slide,
        total,
        width: SIZE[0],
        height: SIZE[1],
        file: file.clone(),
        image: STANDARD.encode(raw),
    })
}

#[tauri::command]
pub async fn powerpoint_slide(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    run: String,
    slide: usize,
) -> Result<Slide> {
    work(state, move |t, stop| {
        let (done, report) = t.slide_history.get(&run)?;
        check((1..=report.files.len()).contains(&slide))?;
        running(stop)?;
        let base = root(&app)?;
        let (source, digest, total) = powerpoint_source(&base, done, &report.source_run)?;
        check(digest == report.source_hash && total == report.files.len())?;
        inspect(&base, &source, report, slide, stop)
    })
    .await
}
#[cfg(test)]
mod tests;
