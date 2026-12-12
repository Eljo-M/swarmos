// SPDX-License-Identifier: MIT
//! 16:9 PresentationML. All geometry below is expressed in points.
use super::{chart::Bins, *};
const PRES: &str = "http://schemas.openxmlformats.org/presentationml/2006/main";
const ROOT: &str = "ppt/presentation.xml";
const LAYOUT: &str = "ppt/slideLayouts/slideLayout1.xml";
const MASTER: &str = "ppt/slideMasters/slideMaster1.xml";
const GROUP: &str = r#"<p:nvGrpSpPr><p:cNvPr id="1" name=""/><p:cNvGrpSpPr/><p:nvPr/></p:nvGrpSpPr><p:grpSpPr><a:xfrm><a:off x="0" y="0"/><a:ext cx="0" cy="0"/><a:chOff x="0" y="0"/><a:chExt cx="0" cy="0"/></a:xfrm></p:grpSpPr>"#;
const MAP: &str = r#"<p:clrMapOvr><a:masterClrMapping/></p:clrMapOvr>"#;

fn shell(p: &mut Package, n: usize) -> Result<()> {
    let mut links = vec![("slideMaster", "slideMasters/slideMaster1.xml".into())];
    let mut ids = String::new();
    for i in 1..=n {
        links.push(("slide", format!("slides/slide{i}.xml")));
        ids.push_str(&format!(
            r#"<p:sldId id="{}" r:id="rId{}"/>"#,
            255 + i,
            i + 1
        ));
    }
    p.xml(ROOT,"presentationml.presentation.main+xml",format!(r#"<p:presentation xmlns:p="{PRES}" xmlns:r="{DOC}" xmlns:a="{DRAW}">
<p:sldMasterIdLst><p:sldMasterId id="2147483648" r:id="rId1"/></p:sldMasterIdLst><p:sldIdLst>{ids}</p:sldIdLst>
<p:sldSz cx="12192000" cy="6858000" type="screen16x9"/><p:notesSz cx="6858000" cy="9144000"/></p:presentation>"#))?;
    p.rels(ROOT, &links)?;
    p.xml(MASTER,"presentationml.slideMaster+xml",format!(r#"<p:sldMaster xmlns:p="{PRES}" xmlns:r="{DOC}" xmlns:a="{DRAW}">
<p:cSld><p:spTree>{GROUP}</p:spTree></p:cSld>
<p:clrMap bg1="lt1" tx1="dk1" bg2="lt2" tx2="dk2" accent1="accent1" accent2="accent2" accent3="accent3" accent4="accent4" accent5="accent5" accent6="accent6" hlink="hlink" folHlink="folHlink"/>
<p:sldLayoutIdLst><p:sldLayoutId id="2147483649" r:id="rId1"/></p:sldLayoutIdLst>
<p:txStyles><p:titleStyle/><p:bodyStyle/><p:otherStyle/></p:txStyles></p:sldMaster>"#))?;
    p.rels(
        MASTER,
        &[
            ("slideLayout", "../slideLayouts/slideLayout1.xml".into()),
            ("theme", "../theme/theme1.xml".into()),
        ],
    )?;
    p.xml(LAYOUT,"presentationml.slideLayout+xml",format!(r#"<p:sldLayout xmlns:p="{PRES}" xmlns:a="{DRAW}" type="blank" preserve="1"><p:cSld name="Paper"><p:spTree>{GROUP}</p:spTree></p:cSld>{MAP}</p:sldLayout>"#))?;
    p.rels(
        LAYOUT,
        &[("slideMaster", "../slideMasters/slideMaster1.xml".into())],
    )?;
    p.xml(
        "ppt/theme/theme1.xml",
        "theme+xml",
        include_str!("theme.xml"),
    )
}
fn emu(pt: u32) -> u32 {
    pt * 12700
}
fn rect([x, y, w, h]: [u32; 4]) -> String {
    debug_assert!(x + w <= 960 && y + h <= 540 && w > 0 && h > 0);
    format!(
        r#"<a:off x="{}" y="{}"/><a:ext cx="{}" cy="{}"/>"#,
        emu(x),
        emu(y),
        emu(w),
        emu(h)
    )
}

// Prefer word boundaries. Break oversized tokens safely at Unicode scalars.
// If a display excerpt is needed, mark the omission explicitly. Complete
// source fields, observation text and all citations remain in the workbook.
fn lines(text: &str, space: f32, max: usize) -> Vec<String> {
    let mut all = Vec::new();
    let mut line = String::new();
    let mut used = 0.;
    for word in text.split_whitespace() {
        let w = word.chars().map(width).sum::<f32>();
        if !line.is_empty() {
            if used + width(' ') + w <= space {
                line.push(' ');
                used += width(' ');
            } else {
                all.push(std::mem::take(&mut line));
                used = 0.;
            }
        }
        for c in word.chars() {
            if used + width(c) > space && !line.is_empty() {
                all.push(std::mem::take(&mut line));
                used = 0.;
            }
            line.push(c);
            used += width(c);
        }
        if all.len() > max {
            break;
        }
    }
    if !line.is_empty() || all.is_empty() {
        all.push(line)
    }
    if all.len() > max {
        all.truncate(max);
        let row = &mut all[max - 1];
        while !row.is_empty() && row.chars().map(width).sum::<f32>() + width('…') > space {
            row.pop();
        }
        row.push('…');
    }
    all
}
#[derive(Clone, Copy)]
struct Font(u32, &'static str, bool);
impl Font {
    fn paragraphs(self, text: &str, w: u32, h: u32) -> String {
        let Self(size, color, bold) = self;
        let face = if size >= 28 { "Cambria" } else { "Calibri" };
        let step = (size * 123).div_ceil(100);
        let n = ((h.saturating_sub(2)) / step).max(1);
        let rows = lines(&clean(text), w as f32 / (size as f32 * 1.04), n as usize);
        rows.into_iter().map(|row|{
            format!(r#"<a:p><a:pPr algn="l"><a:lnSpc><a:spcPts val="{}"/></a:lnSpc><a:spcBef><a:spcPts val="0"/></a:spcBef><a:spcAft><a:spcPts val="0"/></a:spcAft><a:buNone/></a:pPr>
<a:r><a:rPr lang="en-US" sz="{}" b="{}"><a:solidFill><a:srgbClr val="{color}"/></a:solidFill><a:latin typeface="{face}"/></a:rPr><a:t>{}</a:t></a:r></a:p>"#,
                step*100,size*100,u8::from(bold),escape(&row))
        }).collect()
    }
}
struct Slide {
    body: String,
    count: usize,
    chart: bool,
    bg: &'static str,
}
impl Slide {
    fn new(bg: &'static str) -> Self {
        Self {
            body: String::new(),
            count: 1,
            chart: false,
            bg,
        }
    }
    fn label(&mut self, name: &str, bounds: [u32; 4], font: Font, text: &str) {
        self.count += 1;
        let geometry = rect(bounds);
        let paragraphs = font.paragraphs(text, bounds[2], bounds[3]);
        self.body.push_str(&format!(r#"<p:sp><p:nvSpPr><p:cNvPr id="{}" name="{name}"/><p:cNvSpPr txBox="1"/><p:nvPr/></p:nvSpPr>
<p:spPr><a:xfrm>{geometry}</a:xfrm><a:prstGeom prst="rect"><a:avLst/></a:prstGeom><a:noFill/><a:ln><a:noFill/></a:ln></p:spPr>
<p:txBody><a:bodyPr wrap="none" lIns="0" tIns="0" rIns="0" bIns="0" anchor="t"><a:normAutofit/></a:bodyPr><a:lstStyle/>{paragraphs}</p:txBody></p:sp>"#,self.count));
    }
    fn heading(section: &str, title: &str) -> Self {
        let mut s = Self::new(PAPER);
        s.label("Section", [50, 28, 856, 21], Font(12, GREEN, true), section);
        s.label("Heading", [48, 58, 864, 53], Font(34, INK, false), title);
        s
    }
    fn graphic(&mut self, name: &str, bounds: [u32; 4], kind: &str, graphic: &str) {
        self.count += 1;
        let geometry = rect(bounds);
        self.body.push_str(&format!(r#"<p:graphicFrame><p:nvGraphicFramePr><p:cNvPr id="{}" name="{name}"/><p:cNvGraphicFramePr/><p:nvPr/></p:nvGraphicFramePr>
<p:xfrm>{geometry}</p:xfrm><a:graphic><a:graphicData uri="http://schemas.openxmlformats.org/drawingml/2006/{kind}">{graphic}</a:graphicData></a:graphic></p:graphicFrame>"#,self.count));
    }
    fn save(mut self, p: &mut Package, idx: usize, n: usize, date: &str) -> Result<()> {
        let ink = if self.bg == GREEN { MINT } else { MUTED };
        self.label(
            "Publication",
            [50, 500, 695, 21],
            Font(12, ink, false),
            &format!("SwarmOS   /   Research      ·      {date} UTC"),
        );
        self.label(
            "Slide number",
            [838, 500, 80, 21],
            Font(12, ink, true),
            &format!("{idx:02}  /  {n:02}"),
        );
        let path = format!("ppt/slides/slide{idx}.xml");
        let mut links = vec![("slideLayout", "../slideLayouts/slideLayout1.xml".into())];
        if self.chart {
            links.push(("chart", "../charts/chart1.xml".into()))
        }
        p.rels(&path, &links)?;
        p.xml(&path,"presentationml.slide+xml",format!(r#"<p:sld xmlns:p="{PRES}" xmlns:a="{DRAW}" xmlns:r="{DOC}"><p:cSld><p:bg><p:bgPr><a:solidFill><a:srgbClr val="{}"/></a:solidFill><a:effectLst/></p:bgPr></p:bg><p:spTree>{GROUP}{}</p:spTree></p:cSld>{MAP}</p:sld>"#,self.bg,self.body))
    }
}

fn cover(b: &Brief) -> Slide {
    let mut s = Slide::new(GREEN);
    s.label(
        "Series",
        [50, 42, 850, 30],
        Font(14, MINT, true),
        "RESEARCH BRIEF",
    );
    let ink = b.topic.chars().map(width).sum::<f32>();
    let size = if ink < 45. {
        51
    } else if ink < 90. {
        38
    } else if ink < 132. {
        32
    } else {
        28
    };
    s.label(
        "Topic",
        [48, 110, 864, 278],
        Font(size, PAPER, false),
        &b.topic,
    );
    let synopsis = format!(
        "{} included     /     {} requested     /     {} with abstracts",
        b.sources.len(),
        b.requested,
        abstracts(b)
    );
    s.label(
        "Search scope",
        [50, 419, 850, 45],
        Font(19, PAPER, false),
        &synopsis,
    );
    s
}
fn coverage(b: &Brief) -> Slide {
    let mut s = Slide::heading("EVIDENCE", "Publication years in this search");
    s.graphic("Source count by publication year",[48,127,519,298],"chart",r#"<c:chart xmlns:c="http://schemas.openxmlformats.org/drawingml/2006/chart" r:id="rId2"/>"#);
    s.chart = true;
    for (i, (k, t)) in [
        (abstracts(b), "Records with abstracts"),
        (b.sources.len() - abstracts(b), "Metadata only"),
    ]
    .iter()
    .enumerate()
    {
        let y = 128 + 116 * i as u32;
        s.label(
            "Record count",
            [615, y, 265, 60],
            Font(40, GREEN, false),
            &k.to_string(),
        );
        s.label(
            "Evidence type",
            [616, y + 60, 289, 42],
            Font(17, INK, true),
            t,
        );
    }
    s.label("Coverage note",[615,368,290,101],Font(14,MUTED,false),"Metadata supplies bibliographic details. Read the original studies before relying on a conclusion.");
    s.label(
        "Counting rule",
        [50, 437, 520, 40],
        Font(13, MUTED, false),
        "Each record in this search counts once.",
    );
    s
}
fn findings(b: &Brief, pages: &mut Vec<Slide>) {
    if b.findings.is_empty() {
        return;
    }
    let per = if b.findings.len() <= 3 { 1 } else { 2 };
    for (page, chunk) in b.findings.chunks(per).enumerate() {
        let mut s = Slide::heading("SYNTHESIS", "Findings and supporting sources");
        let single = chunk.len() == 1;
        for (j, f) in chunk.iter().enumerate() {
            let y = if single { 142 } else { 119 + j as u32 * 187 };
            let num = page * per + j + 1;
            s.label(
                "Finding number",
                [50, y, 56, 39],
                Font(20, GREEN, true),
                &format!("{num:02}"),
            );
            let (head, body, refs_height, title, copy) = if single {
                (72, 185, 61, 24, 19)
            } else {
                (49, 99, 32, 18, 15)
            };
            s.label(
                "Finding title",
                [117, y, 795, head],
                Font(title, INK, true),
                &f.title,
            );
            s.label(
                "Observation",
                [117, y + head, 795, body],
                Font(copy, INK, false),
                &f.text,
            );
            s.label(
                "Source IDs",
                [117, y + head + body, 795, refs_height],
                Font(12, GREEN, true),
                &format!("Sources   {}", refs(&f.citations)),
            );
        }
        pages.push(s);
    }
}
fn cautions(b: &Brief, pages: &mut Vec<Slide>) {
    if b.cautions.is_empty() {
        return;
    }
    // Four ordinary notes fit a single page. If any needs more than four
    // lines, balance the pages in pairs rather than orphaning a final note.
    let long = b
        .cautions
        .iter()
        .any(|text| lines(&clean(text), 788. / (16. * 1.04), 5).len() > 4);
    let per = if long && b.cautions.len() == 4 { 2 } else { 4 };
    for (page, chunk) in b.cautions.chunks(per).enumerate() {
        let mut s = Slide::heading("INTERPRETATION", "Limits of the evidence");
        let (top, pitch, body) = match chunk.len() {
            1 => (161, 305, 22),
            2 => (140, 164, 18),
            3 => (133, 119, 16),
            _ => (125, 92, 16),
        };
        for (j, text) in chunk.iter().enumerate() {
            let y = top + pitch * j as u32;
            s.label(
                "Caution number",
                [50, y, 60, 42],
                Font(20, GREEN, true),
                &format!("{:02}", page * per + j + 1),
            );
            s.label(
                "Caution",
                [117, y, 788, pitch - 9],
                Font(body, INK, false),
                text,
            );
        }
        pages.push(s);
    }
}
fn index_table(s: &mut Slide, rows: &[super::super::Source], left: u32, wide: bool) {
    let digits = rows
        .iter()
        .map(|s| s.id.to_string().len() as u32)
        .max()
        .unwrap_or(1);
    let id_width = 40 + 10 * digits;
    let widths = if wide {
        let id = id_width.max(79);
        [id, 772 - id, 92]
    } else {
        let id = id_width.max(60);
        [id, 347 - id, 70]
    };
    let mut body = String::from("<a:tbl><a:tblPr firstRow=\"1\"/><a:tblGrid>");
    for w in widths {
        body.push_str(&format!(r#"<a:gridCol w="{}"/>"#, emu(w)))
    }
    body.push_str("</a:tblGrid>");
    let mut total = 0;
    for i in 0..=rows.len() {
        let header = i == 0;
        let h = if header { 34 } else { 57 };
        total += h;
        let labels = if header {
            ["ID".into(), "Title".into(), "Year".into()]
        } else {
            let r = &rows[i - 1];
            [
                format!("[{}]", r.id),
                r.title.clone(),
                if r.year == 0 {
                    "—".into()
                } else {
                    r.year.to_string()
                },
            ]
        };
        body.push_str(&format!(r#"<a:tr h="{}">"#, emu(h)));
        for (j, label) in labels.iter().enumerate() {
            let fill = if header {
                GREEN
            } else if i % 2 == 0 {
                MINT
            } else {
                PAPER
            };
            let color = if header {
                PAPER
            } else if j == 0 {
                GREEN
            } else {
                INK
            };
            let size = if header || !wide { 13 } else { 15 };
            let text = Font(size, color, header || j == 0).paragraphs(label, widths[j] - 17, h - 7);
            body.push_str(&format!(r#"<a:tc><a:txBody><a:bodyPr wrap="none"/><a:lstStyle/>{text}</a:txBody>
<a:tcPr marL="101600" marR="101600" marT="38100" marB="38100" anchor="ctr">
<a:lnL><a:noFill/></a:lnL><a:lnR><a:noFill/></a:lnR><a:lnT><a:noFill/></a:lnT><a:lnB><a:noFill/></a:lnB>
<a:solidFill><a:srgbClr val="{fill}"/></a:solidFill></a:tcPr></a:tc>"#))
        }
        body.push_str("</a:tr>");
    }
    body.push_str("</a:tbl>");
    s.graphic(
        "Source index",
        [left, 125, widths.iter().sum(), total],
        "table",
        &body,
    )
}
fn sources(b: &Brief, pages: &mut Vec<Slide>) {
    let group = if b.sources.len() <= 10 { 5 } else { 10 };
    for (i, chunk) in b.sources.chunks(group).enumerate() {
        let title = if b.sources.len() > group {
            format!("Source index   /   {:02}", i + 1)
        } else {
            "Source index".into()
        };
        let mut s = Slide::heading("REFERENCES", &title);
        let split = chunk.len().min(5);
        index_table(&mut s, &chunk[..split], 48, chunk.len() <= 5);
        if chunk.len() > 5 {
            index_table(&mut s, &chunk[5..], 495, false)
        }
        s.label("Reference guide",[50,455,860,38],Font(13,MUTED,false),"Match each ID to the Evidence sheet for full titles, authors, identifiers and URLs. An ellipsis marks shortened text.");
        pages.push(s)
    }
}
pub(super) fn build(b: &Brief, bins: &Bins) -> Result<Vec<u8>> {
    let mut pages = vec![cover(b), coverage(b)];
    findings(b, &mut pages);
    cautions(b, &mut pages);
    sources(b, &mut pages);
    let n = pages.len();
    let mut p = Package::new(ROOT)?;
    shell(&mut p, n)?;
    chart::add(&mut p, bins, true)?;
    p.part(
        "ppt/embeddings/Coverage.xlsx",
        "spreadsheetml.sheet",
        &sheets::build(None, bins)?,
    )?;
    for (i, page) in pages.into_iter().enumerate() {
        page.save(&mut p, i + 1, n, &clean(&b.date))?;
    }
    p.finish()
}
