// SPDX-License-Identifier: MIT
//! Offline editable Office packages. All OPC names, relationships, table
//! headers and chart formulas come from this module. Only text nodes and
//! typed integers receive report content. Nothing here opens a file or app.
//! Package structure follows the Office Open XML documentation:
//! https://learn.microsoft.com/en-us/office/open-xml/spreadsheet/structure-of-a-spreadsheetml-document
//! https://learn.microsoft.com/en-us/office/open-xml/presentation/structure-of-a-presentationml-document
use super::Brief;
use crate::proof::Result;
use std::{
    collections::HashSet,
    io::{Cursor, Write},
};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

mod chart;
mod sheets;
mod slides;
#[cfg(test)]
mod tests;

const DOC: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const DRAW: &str = "http://schemas.openxmlformats.org/drawingml/2006/main";
const TYPES: &str = "application/vnd.openxmlformats-officedocument";
const XML: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>"#;
const PACK_ERR: &str = "Could not build the offline Office document.";
const SIZE_ERR: &str = "The evidence exceeds the supported Office export size.";
const GREEN: &str = "006B54";
const INK: &str = "142F2C";
const MUTED: &str = "415F59";
const PAPER: &str = "FCFBF7";
const MINT: &str = "E1F1E9";

pub(super) fn workbook(b: &Brief) -> Result<Vec<u8>> {
    validate(b)?;
    sheets::build(Some(b), &chart::bins(b))
}
pub(super) fn deck(b: &Brief) -> Result<Vec<u8>> {
    validate(b)?;
    slides::build(b, &chart::bins(b))
}

fn validate(b: &Brief) -> Result<()> {
    if !(1..=60).contains(&b.sources.len())
        || b.findings.len() > 6
        || b.cautions.len() > 4
        || b.topic.chars().count() > 160
        || b.topic.trim().is_empty()
        || b.date.len() != 10
    {
        return Err(SIZE_ERR.into());
    }
    let mut seen = HashSet::new();
    let mut total = 0usize;
    for s in &b.sources {
        if s.id == 0 || !seen.insert(s.id) || !matches!(s.kind.as_str(), "abstract" | "metadata") {
            return Err("Invalid source identifier or evidence type.".into());
        }
        for val in [
            &s.title,
            &s.authors,
            &s.venue,
            &s.doi,
            &s.url,
            &s.provider,
            &s.excerpt,
            &s.digest,
        ] {
            if val.len() > 131068 || val.encode_utf16().count() > 32767 {
                return Err(SIZE_ERR.into());
            }
            total += val.len();
        }
    }
    for f in &b.findings {
        if f.title.chars().count() > 70
            || f.text.chars().count() > 280
            || f.citations.is_empty()
            || f.citations.len() > 60
            || f.citations.iter().any(|id| !seen.contains(id))
        {
            return Err(
                "Each finding needs a bounded title, text and valid source citations.".into(),
            );
        }
    }
    if total > 524288 || b.cautions.iter().any(|s| s.len() > 4096) {
        return Err(SIZE_ERR.into());
    }
    Ok(())
}

fn clean(s: &str) -> String {
    // Flatten breaks and surface unsupported control/format characters. Keep
    // legitimate punctuation, user-provided leading '=' and non-Latin text.
    s.chars()
        .map(|c| match c {
            '\t' | '\n' | '\r' | '\u{2028}' | '\u{2029}' => ' ',
            '\u{00ad}'
            | '\u{061c}'
            | '\u{180e}'
            | '\u{200b}'..='\u{200f}'
            | '\u{202a}'..='\u{202e}'
            | '\u{2060}'..='\u{206f}'
            | '\u{feff}'
            | '\u{fff9}'..='\u{fffb}'
            | '\u{e0000}'..='\u{e007f}' => '\u{fffd}',
            _ if c.is_control() || c as u32 & 0xffff >= 0xfffe => '\u{fffd}',
            _ => c,
        })
        .collect()
}
fn escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for (i, c) in s.char_indices() {
        match c {
            '&' => out.push_str("&amp;"),
            '<' => out.push_str("&lt;"),
            '>' => out.push_str("&gt;"),
            '"' => out.push_str("&quot;"),
            '\'' => out.push_str("&apos;"),
            // Literal OOXML escapes must never decode to control characters.
            '_' if s.as_bytes().get(i..i + 7).is_some_and(|seq| {
                matches!(seq[1], b'x' | b'X')
                    && seq[6] == b'_'
                    && seq[2..6].iter().all(u8::is_ascii_hexdigit)
            }) =>
            {
                out.push_str("_x005F_")
            }
            _ => out.push(c),
        }
    }
    out
}
fn refs(ids: &[usize]) -> String {
    ids.iter()
        .map(|id| format!("[{id}]"))
        .collect::<Vec<_>>()
        .join(" ")
}
fn abstracts(b: &Brief) -> usize {
    b.sources.iter().filter(|s| s.kind == "abstract").count()
}

// Width in approximate ems, including a conservative allowance for fonts
// selected by Windows fallback. Slides also set a bounded text rectangle.
fn width(c: char) -> f32 {
    match c {
        ' ' | '.' | ',' | 'i' | 'l' | 'I' | '!' | ':' | '\'' | '|' => 0.34,
        'W' | 'M' | 'm' | 'w' | '@' | '%' => 1.02,
        'A'..='Z' => 0.77,
        '0'..='9' => 0.62,
        _ if c.is_ascii() => 0.60,
        _ => 1.08,
    }
}

struct Package {
    writer: ZipWriter<Cursor<Vec<u8>>>,
    types: String,
    bytes: usize,
}
impl Package {
    fn new(main: &str) -> Result<Self> {
        let mut p = Self {
            writer: ZipWriter::new(Cursor::new(Vec::new())),
            types: String::from(
                r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#,
            ),
            bytes: 0,
        };
        p.rels("", &[("officeDocument", main.into())])?;
        Ok(p)
    }
    fn part(&mut self, path: &str, kind: &str, content: &[u8]) -> Result<()> {
        self.bytes += content.len();
        if self.bytes > 8 * 1024 * 1024 {
            return Err(SIZE_ERR.into());
        }
        let opts = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .last_modified_time(zip::DateTime::default());
        self.writer.start_file(path, opts).map_err(|_| PACK_ERR)?;
        self.writer.write_all(content).map_err(|_| PACK_ERR)?;
        if !kind.is_empty() {
            self.types.push_str(&format!(
                r#"<Override PartName="/{path}" ContentType="{TYPES}.{kind}"/>"#
            ))
        }
        Ok(())
    }
    fn xml(&mut self, path: &str, kind: &str, body: impl AsRef<str>) -> Result<()> {
        self.part(path, kind, format!("{XML}{}", body.as_ref()).as_bytes())
    }
    fn rels(&mut self, part: &str, links: &[(&str, String)]) -> Result<()> {
        let path = match part.rsplit_once('/') {
            Some((folder, name)) => format!("{folder}/_rels/{name}.rels"),
            None => "_rels/.rels".to_owned(),
        };
        let mut body = String::from(
            r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#,
        );
        for (i, (kind, to)) in links.iter().enumerate() {
            body.push_str(&format!(
                r#"<Relationship Id="rId{}" Type="{DOC}/{kind}" Target="{to}"/>"#,
                i + 1
            ));
        }
        body.push_str("</Relationships>");
        self.xml(&path, "", body)
    }
    fn finish(mut self) -> Result<Vec<u8>> {
        let manifest = std::mem::take(&mut self.types) + "</Types>";
        self.xml("[Content_Types].xml", "", manifest)?;
        let bytes = self.writer.finish().map_err(|_| PACK_ERR)?.into_inner();
        if bytes.len() > 8 * 1024 * 1024 {
            return Err(SIZE_ERR.into());
        }
        Ok(bytes)
    }
}
