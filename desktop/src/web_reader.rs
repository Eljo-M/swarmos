// SPDX-License-Identifier: MIT
//! Explicitly approved public text retrieval. This is not a browser. Each
//! address is user supplied. Page data never controls a second request.
mod broker;
mod guest;

use crate::{
    audit::{directory, token},
    dispatch::read_output,
    permissions,
    proof::*,
    root,
    seats::Guest,
    work, Session,
};
use reqwest::Url;
use serde::{Deserialize, Serialize};
use std::{
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread,
};
use tauri::Emitter;

const LIMIT: usize = 1024 * 1024;
const STOPPED: &str = "Stopped. Already issued requests may have reached their sites.";
#[derive(Debug, Clone, Copy)]
enum Error {
    Blocked,
    Failed,
    Stopped,
}
#[derive(Clone, Copy)]
enum Kind {
    Html,
    Plain,
}
struct Raw {
    kind: Kind,
    data: Vec<u8>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Projection {
    title: String,
    excerpt: String,
    digest: String,
}
#[derive(Serialize)]
struct Page {
    url: String,
    title: String,
    excerpt: String,
    digest: String,
    bytes: usize,
    status: &'static str,
    worker: usize,
}
#[derive(Serialize)]
pub struct Results {
    run: String,
    anchor: Anchor,
    pages: Vec<Page>,
    workers: usize,
}
#[derive(Clone, Serialize)]
struct Step<'a> {
    run: &'a str,
    slot: usize,
    stage: &'static str,
}

fn running(stop: &AtomicBool) -> std::result::Result<(), Error> {
    if stop.load(Ordering::SeqCst) {
        Err(Error::Stopped)
    } else {
        Ok(())
    }
}
fn message(guest: &Guest, urls: &[Url]) -> String {
    format!("One HTTPS GET per address, up to 1 MiB each.\n\n{}\n\nSites receive these addresses and your connection details. Do not approve private, sign-in or action links. No files, credentials or conversation are attached. No redirects, scripts, cookies or model calls.\n\nExtract text in your trusted WSL guest {} as {}. Allow once?",
        urls.iter().map(Url::as_str).collect::<Vec<_>>().join("\n"),guest.distro,guest.user)
}

fn retrieve(
    base: &Path,
    guest: &Guest,
    urls: &[Url],
    stop: &AtomicBool,
    fetch: impl Fn(&Url, &AtomicBool) -> std::result::Result<Raw, Error> + Sync,
    extract: impl Fn(&Guest, Raw, &AtomicBool) -> std::result::Result<Projection, Error> + Sync,
    progress: impl Fn(Step<'_>) + Sync,
) -> Result<Results> {
    running(stop).map_err(|_| STOPPED)?;
    let run = token();
    let workers = 2.min(urls.len());
    let urls_hash = urls
        .iter()
        .map(|url| hash(url.as_str()))
        .collect::<Vec<_>>();
    let plan = hash(bytes(&(
        "web-read/v1",
        &run,
        &urls_hash,
        workers,
        hash(message(guest, urls)),
    ))?);
    let policy = hash(bytes(&(
        "public-https-pinned-get/no-redirect/no-cookies/no-model",
        LIMIT,
        hash(guest::BOUNDARY),
        hash(guest::READER),
    ))?);
    directory(base)?;
    let dir = base.join(format!("web-read-{run}"));
    fs::create_dir(&dir).map_err(|_| "Cannot start a signed retrieval.")?;
    directory(&dir)?;
    let path = dir.join("receipts.jsonl");
    let mut chain = Chain::new(
        &path,
        &run,
        &hash(rand::random::<[u8; 32]>()),
        identity(base)?,
    )?;
    let mut intents = Vec::new();
    for (slot, digest) in urls_hash.iter().enumerate() {
        let intent = hash(bytes(&("GET", slot, slot % workers + 1, digest))?);
        chain.record(
            &plan, &policy, digest, &intent, "web.get", "prepared", "none",
        )?;
        intents.push(intent);
    }
    let worker = |n: usize| {
        let mut pages = Vec::new();
        for slot in (n..urls.len()).step_by(workers) {
            let url = &urls[slot];
            let emit = |stage| {
                progress(Step {
                    run: &run,
                    slot,
                    stage,
                })
            };
            let mut page = Page {
                url: url.as_str().into(),
                title: String::new(),
                excerpt: String::new(),
                digest: String::new(),
                bytes: 0,
                status: "failed",
                worker: n + 1,
            };
            let mut observed = None;
            let mut started = false;
            let outcome = (|| {
                running(stop)?;
                emit("fetch");
                running(stop)?;
                started = true;
                let raw = fetch(url, stop)?;
                running(stop)?;
                let digest = hash(&raw.data);
                let length = raw.data.len();
                observed = Some(digest.clone());
                emit("extract");
                let projected = extract(guest, raw, stop)?;
                running(stop)?;
                if digest != projected.digest || projected.excerpt.is_empty() {
                    return Err(Error::Blocked);
                }
                page.digest = digest;
                page.bytes = length;
                page.title = projected.title;
                page.excerpt = projected.excerpt;
                Ok(())
            })();
            page.status = match outcome {
                Ok(()) => "read",
                Err(Error::Failed) => "failed",
                Err(Error::Stopped) if started => "failed",
                Err(Error::Stopped | Error::Blocked) => "blocked",
            };
            emit(page.status);
            pages.push((slot, page, observed));
        }
        pages
    };
    let mut records = thread::scope(|scope| -> Result<Vec<_>> {
        let worker = &worker;
        let children = (0..workers)
            .map(|n| scope.spawn(move || worker(n)))
            .collect::<Vec<_>>();
        let mut out = Vec::new();
        for h in children {
            out.extend(h.join().map_err(|_| "Reader worker interrupted.")?);
        }
        Ok(out)
    })?;
    records.sort_by_key(|r| r.0);
    let mut pages = Vec::new();
    for (slot, page, digest) in records {
        let status = if page.status == "read" {
            "observed"
        } else {
            page.status
        };
        let post = hash(bytes(&(slot, &intents[slot], &digest, &page))?);
        chain.record(
            &plan,
            &policy,
            &intents[slot],
            &post,
            "web.read.text",
            status,
            "none",
        )?;
        pages.push(page);
    }
    let projection = hash(bytes(&(&run, workers, &pages))?);
    let status = if pages.iter().all(|p| p.status == "read") {
        "observed"
    } else {
        "failed"
    };
    chain.record(
        &plan,
        &policy,
        &plan,
        &projection,
        "web.read.results",
        status,
        "none",
    )?;
    let anchor = chain.anchor.clone();
    drop(chain);
    let checked = verify(&read_output(&path, 65536)?, &anchor)?;
    if checked
        .last()
        .is_none_or(|r| r.post_state_hash != projection || r.plan_hash != plan)
    {
        return Err("Retrieval receipt mismatch.".into());
    }
    create(&dir.join("anchor.json"), &bytes(&anchor)?)?;
    running(stop).map_err(|_| STOPPED)?;
    Ok(Results {
        run,
        anchor,
        pages,
        workers,
    })
}

#[tauri::command]
pub async fn web_read(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    guest: Guest,
    urls: Vec<String>,
) -> Result<Results> {
    work(state, move |_, stop| {
        let urls = broker::validate(&urls)?;
        guest::validate(&guest)?;
        permissions::approve(
            &app,
            "Read public web pages?",
            &message(&guest, &urls),
            stop,
        )?;
        guest::preflight(&guest, stop)?;
        retrieve(
            &root(&app)?,
            &guest,
            &urls,
            stop,
            broker::fetch,
            guest::extract,
            |step| {
                let _ = app.emit("web-read-step", step);
            },
        )
    })
    .await
}
#[cfg(test)]
mod tests;
