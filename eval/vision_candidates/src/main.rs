// SPDX-License-Identifier: MIT
//! Synthetic proposal extraction. No launch, inference, input system, clipboard,
//! real windows or arbitrary URLs. Only the fixed synthetic PNGs are read.

use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{error::Error, path::Path};
use windows_api::{
    core::HSTRING,
    Globalization::Language,
    Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat, SoftwareBitmap},
    Media::Ocr::OcrEngine,
    Storage::Streams::{Buffer, DataReader, DataWriter, InMemoryRandomAccessStream},
    Win32::System::WinRT::{RoInitialize, RoUninitialize, RO_INIT_MULTITHREADED},
};
type R<T> = Result<T, Box<dyn Error>>;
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

impl Rect {
    fn coords(self) -> [usize; 4] {
        [self.i, self.j, self.r, self.b]
    }
}
fn luma([b, g, r, _]: [u8; 4]) -> f64 {
    let linear = |u: u8| {
        let v = f64::from(u) / 255.;
        if v <= 0.04045 {
            v / 12.92
        } else {
            ((v + 0.055) / 1.055).powf(2.4)
        }
    };
    0.2126 * linear(r) + 0.7152 * linear(g) + 0.0722 * linear(b)
}
impl Frame {
    // Search all components, not only those with recognized text. A missing
    // caption remains a visible uncertainty instead of hiding a duplicate.
    fn components(&self) -> R<Vec<(Rect, [u8; 4])>> {
        let mut out = vec![];
        let mut seen = vec![false; self.w * self.h];
        let mut stack = vec![];
        for seed in 0..seen.len() {
            if seen[seed] {
                continue;
            }
            let color = self.pixel(seed);
            let (x, y) = (seed % self.w, seed / self.w);
            let mut r = Rect {
                i: x,
                j: y,
                r: x + 1,
                b: y + 1,
            };
            seen[seed] = true;
            stack.push(seed);
            let mut size = 0;
            while let Some(p) = stack.pop() {
                size += 1;
                let (x, y) = (p % self.w, p / self.w);
                r = r.join(Rect {
                    i: x,
                    j: y,
                    r: x + 1,
                    b: y + 1,
                });
                let mut visit = |q: usize| {
                    if !seen[q] && self.pixel(q) == color {
                        seen[q] = true;
                        stack.push(q);
                    }
                };
                if x > 0 {
                    visit(p - 1);
                }
                if y > 0 {
                    visit(p - self.w);
                }
                if x + 1 < self.w {
                    visit(p + 1);
                }
                if y + 1 < self.h {
                    visit(p + self.w);
                }
            }
            if r.i == 0 || r.j == 0 || r.r >= self.w || r.b >= self.h || color[3] != 255 {
                continue;
            }
            if r.width() >= 64
                && (24..=220).contains(&r.height())
                && r.width() >= r.height() * 2
                && r.width() <= r.height() * 12
                && size * 4 >= 3 * r.area()
                && size <= self.w * self.h / 4
            {
                if out.len() >= 24
                    || out
                        .iter()
                        .any(|(other, _): &(Rect, [u8; 4])| other.iou(r) > 0.)
                {
                    return Err("unsupported segmentation".into());
                }
                out.push((r, color));
            }
        }
        out.sort_by_key(|(r, _)| (r.j, r.i));
        Ok(out)
    }
    // Second pass OCR uses a contrast-preserving grayscale rendering against
    // white. The raw contrast measurement remains independent of this pass.
    fn crop(&self, r: Rect, bg: [u8; 4], engine: &OcrEngine) -> R<(String, f64)> {
        let base = luma(bg);
        let mut contrast: f64 = 1.0;
        let mut pixels = Vec::with_capacity(4 * r.area());
        for j in r.j..r.b {
            for i in r.i..r.r {
                let original = self.pixel(j * self.w + i);
                let lum = luma(original);
                if (r.i + 5..r.r - 5).contains(&i) && (r.j + 5..r.b - 5).contains(&j) {
                    contrast = contrast.max((base.max(lum) + 0.05) / (base.min(lum) + 0.05));
                }
                let v = (255.0 * (1. - (lum - base).abs() / base.max(1. - base))) as u8;
                pixels.extend([v, v, v, 255]);
            }
        }
        let writer = DataWriter::new()?;
        writer.WriteBytes(&pixels)?;
        let cropped = SoftwareBitmap::CreateCopyFromBuffer(
            &writer.DetachBuffer()?,
            BitmapPixelFormat::Bgra8,
            r.width() as i32,
            r.height() as i32,
        )?;
        let words = engine
            .RecognizeAsync(&cropped)?
            .join()?
            .Text()?
            .to_string_lossy()
            .to_ascii_lowercase();
        cropped.Close()?;
        Ok((words, contrast))
    }
    fn proposals(&self, engine: &OcrEngine) -> R<Vec<Value>> {
        let mut candidates = vec![];
        for (r, bg) in self.components()? {
            let (crop, contrast) = self.crop(r, bg, engine)?;
            let mut inside = self
                .words
                .iter()
                .filter(|w| r.encloses(w.rect))
                .collect::<Vec<_>>();
            inside.sort_by_key(|w| w.rect.i);
            let bounds = inside.iter().map(|w| w.rect).reduce(Rect::join);
            let centered = bounds.is_some_and(|b| {
                (r.i + r.r).abs_diff(b.i + b.r) <= r.width() / 4
                    && (r.j + r.b).abs_diff(b.j + b.b) <= 3 * r.height() / 5
                    && b.height() * 3 <= 2 * r.height()
                    && b.width() + b.height() / 2 < r.width()
            });
            let global = inside
                .iter()
                .map(|w| w.text.as_str())
                .collect::<Vec<_>>()
                .join(" ");
            candidates.push(
                json!({"id":candidates.len()+1,"rect":r.coords(),"global":global,
                      "crop":crop,"centered":centered,"contrast":(contrast*100.).round()/100.}),
            );
        }
        Ok(candidates)
    }
}
fn main() -> R<()> {
    let group = std::env::args().nth(1).ok_or("specify train or holdout")?;
    let n = match group.as_str() {
        "train" => 8,
        "holdout" => 24,
        _ => return Err("unsupported group".into()),
    };
    unsafe {
        RoInitialize(RO_INIT_MULTITHREADED)?;
    }
    let _runtime = Runtime;
    let engine =
        OcrEngine::TryCreateFromLanguage(&Language::CreateLanguage(&HSTRING::from("en-US"))?)?;
    let mut results = vec![];
    for k in 1..=n {
        let id = format!("{k:02}");
        let path = Path::new(env!("CARGO_MANIFEST_DIR"))
            .join(&group)
            .join(format!("{id}.png"));
        if path.metadata()?.len() > 1024 * 1024 {
            return Err("oversized fixture".into());
        }
        let png = std::fs::read(path)?;
        let frame = detect(&png, &engine)?;
        let words = frame
            .words
            .iter()
            .map(|w| json!([w.text, w.rect.coords()]))
            .collect::<Vec<_>>();
        results.push(
            json!({"id":id,"sha256": format!("{:x}",Sha256::digest(&png)),
            "width":frame.w,"height":frame.h,"candidates":frame.proposals(&engine)?,"words":words}),
        );
    }
    println!("{}", serde_json::to_string(&results)?);
    Ok(())
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn excludes_background_and_noise() {
        let mut f = Frame {
            w: 600,
            h: 300,
            pixels: vec![255; 600 * 300 * 4],
            words: vec![],
        };
        for j in 30..68 {
            for i in 20..160 {
                f.pixels[4 * (j * 600 + i)] = 0;
            }
        }
        f.pixels[400] = 128;
        assert_eq!(
            f.components()
                .unwrap()
                .iter()
                .map(|(r, _)| r.coords())
                .collect::<Vec<_>>(),
            [[20, 30, 160, 68]]
        );
        assert_eq!(luma([0, 0, 0, 255]), 0.);
        assert_eq!(luma([255; 4]), 1.);
    }
}
