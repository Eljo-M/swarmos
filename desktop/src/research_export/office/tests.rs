// SPDX-License-Identifier: MIT
use super::super::{Finding, Source};
use super::*;
use std::io::Read;
use zip::ZipArchive;

fn report(n: usize) -> Brief {
    let sources = (0..n)
        .map(|i| Source {
            id: 2 * i + 1,
            year: if i % 7 == 0 { 0 } else { 1990 + i as u16 },
            title: "=2+2 & <body> \"Example\"".into(),
            authors: "@Sample Author".into(),
            venue: "Journal of samples".into(),
            doi: "10.0000/example".into(),
            url: "https://example.invalid/path?first=a&last=b".into(),
            provider: "Fixture".into(),
            kind: if i % 3 == 0 {
                "metadata".into()
            } else {
                "abstract".into()
            },
            excerpt: "Synthetic excerpt\u{202e}\u{2066}\u{200b} _x202E_".into(),
            digest: "a".repeat(64),
        })
        .collect();
    Brief {
        topic: "Water, ecology & local policy".into(),
        date: "2026-01-01".into(),
        requested: 60,
        sources,
        findings: vec![Finding {
            title: "Observation".into(),
            text: "A <sample> observation".into(),
            citations: vec![1],
        }],
        cautions: vec!["The data are synthetic.".into()],
    }
}
fn part(file: &[u8], name: &str) -> Vec<u8> {
    let mut z = ZipArchive::new(Cursor::new(file)).unwrap();
    let mut bytes = vec![];
    z.by_name(name).unwrap().read_to_end(&mut bytes).unwrap();
    bytes
}
fn xml(file: &[u8], name: &str) -> String {
    String::from_utf8(part(file, name)).unwrap()
}
fn safe(file: &[u8]) {
    let mut z = ZipArchive::new(Cursor::new(file)).unwrap();
    for i in 0..z.len() {
        let mut item = z.by_index(i).unwrap();
        assert_eq!(item.compression(), CompressionMethod::Stored);
        assert!(!item.name().unwrap().contains("vba"));
        if item.name().unwrap().ends_with(".xlsx") {
            let mut nested = vec![];
            item.read_to_end(&mut nested).unwrap();
            safe(&nested);
            continue;
        }
        let mut s = String::new();
        item.read_to_string(&mut s).unwrap();
        for invalid in [
            "TargetMode=",
            "<f>",
            "<f ",
            "macro=",
            "<a:hlinkClick",
            "\u{202e}",
            "\u{2066}",
            "\u{200b}",
        ] {
            assert!(!s.contains(invalid), "unexpected {invalid}");
        }
        if item.name().unwrap().ends_with(".rels") {
            assert!(!s.contains("example.invalid"))
        }
    }
}
#[test]
fn native_excel_font_order_applies_to_embedded_chart_data_too() {
    let b = report(3);
    let styles = xml(&workbook(&b).unwrap(), "xl/styles.xml");
    let embedded = part(&deck(&b).unwrap(), "ppt/embeddings/Coverage.xlsx");
    assert_eq!(styles, xml(&embedded, "xl/styles.xml"));
    assert_eq!(styles.matches("<font>").count(), 6);
    for font in styles.split("<font>").skip(1) {
        let children = font.split("</font>").next().unwrap();
        let plain = children.strip_prefix("<b/>").unwrap_or(children);
        assert!(plain.starts_with("<sz "));
        assert!(plain.contains(r#"/><color rgb="FF"#));
        assert!(plain.ends_with(r#"/><name val="Calibri"/>"#));
    }
}

#[test]
fn spreadsheet_keeps_inert_evidence_and_native_table() {
    let b = report(3);
    let x = workbook(&b).unwrap();
    assert_eq!(x, workbook(&b).unwrap());
    safe(&x);
    let rows = xml(&x, "xl/worksheets/sheet2.xml");
    assert!(rows.contains(r#"r="B5" s="0" t="inlineStr""#));
    assert!(rows.contains("=2+2 &amp; &lt;body&gt;"));
    assert!(rows.contains("_x005F_x202E_"));
    assert!(rows.contains("first=a&amp;last=b"));
    assert!(rows.contains(r#"r="A7" s="0"><v>5</v>"#));
    assert!(xml(&x, "xl/tables/table1.xml").contains(r#"ref="A4:K7""#));
    assert!(xml(&x, "xl/charts/chart1.xml").contains("Coverage!$B$2:$B$4"));
    assert!(xml(&x, "xl/worksheets/sheet3.xml").contains("[1]"));
}
#[test]
fn presentation_has_editable_text_and_self_contained_chart() {
    let b = report(3);
    let d = deck(&b).unwrap();
    assert_eq!(d, deck(&b).unwrap());
    safe(&d);
    assert!(xml(&d, "ppt/slides/slide1.xml").contains("Water, ecology &amp; local policy"));
    assert!(xml(&d, "ppt/slides/slide2.xml").contains("<c:chart"));
    assert!(xml(&d, "ppt/slides/slide3.xml").contains("Sources [1]"));
    let index = xml(&d, "ppt/slides/slide5.xml");
    assert!(index.contains("<a:tbl>") && index.contains("[5]"));
    let embedded = part(&d, "ppt/embeddings/Coverage.xlsx");
    assert_eq!(
        xml(&embedded, "xl/worksheets/sheet1.xml"),
        xml(&workbook(&b).unwrap(), "xl/worksheets/sheet5.xml")
    );
    assert!(xml(&d, "ppt/charts/_rels/chart1.xml.rels").contains("../embeddings/Coverage.xlsx"));
}
#[test]
fn caution_pages_do_not_orphan_the_fourth_entry() {
    let mut b = report(4);
    b.cautions = vec!["One short note.".into(); 4];
    let d = deck(&b).unwrap();
    assert_eq!(
        xml(&d, "ppt/slides/slide4.xml")
            .matches("One short note.")
            .count(),
        4
    );
    assert!(xml(&d, "ppt/slides/slide5.xml").contains("<a:tbl>"));
    b.cautions = vec!["Wide ".repeat(80); 4];
    let d = deck(&b).unwrap();
    for slide in [4, 5] {
        assert_eq!(
            xml(&d, &format!("ppt/slides/slide{slide}.xml"))
                .matches("Caution number")
                .count(),
            2
        );
    }
}

#[test]
fn bounded_pages_and_honest_empty_results() {
    let mut b = report(60);
    b.topic = "研".repeat(160);
    b.findings = (0..6)
        .map(|_| Finding {
            title: "T".repeat(70),
            text: "Sample ".repeat(40),
            citations: vec![1, 3],
        })
        .collect();
    b.cautions = vec!["Example ".repeat(40); 4];
    let d = deck(&b).unwrap();
    assert!(d.len() < 8 * 1024 * 1024);
    assert_eq!(
        xml(&d, "ppt/presentation.xml").matches("<p:sldId ").count(),
        13
    );
    assert_eq!(chart::bins(&b).iter().map(|x| x.1).sum::<usize>(), 60);
    assert!(xml(&d, "ppt/slides/slide13.xml").contains("[119]"));
    b.findings.clear();
    b.cautions.clear();
    assert_eq!(
        xml(&deck(&b).unwrap(), "ppt/presentation.xml")
            .matches("<p:sldId ")
            .count(),
        8
    );
    let x = workbook(&b).unwrap();
    assert!(xml(&x, "xl/worksheets/sheet3.xml").contains("No findings were supplied"));
    assert!(xml(&x, "xl/worksheets/sheet4.xml").contains("No cautions were supplied"));
}
#[test]
fn reject_missing_duplicated_or_uncited_records_and_oversize_cells() {
    let mut b = report(2);
    b.findings[0].citations = vec![2];
    assert!(deck(&b).is_err());
    b.findings.clear();
    b.sources[1].id = 1;
    assert!(workbook(&b).is_err());
    b.sources.pop();
    b.sources[0].authors = "a".repeat(32768);
    assert!(workbook(&b).is_err());
    b.sources.clear();
    assert!(deck(&b).is_err());
}
