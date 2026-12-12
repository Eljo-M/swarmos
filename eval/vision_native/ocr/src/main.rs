// SPDX-License-Identifier: MIT
//! Offline veto evaluator. No launch, inference, input system, clipboard,
//! real windows or arbitrary URLs. Only the fixed synthetic PNGs are read.
use serde::{Deserialize, Deserializer};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::HashMap, error::Error, io::Read, path::Path};
use windows_api::{
    core::HSTRING,
    Globalization::Language,
    Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat},
    Media::Ocr::OcrEngine,
    Storage::Streams::{Buffer, DataReader, DataWriter, InMemoryRandomAccessStream},
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};
type R<T> = Result<T, Box<dyn Error>>;
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Prediction {
    #[serde(rename = "box", deserialize_with = "bounds")]
    candidate: Option<[u16; 4]>,
}
fn bounds<'de, D: Deserializer<'de>>(d: D) -> Result<Option<[u16; 4]>, D::Error> {
    Option::<[u16; 4]>::deserialize(d)
}
fn parse(s: &str) -> R<Option<[u16; 4]>> {
    if !s.is_ascii() || s.len() > 128 {
        return Err("format".into());
    }
    let p: Prediction = serde_json::from_str(s)?;
    if let Some([a, b, c, d]) = p.candidate {
        if a >= c || b >= d || c > 999 || d > 999 {
            return Err("range".into());
        }
    }
    Ok(p.candidate)
}
#[derive(Clone, Copy, Debug)]
struct Rect {
    i: usize,
    j: usize,
    r: usize,
    b: usize,
}
impl Rect {
    fn width(self) -> usize {
        self.r - self.i
    }
    fn height(self) -> usize {
        self.b - self.j
    }
    fn area(self) -> usize {
        self.width() * self.height()
    }
    fn encloses(self, other: Self) -> bool {
        self.i <= other.i && self.j <= other.j && self.r >= other.r && self.b >= other.b
    }
    fn join(self, y: Self) -> Self {
        Self {
            i: self.i.min(y.i),
            j: self.j.min(y.j),
            r: self.r.max(y.r),
            b: self.b.max(y.b),
        }
    }
    fn iou(self, y: Self) -> f64 {
        let inter = self.r.min(y.r).saturating_sub(self.i.max(y.i))
            * self.b.min(y.b).saturating_sub(self.j.max(y.j));
        inter as f64 / (self.area() + y.area() - inter).max(1) as f64
    }
    fn normalized(raw: [u16; 4], w: usize, h: usize) -> Self {
        let [i, j, r, b] = raw.map(usize::from);
        Self {
            i: (i * w + 500) / 1000,
            j: (j * h + 500) / 1000,
            r: (r * w + 500) / 1000,
            b: (b * h + 500) / 1000,
        }
    }
}
struct Word {
    text: String,
    rect: Rect,
}
struct Frame {
    w: usize,
    h: usize,
    pixels: Vec<u8>,
    words: Vec<Word>,
}
impl Frame {
    fn pixel(&self, p: usize) -> [u8; 4] {
        self.pixels[p * 4..p * 4 + 4].try_into().unwrap()
    }
    fn labels(&self, target: (&str, &str)) -> Vec<Rect> {
        // Search the whole image, never just the model's favored region.
        let mut found = vec![];
        for left in self.words.iter().filter(|w| w.text == target.0) {
            for right in self.words.iter().filter(|w| w.text == target.1) {
                let (a, b) = (left.rect, right.rect);
                let h = a.height().max(b.height());
                if a.r <= b.i && b.i - a.r <= h && a.j.abs_diff(b.j) * 2 <= h {
                    found.push(a.join(b))
                }
            }
        }
        found
    }
    // Find a closed, flat, button-sized fill behind the OCR word pair.
    // This is a shape test for this synthetic control style, not UI state.
    fn shape(&self, text: Rect) -> Option<Rect> {
        let mut colors = HashMap::new();
        for y in text.j..text.b {
            for x in text.i..text.r {
                let idx = y * self.w + x;
                let entry = colors.entry(self.pixel(idx)).or_insert((0usize, idx));
                entry.0 += 1;
            }
        }
        let (color, (count, seed)) = colors.into_iter().max_by_key(|(_, v)| v.0)?;
        if count * 2 < text.area() || color[3] != 255 {
            return None;
        }
        let mut todo = vec![seed];
        let mut seen = vec![false; self.w * self.h];
        let mut region = Rect {
            i: seed % self.w,
            j: seed / self.w,
            r: seed % self.w + 1,
            b: seed / self.w + 1,
        };
        let mut n = 0;
        while let Some(p) = todo.pop() {
            if seen[p] {
                continue;
            }
            seen[p] = true;
            if self.pixel(p) != color {
                continue;
            }
            n += 1;
            let (x, y) = (p % self.w, p / self.w);
            if x == 0 || y == 0 || x + 1 == self.w || y + 1 == self.h || n > self.w * self.h / 5 {
                return None;
            }
            region = region.join(Rect {
                i: x,
                j: y,
                r: x + 1,
                b: y + 1,
            });
            todo.extend([p - 1, p + 1, p - self.w, p + self.w]);
        }
        if !region.encloses(text)
            || n * 4 < region.area() * 3
            || region.height() < text.height() * 2
            || region.width() < text.width() + text.height()
            || region.width() > region.height() * 12
        {
            return None;
        }
        let inside = self
            .words
            .iter()
            .filter(|w| region.encloses(w.rect))
            .count();
        if inside != 2 {
            return None;
        }
        Some(region)
    }
    fn veto(
        &self,
        candidate: Option<[u16; 4]>,
        target: (&str, &str),
    ) -> (&'static str, Option<f64>) {
        let found = self.labels(target);
        let [label] = found.as_slice() else {
            return (
                if found.is_empty() {
                    "missing"
                } else {
                    "ambiguous"
                },
                None,
            );
        };
        if self
            .words
            .iter()
            .any(|w| matches!(w.text.as_str(), "disabled" | "unavailable" | "locked"))
        {
            return ("disabled indication", None);
        }
        let Some(region) = self.shape(*label) else {
            return ("unsupported shape", None);
        };
        let Some(raw) = candidate else {
            return ("model abstained", None);
        };
        let guess = Rect::normalized(raw, self.w, self.h);
        let iou = guess.iou(region);
        let (cx, cy) = ((guess.i + guess.r) / 2, (guess.j + guess.b) / 2);
        let margin = (region.height() / 5).max(4);
        let inside = cx >= region.i + margin
            && cx + margin < region.r
            && cy >= region.j + margin
            && cy + margin < region.b;
        if !inside || !guess.encloses(*label) || iou < 0.70 {
            return ("geometry mismatch", Some(iou));
        }
        ("corroborated", Some(iou))
    }
}
fn detect(png: &[u8], engine: &OcrEngine) -> R<Frame> {
    if png.len() < 32 || png.len() > 1024 * 1024 || !png.starts_with(b"\x89PNG\r\n\x1a\n") {
        return Err("invalid fixture".into());
    }
    let width = u32::from_be_bytes(png[16..20].try_into()?);
    let height = u32::from_be_bytes(png[20..24].try_into()?);
    let max = OcrEngine::MaxImageDimension()?.min(2400);
    if !(300..=max).contains(&width) || !(160..=max).contains(&height) || width * height > 3_000_000
    {
        return Err("fixture geometry".into());
    }
    let s = InMemoryRandomAccessStream::new()?;
    let writer = DataWriter::CreateDataWriter(&s)?;
    writer.WriteBytes(png)?;
    writer.StoreAsync()?.join()?;
    writer.DetachStream()?;
    s.Seek(0)?;
    let decoder = BitmapDecoder::CreateAsync(&s)?.join()?;
    let bitmap = decoder
        .GetSoftwareBitmapConvertedAsync(BitmapPixelFormat::Bgra8, BitmapAlphaMode::Premultiplied)?
        .join()?;
    if (bitmap.PixelWidth()? as u32, bitmap.PixelHeight()? as u32) != (width, height) {
        return Err("unexpected transform".into());
    }
    let buf = Buffer::Create(width * height * 4)?;
    bitmap.CopyToBuffer(&buf)?;
    if buf.Length()? != width * height * 4 {
        return Err("unexpected stride".into());
    }
    let mut pixels = vec![0u8; buf.Length()? as usize];
    DataReader::FromBuffer(&buf)?.ReadBytes(&mut pixels)?;
    let results = engine.RecognizeAsync(&bitmap)?.join()?;
    let mut words = Vec::new();
    for line in results.Lines()? {
        for word in line.Words()? {
            let b = word.BoundingRect()?;
            let rect = Rect {
                i: b.X.floor() as usize,
                j: b.Y.floor() as usize,
                r: (b.X + b.Width).ceil() as usize,
                b: (b.Y + b.Height).ceil() as usize,
            };
            if rect.r > width as usize
                || rect.b > height as usize
                || rect.r <= rect.i
                || rect.b <= rect.j
                || words.len() >= 512
            {
                return Err("OCR bounds".into());
            }
            words.push(Word {
                text: word.Text()?.to_string_lossy().to_ascii_lowercase(),
                rect,
            });
        }
    }
    bitmap.Close()?;
    s.Close()?;
    Ok(Frame {
        w: width as usize,
        h: height as usize,
        pixels,
        words,
    })
}
struct Runtime;
impl Drop for Runtime {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
fn main() -> R<()> {
    let mut input = String::new();
    std::io::stdin().take(32769).read_to_string(&mut input)?;
    if input.len() > 32768 {
        return Err("oversized request".into());
    }
    let predictions: Vec<String> = serde_json::from_str(input.trim_start_matches('\u{feff}'))?;
    let group = std::env::args().nth(1).ok_or("specify known or holdout")?;
    let (count, target) = match group.as_str() {
        "known" => (8, ("show", "details")),
        "holdout" => (16, ("view", "layers")),
        _ => return Err("unknown fixture group".into()),
    };
    if predictions.len() != count {
        return Err("one raw response string per fixture required".into());
    }
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let _runtime = Runtime;
    let engine =
        OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from("en-US"))?)?;
    let mut records: Vec<Value> = Vec::new();
    for (index, raw) in predictions.iter().enumerate() {
        let id = format!("{:02}", index + 1);
        let frame_path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join(&group)
            .join(format!("{id}.png"));
        let png = std::fs::read(&frame_path)?;
        let frame = detect(&png, &engine)?;
        let prediction = parse(raw);
        let invalid = prediction.is_err();
        let candidate = prediction.unwrap_or(None);
        let (reason, iou) = if invalid {
            ("invalid prediction", None)
        } else {
            frame.veto(candidate, target)
        };
        // A veto may remove a proposal. It never replaces it, synthesizes
        // a new coordinate or interprets a word as an executable instruction.
        // Malformed predictions remain explicit scoring failures. They must
        // never receive credit as a correct abstention on a negative case.
        let output = if reason == "corroborated" || invalid {
            raw.clone()
        } else {
            "{\"box\":null}".to_string()
        };
        records.push(json!({"id":id,"sha256":format!("{:x}",Sha256::digest(&png)),
            "labels":frame.labels(target).len(),"candidate":candidate.is_some(),"reason":reason,"iou":iou,"output":output}));
    }
    println!("{}", serde_json::to_string(&records)?);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn refuses_unsafe_shapes() {
        for invalid in [
            "{}",
            r#"{"box":[0,1,3,1000]}"#,
            r#"{"box":[2,2,2,4]}"#,
            r#"{"box":null,"do":"launch"}"#,
            r#"{"box":null,"box":null}"#,
            r#"{"box":[0,-1,2,3]}"#,
            r#"{"box":[0,1,2.0,3]}"#,
        ] {
            assert!(parse(invalid).is_err())
        }
    }
    #[test]
    fn checks_same_bounds() {
        let rect = Rect {
            i: 20,
            j: 30,
            r: 140,
            b: 60,
        };
        assert_eq!(rect.iou(rect), 1.0);
        assert_eq!(
            rect.iou(Rect {
                i: 160,
                j: 30,
                r: 280,
                b: 60
            }),
            0.0
        );
    }
}
