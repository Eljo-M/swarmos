// SPDX-License-Identifier: MIT
//! Parse replies as untrusted observations. The host supplies viewport, step
//! order, expected target and exact comparison value from the approved plan.
use super::*;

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
        check(raw.len() <= 700_000)?;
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
        };
        view.validate(slot, draft)?;
        Ok(view)
    }
    pub fn passed(&self) -> bool {
        self.code == "pass"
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
        if let Some(image) = self.image.as_ref() {
            check(!matches!(
                reason,
                "script" | "blocked" | "assets" | "timeout"
            ))?;
            screenshot(image, self.width, self.height)?;
        }
        Ok(())
    }
}
