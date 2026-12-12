// SPDX-License-Identifier: MIT
use super::{chart::Bins, *};
const NS: &str = "http://schemas.openxmlformats.org/spreadsheetml/2006/main";
const BOOK: &str = "xl/workbook.xml";
const BANDS: [&str; 4] = [INK, GREEN, MINT, PAPER];

fn styles() -> String {
    let mut fonts = String::new();
    for (size, color, bold) in [
        (11, INK, false),
        (17, "FFFFFF", true),
        (11, "FFFFFF", true),
        (11, GREEN, true),
        (11, MUTED, false),
        (18, GREEN, true),
    ] {
        let emphasis = if bold { "<b/>" } else { "" };
        // CT_Font child order is significant to OpenXmlValidator.
        fonts.push_str(&format!(r#"<font>{emphasis}<sz val="{size}"/><color rgb="FF{color}"/><name val="Calibri"/></font>"#));
    }
    let fills:String=BANDS.into_iter().map(|color|format!(r#"<fill><patternFill patternType="solid"><fgColor rgb="FF{color}"/><bgColor indexed="64"/></patternFill></fill>"#)).collect();
    // plain, title, labels, field, annotation, metric, alternating row
    let formats:String=[(0,0),(1,2),(2,3),(3,4),(4,5),(5,0),(0,5)].into_iter().map(|(font,fill)|format!(
        r#"<xf numFmtId="0" fontId="{font}" fillId="{fill}" borderId="0" xfId="0" applyFont="1" applyFill="1" applyAlignment="1"><alignment vertical="center" wrapText="1" indent="1" horizontal="left"/></xf>"#
    )).collect();
    format!(
        r#"<styleSheet xmlns="{NS}"><fonts count="6">{fonts}</fonts>
<fills count="6"><fill><patternFill patternType="none"/></fill><fill><patternFill patternType="gray125"/></fill>{fills}</fills>
<borders count="1"><border><left/><right/><top/><bottom/><diagonal/></border></borders>
<cellStyleXfs count="1"><xf numFmtId="0" fontId="0" fillId="0" borderId="0"/></cellStyleXfs>
<cellXfs count="7">{formats}</cellXfs><cellStyles count="1"><cellStyle name="Normal" xfId="0" builtinId="0"/></cellStyles>
<tableStyles count="0" defaultTableStyle="TableStyleLight1" defaultPivotStyle="PivotStyleLight16"/></styleSheet>"#
    )
}
enum Cell<'a> {
    Text(&'a str),
    Number(usize),
}
fn col(i: usize) -> char {
    (b'A' + i as u8) as char
}

struct Sheet {
    body: String,
    widths: Vec<usize>,
    row: usize,
    merges: Vec<String>,
}
impl Sheet {
    fn new(widths: &[usize], freeze: usize) -> Self {
        let columns: String = widths
            .iter()
            .enumerate()
            .map(|(i, w)| {
                let k = i + 1;
                format!(r#"<col min="{k}" max="{k}" width="{w}" customWidth="1"/>"#)
            })
            .collect();
        let pane = if freeze > 0 {
            format!(
                r#"<pane ySplit="{freeze}" topLeftCell="A{}" activePane="bottomLeft" state="frozen"/>"#,
                freeze + 1
            )
        } else {
            String::new()
        };
        let body = format!(
            r#"<worksheet xmlns="{NS}" xmlns:r="{DOC}"><sheetViews><sheetView showGridLines="0" workbookViewId="0">{pane}</sheetView></sheetViews><sheetFormatPr defaultRowHeight="20"/><cols>{columns}</cols><sheetData>"#
        );
        Self {
            body,
            widths: widths.into(),
            row: 0,
            merges: vec![],
        }
    }
    fn line(&mut self, cells: &[Cell<'_>], styles: &[usize], min: usize, merged: bool) {
        self.row += 1;
        let r = self.row;
        let mut height = min;
        let mut items = String::new();
        for (i, cell) in cells.iter().enumerate() {
            let s = styles[i % styles.len()];
            let id = format!("{}{r}", col(i));
            match cell {
                // Excel rounds numbers longer than 15 digits. A source
                // identifier must remain byte-for-byte traceable.
                Cell::Number(n) if n.to_string().len() > 15 => items.push_str(&format!(
                    r#"<c r="{id}" s="{s}" t="inlineStr"><is><t>{n}</t></is></c>"#
                )),
                Cell::Number(n) => {
                    items.push_str(&format!(r#"<c r="{id}" s="{s}"><v>{n}</v></c>"#))
                }
                Cell::Text(value) => {
                    let label = clean(value);
                    let w = if merged {
                        self.widths.iter().sum()
                    } else {
                        self.widths[i]
                    };
                    let room = w.saturating_sub(5).max(4) as f32 * if s == 1 { 0.25 } else { 0.40 };
                    let n = if s == 2 {
                        1
                    } else {
                        (label.chars().map(width).sum::<f32>() / room).ceil() as usize
                    };
                    height = height.max(12 + n * if s == 1 { 25 } else { 17 });
                    items.push_str(&format!(r#"<c r="{id}" s="{s}" t="inlineStr"><is><t xml:space="preserve">{}</t></is></c>"#,escape(&label)))
                }
            }
        }
        // Excel's maximum row height is 409 points. Large source fields
        // remain complete and editable through the formula bar.
        self.body.push_str(&format!(
            r#"<row r="{r}" ht="{}" customHeight="1">{items}</row>"#,
            height.min(406)
        ));
        if merged {
            self.merges.push(format!(
                r#"<mergeCell ref="A{r}:{}{r}"/>"#,
                col(self.widths.len() - 1)
            ))
        }
    }
    fn title(&mut self, text: &str, style: usize) {
        self.line(
            &[Cell::Text(text)],
            &[style],
            if style == 1 { 44 } else { 32 },
            true,
        )
    }
    fn header(&mut self, fields: &[&str]) {
        self.line(
            &fields.iter().map(|s| Cell::Text(s)).collect::<Vec<_>>(),
            &[2],
            34,
            false,
        )
    }
    fn finish(mut self, extra: &str) -> String {
        self.body.push_str("</sheetData>");
        if !self.merges.is_empty() {
            self.body.push_str(&format!(
                r#"<mergeCells count="{}">{}</mergeCells>"#,
                self.merges.len(),
                self.merges.concat()
            ))
        }
        self.body.push_str(extra);
        self.body + "</worksheet>"
    }
}
fn table(fields: &[&str], n: usize) -> String {
    let range = format!("A4:{}{}", col(fields.len() - 1), 4 + n);
    let cols: String = fields
        .iter()
        .enumerate()
        .map(|(i, label)| format!(r#"<tableColumn id="{}" name="{}"/>"#, i + 1, escape(label)))
        .collect();
    format!(
        r#"<table xmlns="{NS}" id="1" name="Sources" displayName="Sources" ref="{range}" totalsRowShown="0"><autoFilter ref="{range}"/><tableColumns count="{}">{cols}</tableColumns><tableStyleInfo name="TableStyleLight1" showFirstColumn="0" showLastColumn="0" showRowStripes="0" showColumnStripes="0"/></table>"#,
        fields.len()
    )
}
fn evidence(p: &mut Package, b: &Brief) -> Result<()> {
    use Cell::*;
    let fields = [
        "ID",
        "Source title",
        "Year",
        "Evidence",
        "Excerpt",
        "Authors",
        "Publication",
        "DOI",
        "URL",
        "Provider",
        "Digest",
    ];
    let mut s = Sheet::new(&[11, 53, 13, 18, 60, 44, 38, 40, 54, 24, 44], 4);
    s.title("Source register", 1);
    s.title("Use the numbered IDs to trace each finding. URLs are plain text. Select long fields to read their full contents in the formula bar.",4);
    s.line(&[], &[], 9, false);
    s.header(&fields);
    for (i, v) in b.sources.iter().enumerate() {
        let year = if v.year == 0 {
            Text("—")
        } else {
            Number(v.year as usize)
        };
        let row = [
            Number(v.id),
            Text(&v.title),
            year,
            Text(&v.kind),
            Text(&v.excerpt),
            Text(&v.authors),
            Text(&v.venue),
            Text(&v.doi),
            Text(&v.url),
            Text(&v.provider),
            Text(&v.digest),
        ];
        s.line(&row, &[if i % 2 == 0 { 0 } else { 6 }], 44, false)
    }
    p.xml(
        "xl/tables/table1.xml",
        "spreadsheetml.table+xml",
        table(&fields, b.sources.len()),
    )?;
    p.rels(
        "xl/worksheets/sheet2.xml",
        &[("table", "../tables/table1.xml".into())],
    )?;
    sheet(
        p,
        2,
        s.finish(r#"<tableParts count="1"><tablePart r:id="rId1"/></tableParts>"#),
    )
}
fn overview(p: &mut Package, b: &Brief) -> Result<()> {
    use Cell::*;
    let mut s = Sheet::new(&[28, 26, 12, 12, 12, 12, 12, 12, 12, 12], 0);
    s.title(&b.topic, 1);
    s.title(
        &format!("SwarmOS   /   Research brief     ·     {} UTC", b.date),
        4,
    );
    s.line(&[], &[], 12, false);
    s.line(
        &[
            Text("Evidence"),
            Text("Records"),
            Text(""),
            Text("Publication year"),
        ],
        &[2],
        36,
        false,
    );
    s.merges.push(r#"<mergeCell ref="D4:J4"/>"#.into());
    let count = abstracts(b);
    for (label, value) in [
        ("Requested", b.requested),
        ("Included", b.sources.len()),
        ("With abstracts", count),
        ("Metadata only", b.sources.len() - count),
        ("Findings", b.findings.len()),
        ("Cautions", b.cautions.len()),
    ] {
        s.line(&[Text(label), Number(value)], &[3, 5], 46, false)
    }
    s.line(&[], &[], 15, false);
    s.title("Reading the workbook", 3);
    s.title("Evidence contains the complete source register. Findings lists the cited observations. Cautions records the supplied limitations. Coverage holds the editable chart data.",4);
    s.title("The chart counts included records by publication year, grouping earlier years when necessary. The counts describe this search, not the strength of the evidence.",4);
    s.title("Counts reflect the exported snapshot. Editing the Coverage sheet updates the chart independently of the source register.",4);
    let drawing = format!(
        r#"<xdr:wsDr xmlns:xdr="http://schemas.openxmlformats.org/drawingml/2006/spreadsheetDrawing" xmlns:a="{DRAW}" xmlns:r="{DOC}">
<xdr:twoCellAnchor><xdr:from><xdr:col>3</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>4</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:from>
<xdr:to><xdr:col>10</xdr:col><xdr:colOff>0</xdr:colOff><xdr:row>10</xdr:row><xdr:rowOff>0</xdr:rowOff></xdr:to>
<xdr:graphicFrame><xdr:nvGraphicFramePr><xdr:cNvPr id="2" name="Publication year"/><xdr:cNvGraphicFramePr/></xdr:nvGraphicFramePr>
<xdr:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/></xdr:xfrm>
<a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/chart"><c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId1"/></a:graphicData></a:graphic>
</xdr:graphicFrame><xdr:clientData/></xdr:twoCellAnchor></xdr:wsDr>"#
    );
    p.xml("xl/drawings/drawing1.xml", "drawing+xml", drawing)?;
    p.rels(
        "xl/drawings/drawing1.xml",
        &[("chart", "../charts/chart1.xml".into())],
    )?;
    p.rels(
        "xl/worksheets/sheet1.xml",
        &[("drawing", "../drawings/drawing1.xml".into())],
    )?;
    sheet(p, 1, s.finish(r#"<drawing r:id="rId1"/>"#))
}
fn sheet(p: &mut Package, id: usize, xml: String) -> Result<()> {
    p.xml(
        &format!("xl/worksheets/sheet{id}.xml"),
        "spreadsheetml.worksheet+xml",
        xml,
    )
}
fn notes(p: &mut Package, b: &Brief) -> Result<()> {
    use Cell::*;
    let mut s = Sheet::new(&[36, 82, 32], 2);
    s.title("Cited findings", 1);
    s.header(&["Finding", "Observation", "Source IDs"]);
    if b.findings.is_empty() {
        s.title(
            "No findings were supplied. The Evidence sheet contains the source records.",
            4,
        )
    }
    for f in &b.findings {
        s.line(
            &[Text(&f.title), Text(&f.text), Text(&refs(&f.citations))],
            &[3, 0, 4],
            56,
            false,
        )
    }
    sheet(p, 3, s.finish(""))?;
    let mut s = Sheet::new(&[14, 105], 2);
    s.title("Cautions", 1);
    s.header(&["No.", "Limitation"]);
    if b.cautions.is_empty() {
        s.title("No cautions were supplied.", 4)
    }
    for (i, c) in b.cautions.iter().enumerate() {
        s.line(&[Number(i + 1), Text(c)], &[3, 0], 48, false)
    }
    sheet(p, 4, s.finish(""))
}
pub(super) fn build(b: Option<&Brief>, bins: &Bins) -> Result<Vec<u8>> {
    let mut p = Package::new(BOOK)?;
    let names: &[&str] = if let Some(b) = b {
        overview(&mut p, b)?;
        evidence(&mut p, b)?;
        notes(&mut p, b)?;
        chart::add(&mut p, bins, false)?;
        &["Overview", "Evidence", "Findings", "Cautions", "Coverage"]
    } else {
        &["Coverage"]
    };
    let mut entries = String::new();
    let mut links = Vec::new();
    for (i, name) in names.iter().enumerate() {
        let id = i + 1;
        entries.push_str(&format!(
            r#"<sheet name="{name}" sheetId="{id}" r:id="rId{id}"/>"#
        ));
        links.push(("worksheet", format!("worksheets/sheet{id}.xml")));
    }
    let mut data = Sheet::new(&[33, 24], 1);
    data.header(&["Publication year", "Sources"]);
    for (period, n) in bins {
        data.line(&[Cell::Text(period), Cell::Number(*n)], &[4, 5], 38, false)
    }
    sheet(&mut p, names.len(), data.finish(""))?;
    links.push(("styles", "styles.xml".into()));
    p.rels(BOOK, &links)?;
    p.xml("xl/styles.xml", "spreadsheetml.styles+xml", styles())?;
    p.xml(BOOK,"spreadsheetml.sheet.main+xml",format!(r#"<workbook xmlns="{NS}" xmlns:r="{DOC}"><bookViews><workbookView activeTab="0"/></bookViews><sheets>{entries}</sheets></workbook>"#))?;
    p.finish()
}
