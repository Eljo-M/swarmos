// SPDX-License-Identifier: MIT
//! Read-only, one process per approved window. The session mutex owns the
//! exclusive desktop lease. Worker threads receive no general action grants.
use super::*;
use tauri::Emitter;
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

mod scan;
#[cfg(test)]
mod tests;

const SELECT: &str = "Select two to four windows from distinct processes.";
const MEMORY: &str = "More free memory is needed. Close unused apps or select fewer windows.";
const PROFILE: &str = "windows.uia.readers.v1";
const PROOF: &str = "The Windows inspection record could not be verified.";
pub(super) struct Pending {
    run: String,
    lifetime: Lifetime,
    ids: Vec<String>,
    overlay: bool,
    approval: String,
}
#[derive(Serialize)]
pub struct Preview {
    run: String,
    approval: String,
    expires_utc_ms: u64,
    windows: Vec<Window>,
    overlay: bool,
}
#[derive(Serialize)]
pub struct Report {
    anchor: Anchor,
    approval: String,
    timeline: scan::Timeline,
}
#[derive(Clone, Serialize)]
struct Step {
    run: String,
    slot: usize,
    stage: &'static str,
    elapsed_ms: u64,
}

fn headroom(n: usize, available_mb: u64, commit_mb: u64) -> Result<()> {
    // Keep a minimum of 1 GiB outside the total job memory ceilings.
    if !(2..=4).contains(&n) || available_mb.min(commit_mb) < 1024 + 512 * n as u64 {
        return Err(MEMORY.into());
    }
    Ok(())
}
fn capacity(n: usize) -> Result<()> {
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: dwLength matches the writable buffer.
    if unsafe { GlobalMemoryStatusEx(&mut mem) } == 0 {
        return Err(MEMORY.into());
    }
    headroom(n, mem.ullAvailPhys >> 20, mem.ullAvailPageFile >> 20)
}

impl Pending {
    fn expires(&self, c: &Catalog) -> u64 {
        self.lifetime.expires.min(c.lifetime.expires)
    }
    fn leases<'a>(&self, c: &'a Catalog) -> Result<Vec<&'a Target>> {
        self.lifetime.check()?;
        if !(2..=4).contains(&self.ids.len()) {
            return Err(SELECT.into());
        }
        let (mut handles, mut processes, mut pins) =
            (HashSet::new(), HashSet::new(), HashSet::new());
        self.ids
            .iter()
            .map(|id| {
                let w = c.target(id)?;
                if !w.valid()
                    || sensitive(&w.app)
                    || !handles.insert(&w.hwnd)
                    || !processes.insert(w.pid)
                    || !pins.insert(&w.id)
                {
                    return Err(SELECT.into());
                }
                Ok(w)
            })
            .collect()
    }
    fn manifest(&self, c: &Catalog) -> Result<Vec<u8>> {
        let pins = self
            .leases(c)?
            .iter()
            .map(|w| bytes(w).map(hash))
            .collect::<Result<Vec<_>>>()?;
        bytes(&serde_json::json!({
            "schema": PROFILE, "run": self.run, "expires_utc_ms": self.expires(c),
            "display": c.display, "inventory": hash(bytes(&c.inventory)?),
            "listing_anchor_hash":c.listing,"targets": pins, "overlay": self.overlay,
            "companion": option_env!("SWARM_HOST_SHA256")
        }))
    }
    fn confirm(&self, c: &Catalog, approval: &str) -> Result<Vec<u8>> {
        let manifest = self.manifest(c)?;
        if self.approval != approval || hash(&manifest) != approval {
            return Err(STALE.into());
        }
        Ok(manifest)
    }
    fn prompt(&self, c: &Catalog) -> Result<String> {
        let mut text = format!(
            "Read supported control names, roles and states once on {}?\n\n",
            c.display.id
        );
        for (i, w) in self.leases(c)?.iter().enumerate() {
            let title = w.public("").title;
            let caption = if title.is_empty() {
                "Title withheld"
            } else {
                &title
            };
            text.push_str(&format!(
                "Reader {}   {}   ·   {}\n",
                i + 1,
                w.image,
                caption
            ));
        }
        if self.overlay {
            text.push_str("\nShow temporary read markers over verified controls and include those screen coordinates in the local record.\n");
        }
        if self.leases(c)?.iter().any(|w| w.runtime_host()) {
            text.push_str(
                "\nA signed runtime can host an unverified program. Check each window yourself.\n",
            );
        }
        text.push_str("\nKeep these windows visible. No clicks, typing, focus requests, screen capture or model calls. Only supported control details and timings are recorded locally. Window titles are omitted. Press Esc to stop.");
        Ok(text)
    }
}

fn prepare(s: &mut State, ids: Vec<String>, overlay: bool) -> Result<Preview> {
    s.pending = None;
    s.snapshot = None;
    s.readers = None;
    let c = s.catalog.as_ref().ok_or(STALE)?;
    let mut p = Pending {
        run: token(),
        lifetime: Lifetime::new(ACTION_TTL)?,
        ids,
        overlay,
        approval: String::new(),
    };
    let windows = p
        .leases(c)?
        .iter()
        .zip(&p.ids)
        .map(|(w, id)| w.public(id))
        .collect();
    p.approval = hash(p.manifest(c)?);
    let preview = Preview {
        run: p.run.clone(),
        approval: p.approval.clone(),
        expires_utc_ms: p.expires(c),
        windows,
        overlay,
    };
    s.readers = Some(p);
    Ok(preview)
}

#[tauri::command]
pub async fn parallel_preview(
    state: tauri::State<'_, Session>,
    targets: Vec<String>,
    overlay: bool,
) -> Result<Preview> {
    work(state, move |t, stop| {
        let preview = prepare(&mut t.access, targets, overlay)?;
        let valid = (|| {
            capacity(preview.windows.len())?;
            t.access
                .catalog
                .as_ref()
                .ok_or(STALE)?
                .current(&t.displays)?;
            if stop.load(Ordering::SeqCst) {
                return Err(STOP.into());
            }
            Ok(preview)
        })();
        if valid.is_err() {
            t.access.readers = None;
        }
        valid
    })
    .await
}

fn consume(s: &mut State, approval: &str) -> Result<(Catalog, Pending)> {
    let old = std::mem::take(s);
    let (c, p) = (old.catalog.ok_or(STALE)?, old.readers.ok_or(STALE)?);
    p.confirm(&c, approval)?;
    Ok((c, p))
}

fn current(leases: &[&Target], fresh: &[Target]) -> Result<()> {
    if leases.iter().any(|w| !fresh.contains(w)) {
        return Err(STALE.into());
    }
    Ok(())
}

fn record(mut audit: Audit, timeline: scan::Timeline) -> Result<Report> {
    for lane in &timeline.lanes {
        let state = if lane.scan.is_some() {
            "observed"
        } else {
            "failed"
        };
        audit.step(
            &format!("access.reader.{}", lane.slot),
            state,
            hash(bytes(lane)?),
        )?;
    }
    let body = bytes(&timeline)?;
    let path = audit.dir.join("timeline.json");
    create(&path, &body)?;
    if read_output(&path, LIMIT)? != body {
        return Err(PROOF.into());
    }
    let complete = timeline.lanes.iter().all(|v| v.scan.is_some());
    audit.step(
        "access.readers.finish",
        if complete { "verified" } else { "failed" },
        hash(body),
    )?;
    let approval = audit.plan.clone();
    let anchor = audit.finish()?;
    Ok(Report {
        anchor,
        approval,
        timeline,
    })
}

#[tauri::command]
pub async fn parallel_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    approval: String,
) -> Result<Report> {
    work(state, move |t, stop| {
        let (c, p) = consume(&mut t.access, &approval)?;
        let leases = p.leases(&c)?;
        let mut audit = Audit::new(&root(&app)?, &p.run, &p.confirm(&c, &approval)?)?;
        audit.policy = hash(bytes(&(
            PROFILE,
            "visible-controls-only",
            "distinct-processes",
            "no-input",
            p.overlay,
            option_env!("SWARM_HOST_SHA256"),
        ))?);
        audit.step("access.readers.review", "prepared", approval.clone())?;
        let preflight = (|| {
            permissions::approve(&app, "Allow one parallel inspection?", &p.prompt(&c)?, stop)?;
            p.confirm(&c, &approval)?;
            c.current(&t.displays)?;
            current(&leases, &list(&c.display, stop)?)?;
            capacity(leases.len())?;
            let manifest = p.confirm(&c, &approval)?;
            if read_output(&audit.dir.join("plan.json"), 65536)? != manifest {
                return Err(STALE.into());
            }
            if stop.load(Ordering::SeqCst) {
                return Err(STOP.into());
            }
            Ok(())
        })();
        if let Err(reason) = preflight {
            audit.step("access.readers.blocked", "blocked", hash(&reason))?;
            audit.finish()?;
            return Err(reason);
        }
        audit.step("access.readers.authorize", "verified", approval.clone())?;
        let timeline = scan::run(
            &p.run,
            &leases,
            stop,
            |slot, w| {
                p.confirm(&c, &approval)?;
                scan::inspect(&c.display, slot, leases.len(), w, p.overlay, stop)
            },
            |step| {
                let _ = app.emit("parallel-step", step);
            },
        );
        let checked = timeline.and_then(|timeline| {
            if stop.load(Ordering::SeqCst) {
                return Err(STOP.into());
            }
            c.current(&t.displays)?;
            p.confirm(&c, &approval)?;
            if stop.load(Ordering::SeqCst) {
                return Err(STOP.into());
            }
            Ok(timeline)
        });
        let timeline = match checked {
            Ok(t) => t,
            Err(err) => {
                audit.step("access.readers.interrupted", "failed", hash(&err))?;
                audit.finish()?;
                return Err(err);
            }
        };
        let report = record(audit, timeline).map_err(|_| PROOF)?;
        if stop.load(Ordering::SeqCst) {
            return Err(STOP.into());
        }
        Ok(report)
    })
    .await
}
