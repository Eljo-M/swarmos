// SPDX-License-Identifier: MIT
//! A display-bound, one-shot layout change. Only the trusted companion
//! obtains coordinates for a window. No rectangle or HWND enters from the UI.
use super::*;

#[cfg(test)]
mod tests;

const POLICY: &str = "windows.layout.v1";
const SELECT: &str =
    "Select two to four resizable windows from different trusted apps on one display.";
const EXPIRED: &str = "The window layout changed or expired. Review the windows again.";
const UNCERTAIN: &str = "Windows may have moved some windows. Check their positions. No automatic retry or restore was attempted.";
const RESTORE_MS: u64 = 600_000;
type Rect = [i32; 4];

#[derive(Serialize, Deserialize, Clone, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct Position {
    id: String,
    before: Rect,
    after: Rect,
    next: String,
}
impl Position {
    fn reverse(&self) -> Self {
        Self {
            id: self.next.clone(),
            before: self.after,
            after: self.before,
            next: self.id.clone(),
        }
    }
}
#[derive(Serialize)]
struct Tile {
    window: Window,
    before: Rect,
    after: Rect,
}
#[derive(Serialize)]
pub struct Preview {
    run: String,
    approval: String,
    expires_utc_ms: u64,
    restore: bool,
    display: Display,
    windows: Vec<Tile>,
}
#[derive(Serialize)]
pub struct Report {
    anchor: Anchor,
    approval: String,
    status: &'static str,
    message: &'static str,
    restore: Option<String>,
    restore_expires_utc_ms: Option<u64>,
}

#[derive(Clone)]
struct Selection {
    display: Display,
    inventory: Vec<Display>,
    source: String,
    targets: Vec<(String, Target)>,
    lifetime: Lifetime,
    // Present only when reconstructing the inverse of a verified action.
    restore: Option<Vec<Position>>,
}
struct Pending {
    selection: Selection,
    positions: Vec<Position>,
    probe: String,
    lifetime: Lifetime,
    run: String,
    approval: String,
}
#[derive(Default)]
pub struct State {
    pending: Option<Pending>,
    undo: Option<(String, Selection)>,
}

fn inside(d: &Display, [x, y, w, h]: Rect) -> bool {
    if !(100..=65535).contains(&w) || !(60..=65535).contains(&h) || !d.contains(x, y) {
        return false;
    }
    d.contains(x + w - 1, y + h - 1)
}
fn overlaps([x, y, w, h]: Rect, [a, b, c, d]: Rect) -> bool {
    x < a + c && a < x + w && y < b + d && b < y + h
}

impl Selection {
    fn arrange(c: &Catalog, ids: Vec<String>) -> Result<Self> {
        if !(2..=4).contains(&ids.len()) {
            return Err(SELECT.into());
        }
        let mut targets = Vec::new();
        for id in ids {
            let w = c.target(&id)?.clone();
            targets.push((id, w));
        }
        let s = Self {
            display: c.display.clone(),
            inventory: c.inventory.clone(),
            source: c.listing.clone(),
            targets,
            lifetime: c.lifetime.clone(),
            restore: None,
        };
        s.check()?;
        Ok(s)
    }
    fn check(&self) -> Result<()> {
        self.lifetime.check()?;
        display::validate_one(&self.display)?;
        if !self.inventory.contains(&self.display)
            || !(2..=4).contains(&self.targets.len())
            || !digest(&self.source)
        {
            return Err(EXPIRED.into());
        }
        let (mut pids, mut handles, mut ids, mut refs) = (
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
            HashSet::new(),
        );
        for (id, w) in &self.targets {
            if !w.valid()
                || w.runtime_host()
                || sensitive(&w.app)
                || !pids.insert(w.pid)
                || !handles.insert(&w.hwnd)
                || !ids.insert(&w.id)
                || !refs.insert(id)
            {
                return Err(SELECT.into());
            }
        }
        Ok(())
    }
    fn geometry(&self, positions: &[Position]) -> Result<()> {
        self.check()?;
        if positions.len() != self.targets.len()
            || self.restore.as_ref().is_some_and(|v| v != positions)
        {
            return Err(EXPIRED.into());
        }
        let mut next = HashSet::new();
        let mut tiles = Vec::new();
        for (p, (_, w)) in positions.iter().zip(&self.targets) {
            if p.id != w.id
                || !digest(&p.next)
                || !next.insert(&p.next)
                || !inside(&self.display, p.before)
                || !inside(&self.display, p.after)
                || (p.id == p.next) != (p.before == p.after)
            {
                return Err(INVALID.into());
            }
            let tile = if self.restore.is_some() {
                p.before
            } else {
                p.after
            };
            if tiles.iter().any(|r| overlaps(*r, tile)) {
                return Err(INVALID.into());
            }
            tiles.push(tile);
        }
        if positions.iter().all(|p| p.before == p.after) {
            return Err("These windows already match the layout.".into());
        }
        Ok(())
    }
    fn inverse(&self, positions: &[Position], source: String) -> Result<Self> {
        self.geometry(positions)?;
        let mut reversed = self.clone();
        reversed.source = source;
        for ((_, w), p) in reversed.targets.iter_mut().zip(positions) {
            w.id = p.next.clone();
        }
        reversed.restore = if self.restore.is_none() {
            Some(positions.iter().map(Position::reverse).collect())
        } else {
            None
        };
        reversed.lifetime = Lifetime::new(RESTORE_MS)?;
        Ok(reversed)
    }
    fn current(&self, inventory: &[Display], stop: &AtomicBool) -> Result<()> {
        self.check()?;
        if stop.load(Ordering::SeqCst) {
            return Err(STOP.into());
        }
        if self.inventory != inventory || self.inventory != displays()? {
            return Err(EXPIRED.into());
        }
        Ok(())
    }
    fn input(&self, apply: Option<&[Position]>) -> Result<String> {
        self.check()?;
        if let Some(v) = &self.restore {
            self.geometry(v)?;
        }
        let mut data = format!(
            "{}\n{}\n",
            if self.restore.is_some() {
                "restore"
            } else {
                "arrange"
            },
            self.targets.len()
        );
        for (i, (_, w)) in self.targets.iter().enumerate() {
            data.push_str(&format!("{}\n{}\n", w.id, w.hwnd));
            if let Some(v) = &self.restore {
                let [x, y, width, height] = v[i].after;
                data.push_str(&format!("{}\n{x},{y},{width},{height}\n", v[i].next));
            }
        }
        if let Some(rows) = apply {
            self.geometry(rows)?;
            data.push_str(&format!("{}\n", hash(bytes(&rows)?)));
        }
        data.push_str(&format!("{}\n", self.display.id));
        Ok(data)
    }
    fn probe(&self, stop: &AtomicBool) -> Result<Vec<Position>> {
        let result: Vec<Position> = exchange(
            "access-layout-probe",
            &self.display,
            self.input(None)?,
            stop,
        )?;
        self.geometry(&result)?;
        Ok(result)
    }
}

impl Pending {
    fn expires(&self) -> u64 {
        self.lifetime.expires.min(self.selection.lifetime.expires)
    }
    fn manifest(&self) -> Result<Vec<u8>> {
        self.lifetime.check()?;
        let s = &self.selection;
        s.geometry(&self.positions)?;
        bytes(&serde_json::json!({
            "schema":POLICY,"run":self.run,"expires_utc_ms":self.expires(),
            "display":s.display,"inventory":hash(bytes(&s.inventory)?),
            "source_anchor_hash":s.source,"probe_anchor_hash":self.probe,
            "targets_hash":hash(bytes(&s.targets)?),"positions":self.positions,
            "restore":s.restore.is_some(),"companion":option_env!("SWARM_HOST_SHA256")
        }))
    }
    fn confirm(&self, approval: &str) -> Result<Vec<u8>> {
        let manifest = self.manifest()?;
        if approval != self.approval || hash(&manifest) != approval {
            return Err(EXPIRED.into());
        }
        Ok(manifest)
    }
    fn preview(&self) -> Preview {
        let s = &self.selection;
        let windows = s
            .targets
            .iter()
            .zip(&self.positions)
            .map(|((id, w), p)| Tile {
                window: w.public(id),
                before: p.before,
                after: p.after,
            })
            .collect();
        Preview {
            run: self.run.clone(),
            approval: self.approval.clone(),
            expires_utc_ms: self.expires(),
            restore: s.restore.is_some(),
            display: s.display.clone(),
            windows,
        }
    }
    fn prompt(&self) -> String {
        let s = &self.selection;
        let verb = if s.restore.is_some() {
            "Restore"
        } else {
            "Arrange"
        };
        let mut prompt=format!("{verb} these windows on {}?\n\nPosition and size in screen pixels (x, y, width, height)\n",s.display.id);
        for ((_, w), p) in s.targets.iter().zip(&self.positions) {
            let title = w.public("").title;
            let title = if title.is_empty() {
                "Title withheld"
            } else {
                &title
            };
            prompt.push_str(&format!(
                "\n{} · {}\n{:?} → {:?}\n",
                w.image, title, p.before, p.after
            ));
        }
        prompt.push_str("\nWindow positions and sizes are recorded locally. No typing, clicking, activation or raising requested. Apps may change their own layout or remember resized bounds. Other windows may still cover them. Stop cannot undo changes already made. No automatic retry.");
        prompt
    }
}

#[tauri::command]
pub async fn layout_preview(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    targets: Vec<String>,
    restore: Option<String>,
) -> Result<Preview> {
    work(state, move |t, stop| {
        t.layout.pending = None;
        let selection = match restore {
            Some(id) if targets.is_empty() => t
                .layout
                .undo
                .as_ref()
                .filter(|(token, _)| *token == id)
                .map(|(_, s)| s.clone())
                .ok_or(EXPIRED)?,
            None => Selection::arrange(t.access.catalog.as_ref().ok_or(STALE)?, targets)?,
            _ => return Err(SELECT.into()),
        };
        selection.current(&t.displays, stop)?;
        let scope = hash(selection.input(None)?);
        let (positions, anchor) = read_receipt(
            &app,
            "access.layout.inspect",
            &selection.display,
            &scope,
            || selection.probe(stop),
        )?;
        selection.current(&t.displays, stop)?;
        let mut p = Pending {
            selection,
            positions,
            probe: hash(bytes(&anchor)?),
            lifetime: Lifetime::new(ACTION_TTL)?,
            run: token(),
            approval: String::new(),
        };
        p.approval = hash(p.manifest()?);
        let preview = p.preview();
        t.layout.pending = Some(p);
        Ok(preview)
    })
    .await
}

fn apply_verified(
    s: &Selection,
    expected: &[Position],
    inventory: &[Display],
    stop: &AtomicBool,
) -> Result<()> {
    let rows: Vec<Position> = exchange(
        "access-layout-apply",
        &s.display,
        s.input(Some(expected))?,
        stop,
    )?;
    s.geometry(&rows)?;
    if rows != expected {
        return Err(UNCERTAIN.into());
    }
    // A second, read-only companion reopens the exact identities, checks
    // trust and confirms the inverse geometry without moving anything.
    let inverse = s.inverse(expected, s.source.clone())?;
    let fresh = inverse.probe(stop)?;
    if !fresh.iter().zip(expected).all(|(a, b)| *a == b.reverse()) {
        return Err(UNCERTAIN.into());
    }
    s.current(inventory, stop)
}

#[tauri::command]
pub async fn layout_run(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    approval: String,
) -> Result<Report> {
    work(state, move |t, stop| {
        let p = t.layout.pending.take().ok_or(EXPIRED)?;
        let s = &p.selection;
        let mut audit = Audit::new(&root(&app)?, &p.run, &p.confirm(&approval)?)?;
        audit.policy = hash(bytes(&(
            POLICY,
            "one-display",
            "no-activate",
            "no-z-order",
            "no-retry",
            option_env!("SWARM_HOST_SHA256"),
        ))?);
        audit.previous = approval.clone();
        audit.step("access.layout.review", "prepared", approval.clone())?;
        let lease = crate::windows::focus::acquire(stop);
        let authorized = (|| -> Result<()> {
            permissions::approve_leased(
                lease.as_ref().map_err(Clone::clone)?,
                &app,
                "Allow one window layout change?",
                &p.prompt(),
                stop,
            )?;
            if s.restore.is_none()
                && t.access
                    .catalog
                    .as_ref()
                    .is_none_or(|c| c.listing != s.source)
            {
                return Err(EXPIRED.into());
            }
            s.current(&t.displays, stop)?;
            if s.probe(stop)? != p.positions {
                return Err(EXPIRED.into());
            }
            if read_output(&audit.dir.join("plan.json"), 65536)? != p.confirm(&approval)? {
                return Err(EXPIRED.into());
            }
            audit.step("access.layout.authorize", "verified", approval.clone())?;
            s.current(&t.displays, stop)?;
            p.confirm(&approval)?;
            Ok(())
        })();
        if let Err(reason) = authorized {
            audit.step("access.layout.blocked", "blocked", hash(&reason))?;
            audit.finish()?;
            return Err(reason);
        }
        t.access = super::State::default();
        t.layout.undo = None;
        let verified = apply_verified(s, &p.positions, &t.displays, stop).is_ok()
            && !stop.load(Ordering::SeqCst);
        let post = if verified {
            hash(bytes(&p.positions)?)
        } else {
            hash("layout-unknown")
        };
        audit
            .step(
                "access.layout.readback",
                if verified { "verified" } else { "failed" },
                post,
            )
            .map_err(|_| UNCERTAIN)?;
        let anchor = audit.finish().map_err(|_| UNCERTAIN)?;
        let mut report = Report {
            anchor,
            approval,
            status: "unknown",
            message: UNCERTAIN,
            restore: None,
            restore_expires_utc_ms: None,
        };
        if verified {
            report.status = "verified";
            if s.restore.is_none() {
                let undo = s
                    .inverse(&p.positions, hash(bytes(&report.anchor)?))
                    .map_err(|_| UNCERTAIN)?;
                let id = token();
                report.restore = Some(id.clone());
                report.restore_expires_utc_ms = Some(undo.lifetime.expires);
                report.message = "Windows confirmed every arranged position and size.";
                t.layout.undo = Some((id, undo));
            } else {
                report.message = "Windows confirmed every original position and size.";
            }
        }
        Ok(report)
    })
    .await
}
