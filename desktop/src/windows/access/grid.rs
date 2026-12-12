// SPDX-License-Identifier: MIT
//! Read two exact visible, read-only columns. No input, clipboard, model,
//! implicit onward handoff or persistent MACs. Each probe owns one process.
use super::*;
use serde_json::json;
use zeroize::Zeroize;

#[cfg(test)]
mod tests;

const PROFILE: &str = "windows.uia.grid.v1";
const BAD: &str =
    "Choose two distinct signed app windows, exact grid labels and 1–12 visible rows.";

const MAX: i64 = 99_999_999_999;
type Area = [i32; 4];

#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
pub struct Range {
    window: String,
    label: String,
    row: usize,
    column: usize,
}
#[derive(Serialize)]
struct Region {
    #[serde(flatten)]
    request: Range,
    #[serde(rename = "box")]
    area: Area,
}
#[derive(Serialize)]
pub struct Preview {
    run: String,
    approval: String,
    expires_utc_ms: u64,
    rows: usize,
    overlay: bool,
    regions: [Region; 2],
    anchor: Anchor,
}
#[derive(Serialize, Deserialize, PartialEq, Eq, Clone)]
#[serde(deny_unknown_fields)]
struct Probe {
    target: String,
    slot: usize,
    pin: String,
    cells: Vec<Area>,
}
#[derive(Serialize, Deserialize, Clone)]
#[serde(deny_unknown_fields)]
struct Marker {
    offset: usize,
    x: i32,
    y: i32,
    elapsed_ms: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    target: String,
    slot: usize,
    pin: String,
    cells: Vec<Area>,
    overlay: bool,
    macs: Vec<String>,
    total: i64,
    marked: Vec<Marker>,
    start_tick: u64,
    end_tick: u64,
    hz: u64,
}
impl Drop for Wire {
    fn drop(&mut self) {
        self.macs.zeroize();
        self.total.zeroize();
    }
}
#[derive(Serialize)]
struct Lane {
    slot: usize,
    start_us: u64,
    end_us: u64,
    marked: Vec<Marker>,
}
#[derive(Serialize)]
struct Comparison {
    rows: usize,
    equal: bool,
    differences: Vec<usize>,
    delta_minor: String,
    lanes: [Lane; 2],
    overlap_us: u64,
}
#[derive(Serialize)]
pub struct Report {
    anchor: Anchor,
    #[serde(flatten)]
    result: Comparison,
}
struct Pair {
    ranges: [Range; 2],
    rows: usize,
    overlay: bool,
}
pub(super) struct Pending {
    pair: Pair,
    pins: [Probe; 2],
    run: String,
    lifetime: Lifetime,
    anchor: Anchor,
}

fn check(ok: bool) -> Result<()> {
    if ok {
        Ok(())
    } else {
        Err(INVALID.into())
    }
}
fn active(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err(STOP.into())
    } else {
        Ok(())
    }
}
fn parallel<T: Send>(stop: &AtomicBool, f: impl Fn(usize) -> Result<T> + Sync) -> Result<[T; 2]> {
    active(stop)?;
    let (a, b) = thread::scope(|scope| -> Result<_> {
        let run = |slot| {
            thread::Builder::new()
                .spawn_scoped(scope, {
                    let f = &f;
                    move || f(slot)
                })
                .map_err(|_| INVALID)
        };
        let a = run(0)?;
        let b = run(1)?;
        Ok((
            a.join().map_err(|_| INVALID)?,
            b.join().map_err(|_| INVALID)?,
        ))
    })?;
    if matches!(&a,Err(e) if e==STOP) || matches!(&b,Err(e) if e==STOP) {
        stop.store(true, Ordering::SeqCst);
    }
    active(stop)?;
    Ok([a?, b?])
}
fn capacity() -> Result<()> {
    use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    // SAFETY: dwLength matches the live buffer and this is a read-only query.
    if unsafe { GlobalMemoryStatusEx(&mut mem) } == 0
        || mem.ullAvailPhys.min(mem.ullAvailPageFile) < 2 * 1024 * 1024 * 1024
    {
        return Err("Two readers need 2 GiB of available memory.".into());
    }
    Ok(())
}
impl Pair {
    fn targets<'a>(&self, c: &'a Catalog) -> Result<[&'a Target; 2]> {
        if !(1..=12).contains(&self.rows) {
            return Err(BAD.into());
        }
        let inspect = |r: &Range| -> Result<&'a Target> {
            let target = c.target(&r.window)?;
            if !target.valid()
                || target.runtime_host()
                || sensitive(&target.app)
                || r.label.len() > 48
                || sensitive(&r.label)
                || !r
                    .label
                    .split(' ')
                    .all(|w| !w.is_empty() && w.bytes().all(|b| b.is_ascii_alphabetic()))
                || !(1..=100001 - self.rows).contains(&r.row)
                || !(1..=512).contains(&r.column)
            {
                return Err(BAD.into());
            }
            Ok(target)
        };
        let a = inspect(&self.ranges[0])?;
        let b = inspect(&self.ranges[1])?;
        if a.pid == b.pid || a.hwnd == b.hwnd || a.id == b.id {
            return Err(BAD.into());
        }
        Ok([a, b])
    }
    fn prompt(&self, c: &Catalog, read: bool) -> Result<String> {
        let mut s = if read {
            "Compare these visible rows by position once? Only approve non-sensitive figures."
                .to_string()
        } else {
            "Find these two named grids and check cell geometry once? The probe requests no cell values.".to_string()
        };
        for (i, t) in self.targets(c)?.iter().enumerate() {
            let title = t.public("").title;
            let r = &self.ranges[i];
            s.push_str(&format!(
                "\n\nReader {}   {} · {}\n{}   rows {}–{}   column {}",
                i + 1,
                t.image,
                if title.is_empty() {
                    "Title withheld"
                } else {
                    &title
                },
                r.label,
                r.row,
                r.row + self.rows - 1,
                r.column
            ));
        }
        s.push_str(&format!("\n\nDisplay   {}\nRows and columns are 1-based UI Automation positions. They can differ from sheet addresses. Keep both regions visible and still.",c.display.id));
        if read {
            s.push_str("\n\nEach reader checks the numbers twice. The local comparison records differing row positions and the net difference (left minus right). With one row this reveals its difference. These observations are not an atomic snapshot.");
            if self.overlay {
                s.push_str(" Show temporary markers at verified cells and record their locations.")
            }
        }
        s.push_str("\nNo scrolling, typing, model calls or clipboard. Press Esc to stop.");
        Ok(s)
    }
    fn input(&self, slot: usize, t: &Target, d: &Display, key: Option<(&str, &str)>) -> String {
        let r = &self.ranges[slot];
        let mut s = format!(
            "{}\n{}\n{}\n{}\n{}\n{}\n{}\n{}\n",
            t.id,
            t.hwnd,
            r.label,
            r.row,
            r.column,
            self.rows,
            slot,
            u8::from(key.is_some() && self.overlay)
        );
        if let Some((pin, key)) = key {
            s.push_str(pin);
            s.push('\n');
            s.push_str(key);
            s.push('\n');
        }
        s.push_str(&d.id);
        s.push('\n');
        s
    }
    fn identifier(&self, c: &Catalog) -> Result<String> {
        Ok(hash(bytes(&(
            PROFILE,
            &self.ranges,
            self.rows,
            self.overlay,
            &c.listing,
            hash(bytes(&c.inventory)?),
            self.targets(c)?,
            option_env!("SWARM_HOST_SHA256"),
        ))?))
    }
    fn probe(&self, c: &Catalog, stop: &AtomicBool) -> Result<[Probe; 2]> {
        let targets = self.targets(c)?;
        capacity()?;
        let pins = parallel(stop, |i| {
            exchange_scoped(
                "access-grid-probe",
                &c.display,
                self.input(i, targets[i], &c.display, None),
                stop,
                2,
            )
        })?;
        self.regions(c, &pins)?;
        Ok(pins)
    }
    fn regions(&self, c: &Catalog, pins: &[Probe; 2]) -> Result<[Region; 2]> {
        let targets = self.targets(c)?;
        let area = |i: usize| -> Result<Region> {
            let p = &pins[i];
            check(
                p.target == targets[i].id
                    && p.slot == i
                    && digest(&p.pin)
                    && p.cells.len() == self.rows,
            )?;
            let [x, y, w, _] = p.cells[0];
            let mut bottom = y;
            for &[left, top, width, h] in &p.cells {
                check(
                    left == x
                        && width == w
                        && top >= bottom
                        && (16..=65535).contains(&width)
                        && (8..=65535).contains(&h),
                )?;
                bottom = top.checked_add(h).ok_or(INVALID)?;
                let right = x.checked_add(width - 1).ok_or(INVALID)?;
                check(c.display.contains(x, top) && c.display.contains(right, bottom - 1))?;
            }
            Ok(Region {
                request: self.ranges[i].clone(),
                area: [x, y, w, bottom.checked_sub(y).ok_or(INVALID)?],
            })
        };
        let a = area(0)?;
        let b = area(1)?;
        let [x, y, w, h] = a.area;
        let [u, v, s, t] = b.area;
        check(
            pins[0].pin != pins[1].pin
                && (x as i64 + w as i64 <= u as i64
                    || u as i64 + s as i64 <= x as i64
                    || y as i64 + h as i64 <= v as i64
                    || v as i64 + t as i64 <= y as i64),
        )?;
        Ok([a, b])
    }
}
impl Pending {
    fn expiry(&self, c: &Catalog) -> u64 {
        self.lifetime.expires.min(c.lifetime.expires)
    }
    fn manifest(&self, c: &Catalog) -> Result<Vec<u8>> {
        self.lifetime.check()?;
        self.pair.regions(c, &self.pins)?;
        bytes(
            &json!({"schema":PROFILE,"run":self.run,"display":c.display,"request":self.pair.identifier(c)?,
            "probe":self.anchor,"regions":hash(bytes(&self.pins)?),"expires_utc_ms":self.expiry(c),
            "rows":self.pair.rows,"overlay":self.pair.overlay,"companion":option_env!("SWARM_HOST_SHA256")}),
        )
    }
    fn confirm(&self, c: &Catalog, base: &Path, approval: &str) -> Result<Vec<u8>> {
        let raw = self.manifest(c)?;
        if hash(&raw) != approval {
            return Err(STALE.into());
        }
        let dir = base.join(format!("access-{}", self.anchor.run));
        directory(&dir)?;
        check(read_output(&dir.join("anchor.json"), 4096)? == bytes(&self.anchor)?)?;
        let order = bytes(&(
            "windows.uia.read.v1",
            &self.anchor.run,
            "grid.probe",
            &c.display,
            self.pair.identifier(c)?,
        ))?;
        check(read_output(&dir.join("plan.json"), 65536)? == order)?;
        let steps = verify(
            &read_output(&dir.join("receipts.jsonl"), 65536)?,
            &self.anchor,
        )?;
        check(
            steps.len() == 2
                && steps[1].plan_hash == hash(order)
                && steps[1].tool_invocations == ["grid.probe"]
                && steps[1].status == "observed"
                && steps[1].post_state_hash == hash(bytes(&self.pins)?),
        )?;
        Ok(raw)
    }
}
fn qpc(f: unsafe extern "system" fn(*mut i64) -> i32) -> Result<u64> {
    let mut n = 0i64;
    // SAFETY: QPC and frequency each write one 64-bit counter to a live variable.
    if unsafe { f(&mut n) } == 0 || n <= 0 {
        return Err(INVALID.into());
    }
    Ok(n as u64)
}
#[link(name = "kernel32")]
extern "system" {
    fn QueryPerformanceCounter(n: *mut i64) -> i32;
    fn QueryPerformanceFrequency(n: *mut i64) -> i32;
}
fn compare(p: &Pending, wires: [Wire; 2], begin: u64, end: u64, hz: u64) -> Result<Comparison> {
    let first = wires[0].start_tick.min(wires[1].start_tick);
    check(hz > 0 && begin <= first && first <= end && (end - begin) as u128 <= 30 * hz as u128)?;
    let offset = |stamp: u64| -> u64 { ((stamp - first) as u128 * 1_000_000 / hz as u128) as u64 };
    let rows = p.pair.rows;
    let lane = |i: usize| -> Result<Lane> {
        let w = &wires[i];
        let pin = &p.pins[i];
        check(
            w.slot == i
                && w.target == pin.target
                && w.pin == pin.pin
                && w.cells == pin.cells
                && w.overlay == p.pair.overlay
                && w.hz == hz
                && w.start_tick <= w.end_tick
                && w.end_tick <= end
                && (w.end_tick - w.start_tick) as u128 * 1000 <= 14500 * hz as u128
                && w.macs.len() == rows
                && w.macs.iter().all(|v| digest(v))
                && w.macs.iter().collect::<HashSet<_>>().len() == rows
                && w.total.unsigned_abs() <= rows as u64 * MAX as u64
                && w.marked.len() <= rows.min(6)
                && (w.overlay || w.marked.is_empty()),
        )?;
        let millis = |t: u64| ((t - w.start_tick) as u128 * 1000 / hz as u128) as u64;
        let mut prior = 0;
        let mut last = millis(w.end_tick);
        for m in &w.marked {
            check(
                m.offset > prior
                    && m.offset <= rows
                    && (last..=millis(end).min(14500)).contains(&m.elapsed_ms),
            )?;
            let [x, y, width, h] = w.cells[m.offset - 1];
            check(m.x == x + width / 2 && m.y == y + h / 2)?;
            prior = m.offset;
            last = m.elapsed_ms;
        }
        Ok(Lane {
            slot: i,
            start_us: offset(w.start_tick),
            end_us: offset(w.end_tick),
            marked: w.marked.clone(),
        })
    };
    let lanes = [lane(0)?, lane(1)?];
    let overlap_us = lanes[0]
        .end_us
        .min(lanes[1].end_us)
        .saturating_sub(lanes[0].start_us.max(lanes[1].start_us));
    let differences = (0..rows)
        .filter_map(|i| (wires[0].macs[i] != wires[1].macs[i]).then_some(i + 1))
        .collect::<Vec<_>>();
    let delta = wires[0].total.checked_sub(wires[1].total).ok_or(INVALID)?;
    check(
        delta.unsigned_abs() <= 2 * MAX as u64 * differences.len() as u64
            && (differences.len() != 1 || delta != 0),
    )?;
    Ok(Comparison {
        rows,
        equal: differences.is_empty(),
        differences,
        delta_minor: delta.to_string(),
        lanes,
        overlap_us,
    })
}

#[tauri::command]
pub async fn grid_preview(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    left: Range,
    right: Range,
    rows: usize,
    overlay: bool,
) -> Result<Preview> {
    work(state, move |t, stop| {
        let c = std::mem::take(&mut t.access).catalog.ok_or(STALE)?;
        let operation = (|| {
            c.current(&t.displays)?;
            let pair = Pair {
                ranges: [left, right],
                rows,
                overlay,
            };
            let target = pair.identifier(&c)?;
            let (pins, anchor) = read_receipt(&app, "grid.probe", &c.display, &target, || {
                permissions::approve(
                    &app,
                    "Inspect selected grid positions?",
                    &pair.prompt(&c, false)?,
                    stop,
                )?;
                c.current(&t.displays)?;
                let pins = pair.probe(&c, stop)?;
                active(stop)?;
                c.current(&t.displays)?;
                Ok(pins)
            })?;
            let p = Pending {
                pair,
                pins,
                run: token(),
                lifetime: Lifetime::new(60000)?,
                anchor,
            };
            let preview = Preview {
                run: p.run.clone(),
                approval: hash(p.manifest(&c)?),
                expires_utc_ms: p.expiry(&c),
                rows,
                overlay,
                regions: p.pair.regions(&c, &p.pins)?,
                anchor: p.anchor.clone(),
            };
            active(stop)?;
            t.access.grid = Some(p);
            Ok(preview)
        })();
        t.access.catalog = Some(c);
        operation
    })
    .await
}

#[tauri::command]
pub async fn grid_compare(
    app: tauri::AppHandle,
    state: tauri::State<'_, Session>,
    approval: String,
) -> Result<Report> {
    work(state, move |t, stop| {
        let old = std::mem::take(&mut t.access);
        let (c, p) = (old.catalog.ok_or(STALE)?, old.grid.ok_or(STALE)?);
        let base = root(&app)?;
        c.current(&t.displays)?;
        let plan = p.confirm(&c, &base, &approval)?;
        let mut audit = Audit::new(&base, &p.run, &plan)?;
        check(audit.chain.anchor.public_key == p.anchor.public_key)?;
        audit.policy = hash(bytes(&(
            PROFILE,
            "two-independent-pins",
            "read-only-visible",
            "no-input",
            option_env!("SWARM_HOST_SHA256"),
        ))?);
        audit.step("grid.review", "prepared", approval.clone())?;
        let observations = (|| {
            permissions::approve(
                &app,
                "Compare two numeric ranges?",
                &p.pair.prompt(&c, true)?,
                stop,
            )?;
            c.current(&t.displays)?;
            if p.pair.probe(&c, stop)? != p.pins {
                return Err(STALE.into());
            }
            c.current(&t.displays)?;
            check(
                p.confirm(&c, &base, &approval)? == plan
                    && read_output(&audit.dir.join("plan.json"), 65536)? == plan,
            )?;
            let targets = p.pair.targets(&c)?;
            let key = Zeroizing::new(hex::encode(*Zeroizing::new(rand::random::<[u8; 32]>())));
            let hz = qpc(QueryPerformanceFrequency)?;
            let begin = qpc(QueryPerformanceCounter)?;
            let wires = parallel(stop, |i| {
                exchange_scoped(
                    "access-grid-read",
                    &c.display,
                    p.pair.input(
                        i,
                        targets[i],
                        &c.display,
                        Some((&p.pins[i].pin, key.as_str())),
                    ),
                    stop,
                    2,
                )
            })?;
            let end = qpc(QueryPerformanceCounter)?;
            c.current(&t.displays)?;
            check(p.confirm(&c, &base, &approval)? == plan)?;
            active(stop)?;
            compare(&p, wires, begin, end, hz)
        })();
        let result = match observations {
            Ok(value) => value,
            Err(e) => {
                audit.step("grid.blocked", "blocked", hash("no comparison"))?;
                audit.finish()?;
                return Err(e);
            }
        };
        for lane in &result.lanes {
            audit.step(
                &format!("grid.reader.{}", lane.slot),
                "observed",
                hash(bytes(lane)?),
            )?;
        }
        let raw = bytes(&result)?;
        let path = audit.dir.join("comparison.json");
        create(&path, &raw)?;
        active(stop)?;
        check(read_output(&path, 16384)? == raw)?;
        audit.step("grid.compare", "verified", hash(&raw))?;
        Ok(Report {
            anchor: audit.finish()?,
            result,
        })
    })
    .await
}
