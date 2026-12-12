// SPDX-License-Identifier: MIT
use super::*;
use std::io::Cursor;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields, tag = "stage", rename_all = "lowercase")]
enum Phase {
    Loaded {
        title: String,
    },
    Interaction {
        x: u32,
        y: u32,
    },
    Checked {
        begin_ns: u64,
        end_ns: u64,
        overflow: u32,
        baseline: Option<u32>,
        changed: Option<u32>,
        document_hash: String,
        assets: usize,
    },
}
#[derive(Serialize, Clone)]
pub(super) struct Step<'a> {
    run: &'a str,
    slot: usize,
    stage: &'static str,
    viewport: [u32; 2],
    elapsed_ms: u64,
    png: &'a str,
    #[serde(skip_serializing_if = "Option::is_none")]
    x: Option<u32>,
    #[serde(skip_serializing_if = "Option::is_none")]
    y: Option<u32>,
}
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Wire {
    us: u64,
    png: String,
    hash: String,
    phase: Phase,
}
#[derive(Default)]
pub(super) struct State {
    title: String,
    last: u64,
    begin: u64,
    end: u64,
    result: Option<Seat>,
}

fn count([w, d]: [u16; 2], plate: [u32; 2]) -> u32 {
    let fit = |x: u16, y: u16| (plate[0] - 7) / (x as u32 + 3) * ((plate[1] - 7) / (y as u32 + 3));
    fit(w, d).max(fit(d, w))
}
fn png(data: &str, expected: &str, size: [u32; 2]) -> Result<Vec<u8>> {
    let raw = STANDARD.decode(data).map_err(|_| BAD)?;
    if raw.len() > 1024 * 1024 || hash(&raw) != expected {
        return Err(BAD.into());
    }
    let reader = image::ImageReader::with_format(Cursor::new(&raw), image::ImageFormat::Png);
    if reader.into_dimensions().map_err(|_| BAD)? != (size[0], size[1]) {
        return Err(BAD.into());
    }
    image::load_from_memory_with_format(&raw, image::ImageFormat::Png).map_err(|_| BAD)?;
    Ok(raw)
}

impl State {
    pub(super) fn observe(
        &mut self,
        source: &Source,
        slot: usize,
        stage: usize,
        line: &[u8],
        dir: &Path,
        run: &str,
        emit: &impl Fn(Step<'_>),
    ) -> Result<(String, String)> {
        let Wire {
            us,
            png: image,
            hash: frame_hash,
            phase,
        } = serde_json::from_slice(line).map_err(|_| BAD)?;
        if us == 0 || us < self.last || us > 20_000_000 {
            return Err(BAD.into());
        }
        let viewport = VIEWS[slot];
        let [width, height] = viewport;
        let data = png(&image, &frame_hash, viewport)?;
        let (action, point) = match (stage, &phase) {
            (1, Phase::Loaded { title })
                if !title.trim().is_empty()
                    && title.chars().count() <= 240
                    && !title.chars().any(char::is_control) =>
            {
                self.title = title.clone();
                ("loaded", None)
            }
            (2, Phase::Interaction { x, y }) if *x < width && *y < height => {
                ("interaction", Some((*x, *y)))
            }
            (
                3,
                Phase::Checked {
                    begin_ns,
                    end_ns,
                    overflow,
                    baseline,
                    changed,
                    document_hash,
                    assets,
                },
            ) if *begin_ns > 0
                && begin_ns < end_ns
                && (end_ns - begin_ns) / 1000 <= us
                && *overflow <= 100_000
                && *assets == source.data.len()
                && *document_hash == source.document_hash() =>
            {
                let mut checks = vec!["Heading visible".to_string()];
                let mut issues = vec![];
                if *overflow == 0 {
                    checks.push("Fits the viewport width".into());
                } else {
                    issues.push(format!("Content extends {overflow} px past the viewport."));
                }
                if let Some(part) = source.part {
                    let original = count(part, [256, 256]);
                    let (field, plate) = if slot == 0 {
                        ("width to 300 mm", [300, 256])
                    } else {
                        ("depth to 220 mm", [256, 220])
                    };
                    let expected = count(part, plate);
                    if *baseline != Some(original) || *changed != Some(expected) {
                        return Err(
                            "The browser result did not match the independent layout calculation."
                                .into(),
                        );
                    }
                    checks.push(format!(
                        "Set {field}. The calculated count went from {original} to {expected}."
                    ));
                    checks.push("Loaded the three signed project assets".into());
                } else {
                    if baseline.is_some() || changed.is_some() {
                        return Err(BAD.into());
                    }
                    checks.push(
                        if slot == 0 {
                            "Checked the end of the page"
                        } else {
                            "Checked the start of the page"
                        }
                        .into(),
                    );
                    checks.push("Static page with no active controls".into());
                }
                self.begin = *begin_ns;
                self.end = *end_ns;
                self.result = Some(Seat {
                    slot,
                    width,
                    height,
                    title: self.title.clone(),
                    document_hash: document_hash.clone(),
                    checks,
                    issues,
                    png: image.clone(),
                    hash: frame_hash.clone(),
                    elapsed_ms: us / 1000,
                });
                ("checked", None)
            }
            _ => return Err(BAD.into()),
        };
        let name = format!("{slot}-{action}");
        let file = dir.join(format!("{name}.png"));
        create(&file, &data)?;
        if read_output(&file, 1024 * 1024)? != data {
            return Err(BAD.into());
        }
        let descriptor = bytes(&(1, slot, viewport, us, &frame_hash, &phase))?;
        let receipt = dir.join(format!("{name}.json"));
        create(&receipt, &descriptor)?;
        if read_output(&receipt, 8192)? != descriptor {
            return Err(BAD.into());
        }
        self.last = us;
        emit(Step {
            run,
            slot,
            stage: action,
            viewport,
            elapsed_ms: us / 1000,
            png: &image,
            x: point.map(|p| p.0),
            y: point.map(|p| p.1),
        });
        Ok((format!("browser.{slot}.{action}"), hash(descriptor)))
    }
}

pub(super) fn finish([a, b]: [State; 2]) -> Result<(Vec<Seat>, u64)> {
    let overlap = a.end.min(b.end).saturating_sub(a.begin.max(b.begin));
    let x = a.result.ok_or(BAD)?;
    let y = b.result.ok_or(BAD)?;
    if x.title != y.title {
        return Err(BAD.into());
    }
    Ok((vec![x, y], overlap / 1_000_000))
}
