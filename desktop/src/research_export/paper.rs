// SPDX-License-Identifier: MIT
//! Paginated, selectable text with embedded OFL fonts. Index strings never
//! become links, form fields, metadata or executable PDF instructions.
use super::Brief;
use crate::proof::Result;
use krilla::{
    color::rgb,
    geom::{PathBuilder, Point},
    page::PageSettings,
    paint::Fill,
    text::{Font, TextDirection},
    Document,
};
use rustybuzz::{Face, UnicodeBuffer};

const SANS: &[u8] = include_bytes!("../../assets/report/SourceSans3-Regular.ttf");
const BOLD: &[u8] = include_bytes!("../../assets/report/SourceSans3-Semibold.ttf");
const SERIF: &[u8] = include_bytes!("../../assets/report/SourceSerif4-Regular.ttf");
const INK: u32 = 0x142f2c;
const GREEN: u32 = 0x006b54;
const MUTED: u32 = 0x415f59;
const BORDER: u32 = 0xcbded6;
const W: f32 = 612.;
const H: f32 = 792.;
const LEFT: f32 = 51.;
const WIDTH: f32 = W - 2. * LEFT;
const BOTTOM: f32 = 725.;
const FAIL: &str = "Could not compose the research PDF.";
const REG: usize = 0;
const MED: usize = 1;
const DISPLAY: usize = 2;
enum Draw {
    Text {
        face: usize,
        size: f32,
        x: f32,
        y: f32,
        ink: u32,
        s: String,
    },
    Rule {
        x: f32,
        y: f32,
        w: f32,
        h: f32,
        ink: u32,
    },
}
struct Page {
    y: f32,
    rows: Vec<Draw>,
    escaped: bool,
}
impl Page {
    fn text(&mut self, face: usize, size: f32, x: f32, y: f32, ink: u32, s: impl Into<String>) {
        self.rows.push(Draw::Text {
            face,
            size,
            x,
            y,
            ink,
            s: s.into(),
        })
    }
    fn rule(&mut self, x: f32, y: f32, w: f32, h: f32, ink: u32) {
        self.rows.push(Draw::Rule { x, y, w, h, ink })
    }
}
struct Flow {
    faces: [Face<'static>; 3],
    pages: Vec<Page>,
}
fn width(face: &Face<'_>, s: &str, size: f32) -> f32 {
    let mut b = UnicodeBuffer::new();
    b.push_str(s);
    b.guess_segment_properties();
    let shaped = rustybuzz::shape(face, &[], b);
    shaped
        .glyph_positions()
        .iter()
        .map(|p| p.x_advance as f32)
        .sum::<f32>()
        .abs()
        * size
        / face.units_per_em() as f32
}
impl Flow {
    fn new() -> Result<Self> {
        let (Some(a), Some(b), Some(c)) = (
            Face::from_slice(SANS, 0),
            Face::from_slice(BOLD, 0),
            Face::from_slice(SERIF, 0),
        ) else {
            return Err(FAIL.into());
        };
        Ok(Self {
            faces: [a, b, c],
            pages: vec![],
        })
    }
    fn page(&mut self) -> &mut Page {
        self.pages.last_mut().expect("page initialized")
    }
    fn advance(&mut self, heading: &str) {
        let mut p = Page {
            rows: vec![],
            y: 81.,
            escaped: false,
        };
        p.text(MED, 11., LEFT, 43., GREEN, "SwarmOS    /    Research");
        p.text(MED, 9., 427., 43., MUTED, heading);
        p.rule(LEFT, 56., WIDTH, 0.75, BORDER);
        self.pages.push(p)
    }
    fn reserve(&mut self, height: f32, heading: &str) {
        if self.page().y + height > BOTTOM {
            self.advance(heading)
        }
    }
    fn lines(&self, face: usize, size: f32, space: f32, s: &str) -> (Vec<String>, bool) {
        let f = &self.faces[face];
        let mut escaped = false;
        let mut clean = String::new();
        for c in s.chars() {
            if c.is_whitespace() {
                clean.push(' ')
            } else if !c.is_control() && f.glyph_index(c).is_some() {
                clean.push(c)
            } else {
                escaped = true;
                clean.push_str(&format!("[U+{:04X}]", c as u32))
            }
        }
        let mut lines = vec![];
        let mut line = String::new();
        for word in clean.split_whitespace() {
            if !line.is_empty() {
                let trial = format!("{line} {word}");
                if width(f, &trial, size) <= space - 1. {
                    line = trial;
                    continue;
                }
                lines.push(std::mem::take(&mut line));
            }
            if width(f, word, size) <= space - 1. {
                line.push_str(word);
                continue;
            }
            for c in word.chars() {
                let mut trial = line.clone();
                trial.push(c);
                if width(f, &trial, size) > space - 1. && !line.is_empty() {
                    lines.push(std::mem::take(&mut line))
                }
                line.push(c);
            }
        }
        if !line.is_empty() {
            lines.push(line)
        }
        (lines, escaped)
    }
    fn put(
        &mut self,
        face: usize,
        size: f32,
        x: f32,
        lead: f32,
        ink: u32,
        lines: (Vec<String>, bool),
        section: &str,
    ) {
        for s in lines.0 {
            self.reserve(lead, section);
            let p = self.page();
            p.escaped |= lines.1;
            p.text(face, size, x, p.y + size, ink, s);
            p.y += lead;
        }
    }
    fn paragraph(
        &mut self,
        face: usize,
        size: f32,
        x: f32,
        lead: f32,
        ink: u32,
        s: &str,
        section: &str,
    ) {
        let wrapped = self.lines(face, size, LEFT + WIDTH - x, s);
        self.put(face, size, x, lead, ink, wrapped, section);
    }
    fn compose(&mut self, b: &Brief) {
        self.advance("EVIDENCE REVIEW");
        let total = b.sources.len();
        let n = b.sources.iter().filter(|s| s.kind == "abstract").count();
        let title = if b.topic.chars().count() > 72 {
            25.
        } else {
            32.
        };
        self.paragraph(
            DISPLAY,
            title,
            LEFT,
            title * 1.19,
            INK,
            &b.topic,
            "EVIDENCE REVIEW",
        );
        self.page().y += 11.;
        self.paragraph(
            REG,
            11.,
            LEFT,
            15.,
            MUTED,
            &format!(
                "Collected {} UTC     /     {} selected records     /     {} indexed excerpts",
                b.date, total, n
            ),
            "EVIDENCE REVIEW",
        );
        let p = self.page();
        p.y += 21.;
        p.rule(LEFT, p.y, WIDTH, 2., GREEN);
        p.y += 16.;
        if b.findings.is_empty() {
            self.paragraph(
                DISPLAY,
                17.,
                LEFT,
                22.,
                INK,
                "Selected publications",
                "EVIDENCE REVIEW",
            );
            self.paragraph(REG,11.5,LEFT,16.,MUTED,"The selected records did not yield a supported comparison. Review the source notes for coverage and limitations.","EVIDENCE REVIEW");
        }
        for (i, f) in b.findings.iter().enumerate() {
            let section = "FINDINGS";
            let x = LEFT + 37.;
            let head = self.lines(MED, 14., WIDTH - 37., &f.title);
            let body = self.lines(REG, 11.7, WIDTH - 37., &f.text);
            let refs = f
                .citations
                .iter()
                .map(|n| format!("[{n}]"))
                .collect::<Vec<_>>()
                .join("   ");
            self.reserve(
                head.0.len() as f32 * 18. + body.0.len() as f32 * 15.8 + 43.,
                section,
            );
            let p = self.page();
            p.text(MED, 11., LEFT, p.y + 13., GREEN, format!("{:02}", i + 1));
            self.put(MED, 14., x, 18., INK, head, section);
            self.page().y += 2.;
            self.put(REG, 11.7, x, 15.8, INK, body, section);
            self.page().y += 5.;
            self.paragraph(
                MED,
                10.,
                x,
                14.,
                GREEN,
                &format!("Sources     {refs}"),
                section,
            );
            self.page().y += 16.;
        }
        self.reserve(112., "READING NOTES");
        let p = self.page();
        p.rule(LEFT, p.y, WIDTH, 0.8, BORDER);
        p.y += 15.;
        self.paragraph(
            DISPLAY,
            19.,
            LEFT,
            25.,
            INK,
            "How to read this selection",
            "READING NOTES",
        );
        self.page().y += 6.;
        for caution in &b.cautions {
            let lines = self.lines(REG, 11., WIDTH, caution);
            self.reserve(lines.0.len() as f32 * 15. + 8., "READING NOTES");
            self.put(REG, 11., LEFT, 15., MUTED, lines, "READING NOTES");
            self.page().y += 7.;
        }
        // Keep the bibliography close to the analysis on short final pages.
        self.reserve(218., "SOURCE NOTES");
        self.page().y += 9.;
        self.paragraph(DISPLAY, 22., LEFT, 29., INK, "Source notes", "SOURCE NOTES");
        self.paragraph(REG,10.8,LEFT,15.,MUTED,"Numbers match the evidence workbook. Excerpts come from public indexes. The full articles were not retrieved.","SOURCE NOTES");
        self.page().y += 16.;
        for s in &b.sources {
            let x = LEFT + 37.;
            let section = "SOURCE NOTES";
            let title = self.lines(MED, 11.8, WIDTH - 37., &s.title);
            let year = if s.year == 0 {
                "Year unavailable".into()
            } else {
                s.year.to_string()
            };
            let byline = [
                s.authors.as_str(),
                &year,
                s.venue.as_str(),
                s.provider.as_str(),
            ]
            .into_iter()
            .filter(|v| !v.is_empty())
            .collect::<Vec<_>>()
            .join("   /   ");
            let author = self.lines(REG, 10.2, WIDTH - 37., &byline);
            let doi = self.lines(MED, 9.8, WIDTH - 37., &format!("DOI   {}", s.doi));
            let excerpt = if s.kind == "abstract" {
                s.excerpt.as_str()
            } else {
                "Index metadata only. No excerpt was available."
            };
            let quote = self.lines(REG, 10.8, WIDTH - 37., excerpt);
            let h = title.0.len() as f32 * 14.8
                + author.0.len() as f32 * 13.2
                + doi.0.len() as f32 * 12.7
                + quote.0.len() as f32 * 14.7
                + 27.;
            self.reserve(h.min(615.), section);
            let p = self.page();
            p.rule(LEFT, p.y, WIDTH, 0.55, BORDER);
            p.y += 8.;
            p.text(MED, 10.5, LEFT, p.y + 11.5, GREEN, format!("[{}]", s.id));
            self.put(MED, 11.8, x, 14.8, INK, title, section);
            self.put(REG, 10.2, x, 13.2, MUTED, author, section);
            self.put(MED, 9.8, x, 12.7, GREEN, doi, section);
            self.page().y += 5.;
            self.put(REG, 10.8, x, 14.7, INK, quote, section);
            self.page().y += 13.;
        }
        let count = self.pages.len();
        for (i, p) in self.pages.iter_mut().enumerate() {
            p.rule(LEFT, 741., WIDTH, 0.65, BORDER);
            let foot = if p.escaped {
                "Unavailable glyphs appear as [U+…]. See the workbook for original text."
            } else {
                "Research library     /     Local export"
            };
            p.text(REG, 9., LEFT, 758., MUTED, foot);
            p.text(
                MED,
                9.,
                501.,
                758.,
                MUTED,
                format!("{:02}   /   {:02}", i + 1, count),
            );
        }
    }
}

pub(super) fn render(b: &Brief) -> Result<Vec<u8>> {
    let mut flow = Flow::new()?;
    flow.compose(b);
    if flow.pages.is_empty() || flow.pages.len() > 120 {
        return Err(FAIL.into());
    }
    let mut doc = Document::new();
    let fonts = [SANS, BOLD, SERIF].map(|v| Font::new(v.to_vec().into(), 0));
    let [Some(a), Some(bold), Some(c)] = fonts else {
        return Err(FAIL.into());
    };
    let fonts = [a, bold, c];
    let fill = |ink: u32| {
        Some(Fill {
            paint: rgb::Color::new((ink >> 16) as u8, (ink >> 8) as u8, ink as u8).into(),
            ..Default::default()
        })
    };
    for content in flow.pages {
        let mut page = doc.start_page_with(PageSettings::from_wh(W, H).ok_or(FAIL)?);
        let mut surface = page.surface();
        for row in content.rows {
            match row {
                Draw::Text {
                    face,
                    size,
                    ink,
                    x,
                    y,
                    s,
                } => {
                    surface.set_fill(fill(ink));
                    surface.draw_text(
                        Point::from_xy(x, y),
                        fonts[face].clone(),
                        size,
                        &s,
                        false,
                        TextDirection::Auto,
                    )
                }
                Draw::Rule { x, y, w, h, ink } => {
                    let mut path = PathBuilder::new();
                    path.move_to(x, y);
                    path.line_to(x + w, y);
                    path.line_to(x + w, y + h);
                    path.line_to(x, y + h);
                    path.close();
                    surface.set_fill(fill(ink));
                    surface.draw_path(&path.finish().ok_or(FAIL)?)
                }
            }
        }
        surface.finish();
        page.finish()
    }
    doc.finish().map_err(|_| FAIL.into())
}

#[cfg(test)]
mod layout {
    use super::*;
    #[test]
    fn long_unbroken_tokens_and_unavailable_glyphs_have_explicit_safe_fallbacks() {
        let flow = Flow::new().unwrap();
        let (lines, escaped) = flow.lines(
            REG,
            10.5,
            150.,
            &format!("Révision Ελληνικά Ж 中文 {}", "W".repeat(300)),
        );
        assert!(escaped && lines.len() > 5);
        for line in lines {
            assert!(width(&flow.faces[REG], &line, 10.5) <= 150.)
        }
    }
}
