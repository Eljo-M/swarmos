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

// At most one example per exception type. Workbook row numbers avoid
// repeating the original identifiers in the brief, consent dialog or mail.
fn examples(rows: &[Row], currency: &str) -> String {
    let mut lines = Vec::new();
    for issue in ["variance", "duplicate", "statement_only", "ledger_only"] {
        let Some((i, row)) = rows.iter().enumerate().find(|(_, r)| r.status == issue) else {
            continue;
        };
        let detail = match issue {
            "variance" => format!(
                "Statement {} vs ledger {} {currency}. Difference {} {currency}.",
                row.statement[0].amount,
                row.ledger[0].amount,
                row.delta.as_deref().unwrap_or_default()
            ),
            "duplicate" => format!(
                "Repeated reference. Statement entries   {}    Ledger entries   {}",
                row.statement.len(),
                row.ledger.len()
            ),
            "statement_only" => format!(
                "The ledger has no matching entry for {currency} {}.",
                row.statement[0].amount
            ),
            _ => format!(
                "The statement has no matching entry for {currency} {}.",
                row.ledger[0].amount
            ),
        };
        lines.push(format!("Row {}   ·   {detail}", i + 2));
    }
    if lines.is_empty() {
        String::new()
    } else {
        format!(
            "Review examples from the comparison sheet\n{}\n\n",
            lines.join("\n")
        )
    }
}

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
    let examples = examples(rows, currency);
    let brief=format!("Statement and ledger review\n\n{headline}\n\nStatement   {currency} {}\nLedger   {currency} {}\nDifference   {currency} {}\n\nAmount differences   {}     ·     Duplicate references   {}\nStatement only   {}     ·     Ledger only   {}\n\n{examples}{action}\n\nMethod\nThe difference is statement minus ledger. Totals include every extracted entry. Rows match by exact reference and amount. Missing or repeated references have no row difference. The comparison uses the selected currency without conversion. Check extracted text against visible source pages.",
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
                0 => (42, "10394A", "<w:b/>", 300),
                1 => (28, "007862", "<w:b/>", 240),
                2 => (24, "10394A", "<w:b/>", 130),
                _ if line == "Method" || line.starts_with("Review examples") => {
                    (24, "007862", "<w:b/>", 130)
                }
                _ if line.starts_with("Row ") => (21, "173B48", "", 125),
                _ => (22, "344C59", "", 180),
            };
            let border = if i == 0 {
                r#"<w:pBdr><w:bottom w:val="single" w:sz="15" w:space="9" w:color="109777"/></w:pBdr>"#
            } else {
                ""
            };
            s.push_str(&format!(r#"<w:p><w:pPr>{border}<w:spacing w:after="{space}" w:line="288" w:lineRule="auto"/></w:pPr><w:r><w:rPr><w:rFonts w:ascii="Arial" w:hAnsi="Arial" w:eastAsia="Arial" w:cs="Arial"/>{bold}<w:color w:val="{color}"/><w:sz w:val="{size}"/></w:rPr><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#,xml(line)))
        }
    }
    s.push_str(r#"<w:sectPr><w:pgSz w:w="11906" w:h="16838"/><w:pgMar w:top="1150" w:right="1200" w:bottom="1150" w:left="1200" w:header="700" w:footer="700" w:gutter="0"/></w:sectPr></w:body></w:document>"#);
    package(vec![(
        "word/document.xml",
        "wordprocessingml.document.main",
        s,
    )])
}
const STYLE: &str = r##"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><numFmts count="1"><numFmt numFmtId="164" formatCode="#,##0.00;[Red](#,##0.00);0.00"/></numFmts><fonts count="5"><font><sz val="11"/><color rgb="FF173B48"/><name val="Arial"/></font><font><b/><sz val="11"/><color rgb="FFFFFFFF"/><name val="Arial"/></font><font><b/><sz val="11"/><color rgb="FF8C440E"/><name val="Arial"/></font><font><b/><sz val="11"/><color rgb="FF10394A"/><name val="Arial"/></font><font><b/><sz val="11"/><color rgb="FF006C52"/><name val="Arial"/></font></fonts><fills count="6"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill><fill><patternFill patternType="solid"><fgColor rgb="FF10394A"/></patternFill></fill><fill><patternFill patternType="solid"><fgColor rgb="FFFFEDD2"/></patternFill></fill><fill><patternFill patternType="solid"><fgColor rgb="FFE3EDF2"/></patternFill></fill><fill><patternFill patternType="solid"><fgColor rgb="FFE5F5EE"/></patternFill></fill></fills><borders count="2"><border/><border><bottom style="thin"><color rgb="FFE1EAEF"/></bottom></border></borders><cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs><cellXfs count="8"><xf numFmtId="0" fontId="0" fillId="0" borderId="1" xfId="0" applyFill="1" applyFont="1" applyNumberFormat="1" applyAlignment="1" applyBorder="1"><alignment horizontal="left" vertical="center" indent="1"/></xf><xf numFmtId="0" fontId="1" fillId="2" borderId="0" xfId="0" applyFill="1" applyFont="1" applyNumberFormat="1" applyAlignment="1" applyBorder="1"><alignment horizontal="left" vertical="center" indent="1"/></xf><xf numFmtId="164" fontId="0" fillId="0" borderId="1" xfId="0" applyFill="1" applyFont="1" applyNumberFormat="1" applyAlignment="1" applyBorder="1"><alignment horizontal="right" vertical="center" indent="1"/></xf><xf numFmtId="0" fontId="2" fillId="3" borderId="1" xfId="0" applyFill="1" applyFont="1" applyNumberFormat="1" applyAlignment="1" applyBorder="1"><alignment horizontal="left" vertical="center" indent="1"/></xf><xf numFmtId="164" fontId="3" fillId="4" borderId="1" xfId="0" applyFill="1" applyFont="1" applyNumberFormat="1" applyAlignment="1" applyBorder="1"><alignment horizontal="right" vertical="center" indent="1"/></xf><xf numFmtId="0" fontId="3" fillId="4" borderId="1" xfId="0" applyFill="1" applyFont="1" applyNumberFormat="1" applyAlignment="1" applyBorder="1"><alignment horizontal="left" vertical="center" indent="1"/></xf><xf numFmtId="0" fontId="4" fillId="5" borderId="1" xfId="0" applyFill="1" applyFont="1" applyNumberFormat="1" applyAlignment="1" applyBorder="1"><alignment horizontal="left" vertical="center" indent="1"/></xf><xf numFmtId="164" fontId="1" fillId="2" borderId="0" xfId="0" applyFill="1" applyFont="1" applyNumberFormat="1" applyAlignment="1" applyBorder="1"><alignment horizontal="right" vertical="center" indent="1"/></xf></cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles></styleSheet>"##;
fn line(s: &mut String, i: usize, fields: &[(&str, u8)]) {
    let height = if i == 1 { 28 } else { 24 };
    s.push_str(&format!(r#"<row r="{i}" ht="{height}" customHeight="1">"#));
    for (j, (text, style)) in fields.iter().enumerate() {
        let col = (b'A' + j as u8) as char;
        if text.is_empty() {
            // Keep the row rule continuous. A styled blank has no numeric
            // value and must never turn an unresolved difference into zero.
            s.push_str(&format!(r#"<c r="{col}{i}" s="{style}"/>"#));
            continue;
        }
        if matches!(*style, 2 | 4) {
            s.push_str(&format!(
                r#"<c r="{col}{i}" s="{style}" t="n"><v>{text}</v></c>"#
            ))
        } else {
            s.push_str(&format!(
                r#"<c r="{col}{i}" s="{style}" t="inlineStr"><is><t>{}</t></is></c>"#,
                xml(text)
            ))
        }
    }
    s.push_str("</row>");
}
fn start(headers: &[&str], width: usize) -> String {
    let mut s = format!(
        r#"<worksheet xmlns="{XLS}"><sheetViews><sheetView workbookViewId="0" showGridLines="0"><pane ySplit="1" topLeftCell="A2" activePane="bottomLeft" state="frozen"/></sheetView></sheetViews><cols><col min="1" max="1" width="{width}" customWidth="1"/><col min="2" max="4" width="28" customWidth="1"/><col min="5" max="5" width="24" customWidth="1"/></cols><sheetData>"#
    );
    line(
        &mut s,
        1,
        &headers
            .iter()
            .enumerate()
            .map(|(i, h)| {
                (
                    *h,
                    if i == 3 || headers.len() == 5 && matches!(i, 1 | 2) {
                        7
                    } else {
                        1
                    },
                )
            })
            .collect::<Vec<_>>(),
    );
    s
}
pub(super) fn workbook(v: &View) -> Result<Vec<u8>> {
    let cur = &v.currency;
    let width = v
        .rows
        .iter()
        .map(|r| r.reference.len() * 2 + 5)
        .max()
        .unwrap_or_default()
        .max(28);
    let mut sheet = start(
        &[
            "Reference",
            &format!("Statement · {cur}"),
            &format!("Ledger · {cur}"),
            "Difference",
            "Status",
        ],
        width,
    );
    let mut audit = start(
        &[
            "Reference",
            "Source",
            "Location",
            &format!("Amount · {cur}"),
        ],
        width,
    );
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
        let indicator = if row.status == "matched" { 6 } else { 3 };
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
            ("All source entries", 5),
            (&t.statement, 4),
            (&t.ledger, 4),
            (&t.delta, 4),
            (&format!("Review   {}", t.exceptions), 5),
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
