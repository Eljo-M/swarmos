// SPDX-License-Identifier: MIT
//! Time only the native UIA scan. Process startup, marker presentation and
//! receipt writes never count as overlapping work.
use super::*;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Marked {
    id: String,
    elapsed_ms: u64,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    target: String,
    slot: usize,
    overlay: bool,
    controls: Vec<Item>,
    marked: Vec<Marked>,
    start_tick: u64,
    end_tick: u64,
    hz: u64,
}
#[derive(Serialize)]
struct Marker {
    index: usize,
    elapsed_ms: u64,
    x: i32,
    y: i32,
}
#[derive(Serialize)]
struct Field {
    role: String,
    label: String,
    state: String,
}
#[derive(Serialize)]
pub(super) struct Scan {
    start_us: u64,
    end_us: u64,
    controls: Vec<Field>,
    markers: Vec<Marker>,
}
#[derive(Serialize)]
pub(super) struct Lane {
    pub(super) slot: usize,
    pub(super) scan: Option<Scan>,
}
#[derive(Serialize)]
pub(super) struct Timeline {
    version: u8,
    pub(super) lanes: Vec<Lane>,
    max_pair_overlap_us: u64,
}

#[link(name = "kernel32")]
extern "system" {
    fn QueryPerformanceCounter(value: *mut i64) -> i32;
    fn QueryPerformanceFrequency(value: *mut i64) -> i32;
}
fn qpc(call: unsafe extern "system" fn(*mut i64) -> i32) -> Result<u64> {
    let mut value = 0;
    // SAFETY: both kernel32 APIs write one LARGE_INTEGER into our i64.
    if unsafe { call(&mut value) } == 0 || value <= 0 {
        return Err(INVALID.into());
    }
    Ok(value as u64)
}

pub(super) struct Sample {
    start: u64,
    end: u64,
    hz: u64,
    controls: Vec<Field>,
    markers: Vec<Marker>,
}
fn validate(
    wire: Wire,
    d: &Display,
    lease: (&str, usize, bool),
    begin: u64,
    end: u64,
    hz: u64,
) -> Result<Sample> {
    let Wire {
        target,
        slot,
        overlay,
        controls,
        marked,
        start_tick,
        end_tick,
        hz: frequency,
    } = wire;
    if (target.as_str(), slot, overlay) != lease
        || !digest(&target)
        || hz == 0
        || frequency != hz
        || !(begin..=end).contains(&start_tick)
        || !(start_tick..=end).contains(&end_tick)
        || (end_tick - start_tick) as u128 * 1000 > hz as u128 * 14500
        || marked.len() > 6
        || (!overlay && !marked.is_empty())
    {
        return Err(INVALID.into());
    }
    let controls = checked_controls(controls, d)?;
    let millis = |t: u64| ((t - start_tick) as u128 * 1000 / hz as u128).min(14500) as u64;
    let mut previous = millis(end_tick);
    let mut seen = HashSet::new();
    let mut markers = Vec::new();
    for mark in marked {
        let index = controls
            .iter()
            .position(|c| c.id == mark.id)
            .ok_or(INVALID)?;
        if !seen.insert(index) || !(previous..=millis(end)).contains(&mark.elapsed_ms) {
            return Err(INVALID.into());
        }
        previous = mark.elapsed_ms;
        markers.push(Marker {
            index,
            x: controls[index].x,
            y: controls[index].y,
            elapsed_ms: previous,
        });
    }
    let controls = controls
        .into_iter()
        .map(|c| Field {
            role: c.role,
            label: c.label,
            state: c.state,
        })
        .collect();
    Ok(Sample {
        start: start_tick,
        end: end_tick,
        hz,
        controls,
        markers,
    })
}

pub(super) fn inspect(
    d: &Display,
    slot: usize,
    workers: usize,
    target: &Target,
    overlay: bool,
    stop: &AtomicBool,
) -> Result<Sample> {
    let input = format!("{}\n{slot}\n{}\n{}\n", target.id, u8::from(overlay), d.id);
    let hz = qpc(QueryPerformanceFrequency)?;
    let start = qpc(QueryPerformanceCounter)?;
    let wire = exchange_scoped("access-observe", d, input, stop, workers)?;
    validate(
        wire,
        d,
        (&target.id, slot, overlay),
        start,
        qpc(QueryPerformanceCounter)?,
        hz,
    )
}

fn timeline(samples: Vec<Option<Sample>>) -> Result<Timeline> {
    let origin = samples.iter().flatten().map(|s| s.start).min().unwrap_or(0);
    let mut frequency = None;
    let mut intervals = Vec::new();
    let mut lanes = Vec::new();
    for (slot, sample) in samples.into_iter().enumerate() {
        let scan = if let Some(s) = sample {
            if s.hz == 0
                || s.end < s.start
                || frequency.replace(s.hz).is_some_and(|old| old != s.hz)
            {
                return Err(INVALID.into());
            }
            let offset = |tick: u64| {
                u64::try_from((tick - origin) as u128 * 1_000_000 / s.hz as u128)
                    .map_err(|_| INVALID)
            };
            let (start_us, end_us) = (offset(s.start)?, offset(s.end)?);
            if end_us > 30_000_000 {
                return Err(INVALID.into());
            }
            intervals.push((start_us, end_us));
            Some(Scan {
                start_us,
                end_us,
                controls: s.controls,
                markers: s.markers,
            })
        } else {
            None
        };
        lanes.push(Lane { slot, scan });
    }
    let mut max_pair_overlap_us = 0;
    for (i, &(a, b)) in intervals.iter().enumerate() {
        for &(c, d) in &intervals[..i] {
            max_pair_overlap_us = max_pair_overlap_us.max(b.min(d).saturating_sub(a.max(c)));
        }
    }
    Ok(Timeline {
        version: 1,
        lanes,
        max_pair_overlap_us,
    })
}

pub(super) fn run(
    run: &str,
    leases: &[&Target],
    stop: &AtomicBool,
    inspect: impl Fn(usize, &Target) -> Result<Sample> + Sync,
    emit: impl Fn(Step) + Sync,
) -> Result<Timeline> {
    let epoch = Instant::now();
    let event = |slot, stage| {
        emit(Step {
            run: run.into(),
            slot,
            stage,
            elapsed_ms: epoch.elapsed().as_millis() as u64,
        })
    };
    let worker = |slot, w| {
        if stop.load(Ordering::SeqCst) {
            return None;
        }
        event(slot, "starting");
        match inspect(slot, w) {
            Ok(data) if !stop.load(Ordering::SeqCst) => {
                event(slot, "observed");
                Some(data)
            }
            Err(e) if e == STOP => {
                stop.store(true, Ordering::SeqCst);
                None
            }
            _ => {
                if !stop.load(Ordering::SeqCst) {
                    event(slot, "unavailable")
                };
                None
            }
        }
    };
    let samples = thread::scope(|scope| {
        let mut handles = Vec::new();
        for (slot, &w) in leases.iter().enumerate() {
            let worker = &worker;
            let handle = thread::Builder::new().spawn_scoped(scope, move || worker(slot, w));
            handles.push(handle);
        }
        handles
            .into_iter()
            .map(|h| h.ok()?.join().ok()?)
            .collect::<Vec<_>>()
    });
    if stop.load(Ordering::SeqCst) {
        return Err(STOP.into());
    }
    timeline(samples)
}
#[cfg(test)]
mod tests;
