// SPDX-License-Identifier: MIT
//! Reviewed, argument-free launches only. A launch receipt cannot be used as
//! authority to read or operate any window an application may have restored.
use super::*;
#[cfg(test)]
mod tests;
use std::{
    collections::HashSet,
    time::{SystemTime, UNIX_EPOCH},
};

const PROFILE: &str = "windows.launch.batch.v1";
const INVALID: &str = "Choose two to four different installed apps.";
const STALE: &str = "Launch review expired or changed. Review the installed apps again.";
const UNVERIFIED: &str =
    "Launch evidence is incomplete. Check which apps opened before requesting another launch.";
const TTL: u64 = 90_000;

struct Choice {
    target: Target,
    pin: String,
}

pub(crate) struct Plan {
    run: String,
    start: Instant,
    expires: u64,
    choices: Vec<Choice>,
}

#[derive(Serialize)]
pub struct Preview {
    run: String,
    approval: String,
    expires_utc_ms: u64,
    entries: Vec<Entry>,
}

#[derive(Serialize)]
pub struct Outcome {
    approval: String,
    anchor: Anchor,
    results: Vec<Row>,
}

#[derive(Serialize)]
struct Row {
    #[serde(flatten)]
    app: Entry,
    status: &'static str,
}

fn now() -> Result<u64> {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(|_| STALE)?
        .as_millis()
        .try_into()
        .map_err(|_| STALE.into())
}

fn selected(ids: &[String], list: &[Target]) -> Result<Vec<Target>> {
    if !(2..=4).contains(&ids.len()) {
        return Err(INVALID.into());
    }
    let mut names = HashSet::new();
    ids.iter()
        .map(|id| {
            let t = registered(list, id)?;
            if !names.insert(t.entry.name.to_ascii_lowercase()) {
                return Err(INVALID.into());
            }
            Ok(t)
        })
        .collect()
}

fn pin(t: &Target, stop: &AtomicBool, start: Instant) -> Result<String> {
    permitted(stop, start)?;
    match &t.dest {
        Destination::Packaged { .. } => Ok(t.entry.id.clone()),
        Destination::Desktop { path, .. } => {
            image_digest(&mut open_local(path).ok_or(MISSING)?, stop, start)
        }
    }
}

impl Plan {
    fn document(&self) -> Result<Vec<u8>> {
        // Keep local image paths, package metadata and all window data off disk.
        let entries = self
            .choices
            .iter()
            .map(|c| (&c.target.entry, &c.pin))
            .collect::<Vec<_>>();
        bytes(&serde_json::json!({
            "schema": PROFILE, "policy":POLICY, "run":self.run, "expires_utc_ms":self.expires,
            "launches":entries, "arguments":[], "window_access":false
        }))
    }
    fn validate(&self, approval: &str, stop: &AtomicBool) -> Result<()> {
        permitted(stop, self.start)?;
        if now()? >= self.expires || hash(self.document()?) != approval {
            return Err(STALE.into());
        }
        Ok(())
    }
    fn preview(&self) -> Result<Preview> {
        Ok(Preview {
            run: self.run.clone(),
            expires_utc_ms: self.expires,
            approval: hash(self.document()?),
            entries: self
                .choices
                .iter()
                .map(|c| c.target.entry.clone())
                .collect(),
        })
    }
    fn prompt(&self) -> Result<String> {
        let mut prompt = String::from("Request these launches once, in order?\n");
        for (i, c) in self.choices.iter().enumerate() {
            let identity = match &c.target.dest {
                Destination::Packaged { aumid, full } => format!("{aumid}\n{full}"),
                Destination::Desktop { path, .. } => path.to_str().ok_or(MISSING)?.to_owned(),
            };
            prompt.push_str(&format!(
                "\n{}. {}\n{}\n",
                i + 1,
                c.target.entry.name,
                identity
            ));
        }
        prompt.push_str("\nWindows may bring these apps forward. Apps can restore previous windows, use signed-in accounts and connect to their services.\n\nNo files, URLs or commands are passed. This does not authorize reading or controlling any window. Stopping leaves already requested apps open.");
        Ok(prompt)
    }
}

#[tauri::command]
pub async fn launch_batch_preview(state: State<'_, Session>, ids: Vec<String>) -> Result<Preview> {
    work(state, move |t, stop| {
        t.launch_batch = None;
        if !(2..=4).contains(&ids.len()) || ids.iter().any(|id| id.len() != 64) {
            return Err(INVALID.into());
        }
        standard_user()?;
        let start = Instant::now();
        let ordered = apartment(|| selected(&ids, &catalog(stop)?))?;
        let choices = ordered
            .into_iter()
            .map(|target| {
                let pin = pin(&target, stop, start)?;
                Ok(Choice { target, pin })
            })
            .collect::<Result<Vec<_>>>()?;
        permitted(stop, start)?;
        let plan = Plan {
            run: token(),
            start: Instant::now(),
            expires: now()?.checked_add(TTL).ok_or(STALE)?,
            choices,
        };
        let preview = plan.preview()?;
        t.launch_batch = Some(plan);
        Ok(preview)
    })
    .await
}

// If a request might already have reached Windows its failure is ambiguous.
// Never retry that request, continue to a later app or close any process.
fn execute(
    base: &Path,
    p: &Plan,
    approval: &str,
    stop: &AtomicBool,
    mut send: impl FnMut(&Choice, &AtomicBool) -> Result<u32>,
) -> Result<Outcome> {
    p.validate(approval, stop)?;
    let dir = base.join(format!("launch-{}", p.run));
    fs::create_dir(&dir).map_err(|_| "Cannot create the launch receipt folder.")?;
    directory(&dir)?;
    let plan = dir.join("plan.json");
    create(&plan, &p.document()?)?;
    let receipts = dir.join("receipts.jsonl");
    let mut chain = Chain::new(
        &receipts,
        &p.run,
        &hash(rand::random::<[u8; 32]>()),
        identity(base)?,
    )?;
    let policy = hash(bytes(&(PROFILE, POLICY))?);
    let mut before = approval.to_owned();
    chain.record(
        approval,
        &policy,
        &before,
        &before,
        "launch.batch.approve",
        "prepared",
        "none",
    )?;
    let mut results = Vec::new();
    let mut interrupted = false;
    for c in &p.choices {
        let attempted = AtomicBool::new(false);
        let (status, record, observed) = if interrupted {
            ("not_requested", "blocked", None)
        } else {
            let result = p.validate(approval, stop).and_then(|_| {
                if hash(read_output(&plan, 65536)?) != approval {
                    return Err(STALE.into());
                }
                send(c, &attempted)
            });
            match result {
                Ok(pid) if pid != 0 && attempted.load(Ordering::SeqCst) => (
                    "accepted",
                    "observed",
                    Some(hash(bytes(&(&p.run, &c.target.entry.id, pid))?)),
                ),
                _ if attempted.load(Ordering::SeqCst) => ("unknown", "failed", None),
                _ => ("blocked", "blocked", None),
            }
        };
        interrupted = status != "accepted";
        let row = Row {
            app: c.target.entry.clone(),
            status,
        };
        let after = hash(bytes(&(&row, observed))?);
        chain
            .record(
                approval,
                &policy,
                &before,
                &after,
                &format!("launch.batch.{}.{}", results.len() + 1, status),
                record,
                "none",
            )
            .map_err(|_| UNVERIFIED)?;
        before = after;
        results.push(row);
    }
    let anchor = chain.anchor.clone();
    drop(chain);
    let finish = || -> Result<()> {
        directory(&dir)?;
        if hash(read_output(&plan, 65536)?) != approval {
            return Err(STALE.into());
        }
        verify(&read_output(&receipts, 65536)?, &anchor)?;
        let encoded = bytes(&anchor)?;
        create(&dir.join("anchor.json"), &encoded)?;
        if read_output(&dir.join("anchor.json"), 65536)? != encoded {
            return Err(STALE.into());
        }
        Ok(())
    };
    finish().map_err(|_| UNVERIFIED)?;
    Ok(Outcome {
        approval: approval.into(),
        anchor,
        results,
    })
}

#[tauri::command]
pub async fn launch_batch_run(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    approval: String,
) -> Result<Outcome> {
    work(state, move |t, stop| {
        let p = t.launch_batch.take().ok_or(STALE)?;
        standard_user()?;
        p.validate(&approval, stop)?;
        let lease = crate::windows::focus::acquire(stop)?;
        permissions::approve_leased(&lease, &app, "Open installed apps?", &p.prompt()?, stop)?;
        p.validate(&approval, stop)?;
        // Check all reviewed destinations before requesting the first launch.
        // activate() checks each one again at its own dispatch boundary.
        let current = apartment(|| catalog(stop))?;
        for c in &p.choices {
            if registered(&current, &c.target.entry.id)? != c.target
                || pin(&c.target, stop, p.start)? != c.pin
            {
                return Err(MISSING.into());
            }
        }
        execute(&root(&app)?, &p, &approval, stop, |c, attempted| {
            apartment(|| activate(&c.target, &c.pin, stop, p.start, attempted))
        })
    })
    .await
}
