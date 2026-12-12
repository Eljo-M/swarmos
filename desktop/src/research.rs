// SPDX-License-Identifier: MIT
//! Both sources are indexes. Only their JSON is retrieved. No resolver or
//! publisher URL is ever fetched. No result can become a request or prompt.
mod broker;
mod records;
#[cfg(test)]
mod tests;
mod text;

use crate::{
    audit::{directory, token},
    dispatch::read_output,
    permissions,
    proof::*,
    root, work, Session,
};
use serde::Serialize;
use std::{
    collections::VecDeque,
    fs,
    path::Path,
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{SystemTime, UNIX_EPOCH},
};
use tauri::Emitter;

const STOPPED: &str = "Research stopped. Requests already sent may have reached the indexes.";
const CHANGED: &str = "The research evidence changed or expired. Run a new search.";
const POLICY: &str =
    "scholar-index-v1/abstract-only/public-https/no-follow/no-credentials/no-model";
const NAMES: [&str; 2] = ["Crossref", "OpenAlex"];
fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(STOPPED.into())
    } else {
        Ok(())
    }
}
#[derive(Clone, Serialize)]
pub(crate) struct Provider {
    pub name: &'static str,
    pub status: &'static str,
    pub returned: usize,
    pub hash: String,
}
#[derive(Clone, Serialize)]
pub(crate) struct Source {
    pub id: usize,
    pub title: String,
    pub authors: String,
    pub year: u16,
    pub venue: String,
    pub doi: String,
    pub url: String,
    pub provider: &'static str,
    pub kind: &'static str,
    pub excerpt: String,
    pub locator: String,
    pub digest: String,
}
#[derive(Clone, Serialize)]
pub(crate) struct Collection {
    pub run: String,
    pub anchor: Anchor,
    pub query: String,
    pub requested: usize,
    pub complete: bool,
    pub abstracts: usize,
    pub metadata_only: usize,
    pub retrieved_utc_ms: u64,
    pub providers: Vec<Provider>,
    pub sources: Vec<Source>,
}
impl Collection {
    fn digest(&self) -> Result<String> {
        Ok(hash(bytes(&(
            "research-collection/v1",
            &self.run,
            &self.query,
            self.requested,
            self.complete,
            self.abstracts,
            self.metadata_only,
            self.retrieved_utc_ms,
            &self.providers,
            &self.sources,
        ))?))
    }
}
#[derive(Clone, Serialize)]
pub(crate) struct Step<'a> {
    run: &'a str,
    provider: &'static str,
    stage: &'static str,
    count: usize,
}

pub(crate) struct Entry {
    data: Collection,
    receipts: Vec<u8>,
    pin: Anchor,
}
#[derive(Default)]
pub(crate) struct Cache {
    recent: VecDeque<Entry>,
}
impl Cache {
    pub(crate) fn get(&self, run: &str) -> Result<&Collection> {
        let entry = self
            .recent
            .iter()
            .find(|e| e.pin.run == run)
            .ok_or(CHANGED)?;
        let result = &entry.data;
        if bytes(&entry.pin)? != bytes(&result.anchor)? || entry.pin.count != 5 || result.run != run
        {
            return Err(CHANGED.into());
        }
        let log = verify(&entry.receipts, &entry.pin)?;
        if log[4].post_state_hash != result.digest()?
            || log[4].tool_invocations != ["research.collection"]
        {
            return Err(CHANGED.into());
        }
        Ok(result)
    }
    pub(crate) fn store(&mut self, entry: Entry) -> Result<Collection> {
        let run = entry.pin.run.clone();
        self.recent.push_front(entry);
        self.recent.truncate(8);
        Ok(self.get(&run)?.clone())
    }
}

pub(crate) fn validate(query: &str, count: usize) -> Result<()> {
    let invalid="Enter a short public research topic and request 1–60 indexed works. Leave out private details, links and search operators.";
    if !(1..=60).contains(&count)
        || !(2..=120).contains(&query.chars().count())
        || !query.starts_with(char::is_alphanumeric)
        || !query.chars().any(char::is_alphabetic)
        || query.trim() != query
        || query.contains("  ")
        || query.split_whitespace().count() > 16
        || !query
            .chars()
            .all(|c| c.is_alphanumeric() || " -'’".contains(c))
        || query
            .split(|c: char| !c.is_ascii_digit())
            .any(|s| s.len() > 5)
        || query
            .split_whitespace()
            .any(|w| w.chars().count() > 40 || matches!(w, "AND" | "OR" | "NOT"))
        || query.split(|c: char| !c.is_alphanumeric()).any(|w| {
            matches!(
                w.to_lowercase().as_str(),
                "password"
                    | "passphrase"
                    | "apikey"
                    | "token"
                    | "credential"
                    | "credentials"
                    | "bearer"
                    | "ssn"
                    | "secret"
                    | "private"
                    | "ghp"
                    | "sk"
                    | "mailto"
                    | "email"
                    | "localhost"
                    | "clipboard"
                    | "inbox"
                    | "my"
            )
        })
        || text::terms(query).is_empty()
    {
        return Err(invalid.into());
    }
    Ok(())
}

struct Batch {
    provider: Provider,
    items: Vec<records::Record>,
}
#[cfg(test)]
pub(crate) fn queue_fixture(
    base: &Path,
    query: &str,
    count: usize,
    stop: &AtomicBool,
) -> Result<Entry> {
    collect(base, query, count, stop, tests::fixture_fetch, |_| {})
}
fn collect(
    base: &Path,
    query: &str,
    count: usize,
    stop: &AtomicBool,
    fetch: impl Fn(&reqwest::Url, &AtomicBool) -> Result<Vec<u8>> + Sync,
    emit: impl Fn(Step<'_>) + Sync,
) -> Result<Entry> {
    collect_with_limit(base, query, count, 2, stop, fetch, emit)
}

pub(crate) fn approved_read(
    base: &Path,
    query: &str,
    count: usize,
    workers: usize,
    stop: &AtomicBool,
    emit: impl Fn(Step<'_>) + Sync,
) -> Result<Entry> {
    collect_with_limit(base, query, count, workers, stop, broker::fetch, emit)
}

fn collect_with_limit(
    base: &Path,
    query: &str,
    count: usize,
    workers: usize,
    stop: &AtomicBool,
    fetch: impl Fn(&reqwest::Url, &AtomicBool) -> Result<Vec<u8>> + Sync,
    emit: impl Fn(Step<'_>) + Sync,
) -> Result<Entry> {
    if !(1..=2).contains(&workers) {
        return Err("Choose one or two index readers.".into());
    }
    validate(query, count)?;
    check(stop)?;
    let urls = broker::addresses(query, count)?;
    let run = token();
    let requests = urls.each_ref().map(|url| hash(url.as_str()));
    let plan = hash(bytes(&("research/v1", &run, query, count, &requests))?);
    let policy = hash(POLICY);
    directory(base)?;
    let dir = base.join(format!("research-{run}"));
    fs::create_dir(&dir).map_err(|_| "Could not prepare research receipts.")?;
    directory(&dir)?;
    let path = dir.join("receipts.jsonl");
    let mut chain = Chain::new(
        &path,
        &run,
        &hash(rand::random::<[u8; 32]>()),
        identity(base)?,
    )?;
    for (i, digest) in requests.iter().enumerate() {
        chain.record(
            &plan,
            &policy,
            &plan,
            digest,
            &format!("research.{}.get", NAMES[i]),
            "prepared",
            "none",
        )?;
    }
    let lookup = |index: usize| {
        let name = NAMES[index];
        let step = |stage, count| {
            emit(Step {
                run: &run,
                provider: name,
                stage,
                count,
            })
        };
        let mut provider = Provider {
            name,
            status: "failed",
            returned: 0,
            hash: String::new(),
        };
        let result = (|| -> Result<_> {
            check(stop)?;
            step("fetch", 0);
            check(stop)?;
            let raw = fetch(&urls[index], stop)?;
            check(stop)?;
            let (returned, items) = records::parse(name, &raw, query, stop)?;
            check(stop)?;
            provider.returned = returned;
            provider.hash = hash(raw);
            provider.status = "read";
            Ok(items)
        })();
        step(provider.status, provider.returned);
        Batch {
            provider,
            items: result.unwrap_or_default(),
        }
    };
    let batches = if workers == 1 {
        let first = lookup(0);
        check(stop)?;
        [Ok(first), Ok(lookup(1))]
    } else {
        thread::scope(|s| {
            let a = s.spawn(|| lookup(0));
            let b = s.spawn(|| lookup(1));
            [a.join(), b.join()]
        })
    };
    let mut providers = Vec::new();
    let mut records = Vec::new();
    for (i, batch) in batches.into_iter().enumerate() {
        let Batch { provider, items } = batch.map_err(|_| "An index reader ended unexpectedly.")?;
        let success = provider.status == "read";
        let after = if success {
            provider.hash.clone()
        } else {
            hash(b"index unavailable")
        };
        chain.record(
            &plan,
            &policy,
            &requests[i],
            &after,
            &format!("research.{}.index", NAMES[i]),
            if success { "observed" } else { "failed" },
            "none",
        )?;
        providers.push(provider);
        records.extend(items);
    }
    let sources = records::select(records, &providers, count)?;
    let abstracts = sources.iter().filter(|s| s.kind == "abstract").count();
    let retrieved_utc_ms = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| "Check the system clock.")?
        .as_millis() as u64;
    let mut data = Collection {
        run,
        query: query.into(),
        requested: count,
        complete: abstracts == count,
        abstracts,
        metadata_only: sources.len() - abstracts,
        sources,
        providers,
        retrieved_utc_ms,
        anchor: chain.anchor.clone(),
    };
    let stopped = check(stop).is_err();
    let status = if stopped || !data.complete {
        "failed"
    } else {
        "observed"
    };
    chain.record(
        &plan,
        &policy,
        &plan,
        &data.digest()?,
        "research.collection",
        status,
        "none",
    )?;
    data.anchor = chain.anchor.clone();
    drop(chain);
    let receipts = read_output(&path, 65536)?;
    verify(&receipts, &data.anchor)?;
    create(&dir.join("anchor.json"), &bytes(&data.anchor)?)?;
    check(stop)?;
    Ok(Entry {
        pin: data.anchor.clone(),
        data,
        receipts,
    })
}

#[tauri::command]
pub async fn research_collect(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    query: String,
    count: usize,
) -> Result<Collection> {
    work(state,move|t,stop|{
        validate(&query,count)?;
        let message=format!("Search for “{query}” in two public indexes?\n\napi.crossref.org and api.openalex.org each receive the topic, search size and connection details once. Leave out private information. No files, login details, chat history or model calls.\n\nReview up to {count} distinct works. Only indexed abstracts count toward the target. No article or DOI links are followed. Abstracts may be copyrighted. Check claims against the originals before relying on them.\n\nAllow this search once?");
        permissions::approve(&app,"Collect public research?",&message,stop)?;
        let entry=collect(&root(&app)?,&query,count,stop,broker::fetch,|step|{let _=app.emit("research-step",step);})?;
        check(stop)?;
        let data=t.research.store(entry)?;
        if data.complete && !stop.load(Ordering::SeqCst){
            t.handoffs.research(&data.query,data.abstracts,&data.anchor);
        }
        Ok(data)
    }).await
}
