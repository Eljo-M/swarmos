// SPDX-License-Identifier: MIT
//! Parse replies as untrusted observations. The host supplies viewport, step
//! order, expected target and exact comparison value from the approved plan.
use super::*;

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
struct Sample {
    elapsed_ms: u64,
    #[serde(deserialize_with = "Option::deserialize")]
    point: Option<[u32; 2]>,
    #[serde(deserialize_with = "Option::deserialize")]
    image: Option<String>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct Row {
    pub op: String,
    pub id: String,
    pub ok: bool,
    pub actual_hash: Option<String>,
    #[serde(rename = "box")]
    pub bounds: Option<[u32; 4]>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Observation {
    ok: bool,
    code: String,
    step: Option<usize>,
    assets: [String; 3],
    results: Vec<Row>,
    elapsed_ms: u64,
    image: Option<String>,
    replay: Vec<Sample>,
}

#[derive(Serialize, Deserialize, Clone, Debug)]
#[serde(deny_unknown_fields)]
pub(super) struct View {
    pub slot: usize,
    width: u32,
    height: u32,
    pub code: String,
    pub step: Option<usize>,
    pub results: Vec<Row>,
    elapsed_ms: u64,
    image: Option<String>,
    // Full bytes belong to the signed seat artifact. Send them over IPC only
    // after a separate explicit request and a fresh check of every commitment.
    #[serde(skip_serializing_if = "Option::is_none")]
    replay: Option<Vec<Sample>>,
}

fn screenshot(data: &str, width: u32, height: u32) -> Result<()> {
    check(data.len() <= 655360)?;
    let file = STANDARD.decode(data).map_err(|_| BAD)?;
    check(file.len() <= 480 * 1024 && STANDARD.encode(&file) == data)?;
    raster::verify_png(&file, [width, height])
}

impl View {
    pub fn decode(slot: usize, draft: &Draft, raw: &[u8]) -> Result<Self> {
        let [width, height] = *VIEWS.get(slot).ok_or(BAD)?;
        check(raw.len() <= 2_000_000)?;
        let o: Observation = serde_json::from_slice(raw).map_err(|_| BAD)?;
        check(o.assets == draft.hashes() && o.ok == (o.code == "pass"))?;
        let view = Self {
            slot,
            width,
            height,
            code: o.code,
            step: o.step,
            results: o.results,
            elapsed_ms: o.elapsed_ms,
            image: o.image,
            replay: Some(o.replay),
        };
        view.validate(slot, draft)?;
        Ok(view)
    }
    pub fn passed(&self) -> bool {
        self.code == "pass"
    }
    pub fn has_recording(&self) -> bool {
        self.replay
            .as_ref()
            .is_some_and(|r| r.len() == self.results.len())
            && !self.suppressed()
    }
    pub fn omit_recording(&mut self) {
        self.replay = None;
    }
    fn suppressed(&self) -> bool {
        matches!(
            self.code.as_str(),
            "script" | "blocked" | "assets" | "timeout"
        )
    }
    fn check_recording(&self) -> Result<()> {
        let samples = self.replay.as_ref().ok_or(BAD)?;
        if self.suppressed() {
            return check(samples.is_empty() && self.image.is_none());
        }
        check(samples.len() == self.results.len())?;
        let mut previous = 0;
        for (sample, row) in samples.iter().zip(&self.results) {
            check((previous..=self.elapsed_ms).contains(&sample.elapsed_ms))?;
            previous = sample.elapsed_ms;
            if let Some([cx, cy]) = sample.point {
                let [x, y, w, h] = row.bounds.ok_or(BAD)?;
                check(
                    row.ok
                        && row.op == "click"
                        && (x..x + w).contains(&cx)
                        && (y..y + h).contains(&cy),
                )?;
            }
            if let Some(data) = &sample.image {
                check(row.bounds.is_some() && data.len() <= 131_072)?;
                screenshot(data, self.width, self.height)?;
            }
        }
        Ok(())
    }
    pub fn status(&self) -> &'static str {
        if self.passed() {
            "verified"
        } else {
            "failed"
        }
    }
    pub fn validate(&self, slot: usize, draft: &Draft) -> Result<()> {
        check(
            self.slot == slot
                && VIEWS.get(slot) == Some(&[self.width, self.height])
                && self.elapsed_ms <= 25_000
                && self.results.len() <= draft.steps.len(),
        )?;
        let reason = self.code.as_str();
        match self.step {
            None if self.passed() => check(self.results.len() == draft.steps.len())?,
            None => check(matches!(
                reason,
                "script" | "blocked" | "assets" | "timeout"
            ))?,
            Some(n) => {
                check(
                    matches!(
                        reason,
                        "missing" | "ambiguous" | "hidden" | "unsupported" | "timeout" | "mismatch"
                    ) && n < draft.steps.len()
                        && self.results.len() == n + 1,
                )?;
            }
        }
        for (idx, row) in self.results.iter().enumerate() {
            let spec = &draft.steps[idx];
            check(row.op == spec.op && row.id == spec.id && row.ok == (Some(idx) != self.step))?;
            if let Some([x, y, w, h]) = row.bounds {
                check(
                    w > 0
                        && h > 0
                        && x < self.width
                        && y < self.height
                        && w <= self.width - x
                        && h <= self.height - y,
                )?;
            } else {
                check(!row.ok && reason != "mismatch")?;
            }
            if row.ok && spec.op != "click" {
                check(row.actual_hash.as_deref() == Some(hash(&spec.text).as_str()))?;
            } else if !row.ok && reason == "mismatch" {
                let observed = row.actual_hash.as_deref().ok_or(BAD)?;
                check(spec.op != "click" && hex_id(observed, 64) && observed != hash(&spec.text))?;
            } else {
                check(row.actual_hash.is_none())?;
            }
        }
        self.check_recording()?;
        if let Some(image) = self.image.as_ref() {
            screenshot(image, self.width, self.height)?;
        }
        Ok(())
    }
}

#[derive(Serialize)]
struct Event {
    step: usize,
    op: String,
    id: String,
    ok: bool,
    #[serde(rename = "box")]
    bounds: Option<[u32; 4]>,
    #[serde(flatten)]
    sample: Sample,
}

#[derive(Serialize)]
struct Timeline {
    slot: usize,
    width: u32,
    height: u32,
    elapsed_ms: u64,
    events: Vec<Event>,
}

#[derive(Serialize)]
pub struct Replay {
    version: u8,
    anchor: Anchor,
    plan_hash: String,
    draft_hash: String,
    policy: String,
    seats: [Timeline; 2],
}

pub(super) fn available(views: &[View; 2]) -> bool {
    views.iter().all(View::has_recording) && views.iter().any(|v| !v.results.is_empty())
}

pub(super) fn recording(base: &Path, pin: &Pin) -> Result<Replay> {
    let (draft, views) = journal::load(base, pin)?;
    check(available(&views))?;
    let seats = views.map(|v| {
        let events = v
            .results
            .into_iter()
            .zip(v.replay.unwrap_or_default())
            .enumerate()
            .map(|(step, (row, sample))| Event {
                step,
                op: row.op,
                id: row.id,
                ok: row.ok,
                bounds: row.bounds,
                sample,
            })
            .collect();
        Timeline {
            slot: v.slot,
            width: v.width,
            height: v.height,
            elapsed_ms: v.elapsed_ms,
            events,
        }
    });
    Ok(Replay {
        version: 1,
        anchor: pin.anchor.clone(),
        plan_hash: pin.plan_hash.clone(),
        draft_hash: hash(bytes(&draft)?),
        policy: guest::project_policy()?,
        seats,
    })
}
