// SPDX-License-Identifier: MIT
//! Passive OOXML only. The entire layout, relationships and MIME headers
//! are application-owned. Reference identifiers are text even when numeric.
use super::*;
use money::{Row, Totals};
use std::io::{Cursor, Write};
use zip::{write::SimpleFileOptions, CompressionMethod, ZipWriter};

const DOC: &str = "http://schemas.openxmlformats.org/officeDocument/2006/relationships";
const TYPES: &str = "application/vnd.openxmlformats-officedocument";
const XLS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const SUBJECT: &str = "Statement and ledger review";

pub(super) fn summary(rows: &[Row], totals: &Totals, currency: &str) -> Result<(String, String)> {
    let count = |kind: &str| rows.iter().filter(|r| r.status == kind).count();
    let action = if totals.exceptions == 0 {
        "All extracted references agree. Confirm the coverage and currency against the originals before closing the review."
    } else {
        "Resolve the exceptions in the comparison sheet before closing the review. Check duplicates against the source rows. Offsetting differences can produce a zero net balance."
    };
    let headline = format!(
        "Matched   {} of {}     ·     Review   {}",
        totals.matched,
        rows.len(),
        totals.exceptions
    );
    let brief=format!("Statement and ledger review\n\n{headline}\n\nStatement   {currency} {}\nLedger   {currency} {}\nDifference   {currency} {}\n\nAmount differences   {}     ·     Duplicate references   {}\nStatement only   {}     ·     Ledger only   {}\n\n{action}\n\nMethod\nThe difference is statement minus ledger. Totals include every extracted entry. Rows match by exact reference and amount. Missing or repeated references have no row difference. The comparison uses the selected currency without conversion. Check extracted text against visible source pages.",
        totals.statement,totals.ledger,totals.delta,
        count("variance"),count("duplicate"),count("statement_only"),count("ledger_only"));
    let body=format!("Hello,\n\nWe compared the statement with the ledger. The statement total minus the ledger total is {currency} {}.\n\n{headline}\n\n{action}\n\nPlease confirm the figures against the original records. Thank you.",totals.delta);
    let email = crate::work_products::render("mail", SUBJECT, &body)?.text;
    Ok((brief, email))
}
pub(super) fn mail(v: &View) -> Result<Vec<u8>> {
    let body = v.email.split_once("\n\n").ok_or(FAILED)?.1;
    let out = crate::work_products::render("mail", SUBJECT, body)?;
    if out.text != v.email {
        return Err(FAILED.into());
    }
    Ok(out.bytes)
}
fn xml(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}
fn rels(items: &[(&str, &str)]) -> String {
    let mut s =
        r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#
            .to_string();
    for (i, (kind, path)) in items.iter().enumerate() {
        s.push_str(&format!(
            r#"<Relationship Id="rId{}" Type="{DOC}/{kind}" Target="{path}"/>"#,
            i + 1
        ));
    }
    s + "</Relationships>"
}
pub(super) fn package(parts: Vec<(&str, &str, String)>) -> Result<Vec<u8>> {
    let mut types=r#"<Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#.to_string();
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    let mut write = |name: &str, s: &str| -> Result<()> {
        let options = SimpleFileOptions::default()
            .compression_method(CompressionMethod::Stored)
            .last_modified_time(zip::DateTime::default());
        zip.start_file(name, options).map_err(|_| FAILED)?;
        zip.write_all(s.as_bytes()).map_err(|_| FAILED.into())
    };
    write("_rels/.rels", &rels(&[("officeDocument", parts[0].0)]))?;
    for (name, kind, text) in parts {
        if !kind.is_empty() {
            types.push_str(&format!(
                r#"<Override PartName="/{name}" ContentType="{TYPES}.{kind}+xml"/>"#
            ))
        }
        write(name, &text)?
    }
    write("[Content_Types].xml", &(types + "</Types>"))?;
    Ok(zip.finish().map_err(|_| FAILED)?.into_inner())
}
pub(super) fn brief(v: &View) -> Result<Vec<u8>> {
    let mut s=r#"<w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>"#.to_owned();
    for (i, section) in v.brief.split("\n\n").enumerate() {
        for line in section.lines() {
            let (size, color, bold, space) = match i {
                0 => (38, "10394A", "<w:b/>", 320),
                1 => (28, "007862", "<w:b/>", 240),
                2 => (24, "10394A", "<w:b/>", 130),
                _ if line == "Method" => (24, "007862", "<w:b/>", 80),
                _ => (22, "344C59", "", 180),
            };
            s.push_str(&format!(r#"<w:p><w:pPr><w:spacing w:after="{space}"/></w:pPr><w:r><w:rPr><w:rFonts w:ascii="Aptos" w:hAnsi="Aptos"/>{bold}<w:color w:val="{color}"/><w:sz w:val="{size}"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,xml(line)))
        }
    }
    s.push_str(r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1150" w:right="1200" w:bottom="1150" w:left="1200" w:header="700" w:footer="700" w:gutter="0"/></w:sectPr></w:body></w:document>"#);
    package(vec![(
        "word/document.xml",
        "wordprocessingml.document.main",
        s,
    )])
}
const STYLE: &str = r##"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="#,##0.00;[Red](#,##0.00);0.00"/></numFmts><fonts count="3"><font><sz val="11"/><color rgb="FF173B48"/><name val="Aptos"/></font><font><b/><sz val="11"/><color rgb="FFFFFFFF"/><name val="Aptos"/></font><font><b/><sz val="11"/><color rgb="FF8C440E"/><name val="Aptos"/></font></fonts><fills count="4"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FF10394A"/></patternFill></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFEDD2"/></patternFill></fill></fills><borders count="1"><border/></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="4"><xf numFmtId="0" fontId="0" fillId="0" borderId="0" xfId="0"/><xf numFmtId="0" fontId="1" fillId="2" borderId="0" xfId="0" applyFill="1" applyFont="1"/><xf numFmtId="164" fontId="0" fillId="0" borderId="0" xfId="0" applyNumberFormat="1"/><xf numFmtId="0" fontId="2" fillId="3" borderId="0" xfId="0" applyFill="1" applyFont="1"/></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"##;
fn line(s: &mut String, i: usize, fields: &[(&str, u8)]) {
    s.push_str(&format!(r#"<row r="{i}" ht="21" customHeight="1">"#));
    for (j, (text, style)) in fields.iter().enumerate() {
        if text.is_empty() {
            continue;
        }
        let col = (b'A' + j as u8) as char;
        if *style == 2 {
            s.push_str(&format!(r#"<c r="{col}{i}" s="2" t="n"><v>{text}</v></c>"#))
        } else {
            s.push_str(&format!(
                r#"<c r="{col}{i}" s="{style}" t="inlineStr"><is><t>{}</t></is></c>"#,
                xml(text)
            ))
        }
    }
    s.push_str("</row>");
}
fn start(headers: &[&str]) -> String {
    let mut s = format!(
        r#"<worksheet xmlns="{XLS}"><sheetViews><sheetView workbookViewId="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols><col min="1" max="1" width="52" customWidth="1"/><col min="2" max="5" width="24" customWidth="1"/></cols><sheetData>"#
    );
    line(
        &mut s,
        1,
        &headers.iter().map(|h| (*h, 1)).collect::<Vec<_>>(),
    );
    s
}
pub(super) fn workbook(v: &View) -> Result<Vec<u8>> {
    let cur = &v.currency;
    let mut sheet = start(&[
        "Reference",
        &format!("Statement · {cur}"),
        &format!("Ledger · {cur}"),
        "Difference",
        "Status",
    ]);
    let mut audit = start(&[
        "Reference",
        "Source",
        "Location",
        &format!("Amount · {cur}"),
    ]);
    let mut next = 2;
    for (index, row) in v.rows.iter().enumerate() {
        let mut amounts = ["", ""];
        for (slot, entries) in [&row.statement, &row.ledger].iter().enumerate() {
            if entries.len() == 1 && row.status != "duplicate" {
                amounts[slot] = &entries[0].amount
            }
            for e in entries.iter() {
                line(
                    &mut audit,
                    next,
                    &[
                        (&row.reference, 0),
                        (["Statement", "Ledger"][slot], 0),
                        (&e.at, 0),
                        (&e.amount, 2),
                    ],
                );
                next += 1;
            }
        }
        let indicator = if row.status == "matched" { 0 } else { 3 };
        line(
            &mut sheet,
            index + 2,
            &[
                (&row.reference, 0),
                (amounts[0], 2),
                (amounts[1], 2),
                (row.delta.as_deref().unwrap_or_default(), 2),
                (&row.status.replace('_', " "), indicator),
            ],
        )
    }
    let t = &v.totals;
    line(
        &mut sheet,
        v.rows.len() + 3,
        &[
            ("All source entries", 1),
            (&t.statement, 2),
            (&t.ledger, 2),
            (&t.delta, 2),
            (&format!("Review   {}", t.exceptions), 1),
        ],
    );
    sheet.push_str(&format!(
        r#"</sheetData><autoFilter ref="A1:E{}"/></worksheet>"#,
        v.rows.len() + 1
    ));
    audit.push_str(&format!(
        r#"</sheetData><autoFilter ref="A1:D{}"/></worksheet>"#,
        next - 1
    ));
    let book = format!(
        r#"<workbook xmlns="{XLS}" xmlns:r="{DOC}"><sheets><sheet name="Comparison" sheetId="1" r:id="rId1"/><sheet name="Source entries" sheetId="2" r:id="rId2"/></sheets></workbook>"#
    );
    package(vec![
        ("xl/workbook.xml", "spreadsheetml.sheet.main", book),
        (
            "xl/_rels/workbook.xml.rels",
            "",
            rels(&[
                ("worksheet", "worksheets/sheet1.xml"),
                ("worksheet", "worksheets/sheet2.xml"),
                ("styles", "styles.xml"),
            ]),
        ),
        ("xl/worksheets/sheet1.xml", "spreadsheetml.worksheet", sheet),
        ("xl/worksheets/sheet2.xml", "spreadsheetml.worksheet", audit),
        ("xl/styles.xml", "spreadsheetml.styles", STYLE.to_owned()),
    ])
}
