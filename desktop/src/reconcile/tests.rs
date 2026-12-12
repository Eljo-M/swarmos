// SPDX-License-Identifier: MIT
use super::*;

#[test]
#[ignore = "Fixed synthetic demonstration in the dedicated WSL guest. No Office or mail client."]
fn guest_all_dispositions() -> Result<()> {
    let scratch = Scratch::open();
    let stop = AtomicBool::new(false);
    let paths = [
        scratch.0.join("Statement.pdf"),
        scratch.0.join("Ledger.xlsx"),
    ];
    let cases = [
        ("000120", "500.00"),
        ("TX-002", "384.37"),
        ("DB-804", "60.00"),
        ("DB-804", "15.00"),
        ("SEC-44", "91.23"),
        ("CR-109", "-24.55"),
        ("OT-142", "212.00"),
    ];
    let mut stream = "BT /F1 12 Tf 72 720 Td 18 TL (Reference      Amount) Tj ".to_string();
    for (key, value) in cases {
        stream.push_str(&format!("T* ({key:<15}{value}) Tj "));
    }
    fs::write(&paths[0], pdf_content(&(stream + "ET\n"))).unwrap();
    let mut sheet = String::from(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>"#,
    );
    for (i, (key, value)) in [
        ("Reference", "Amount"),
        ("TX-002", "370.21"),
        ("000120", "500.00"),
        ("DB-804", "75.00"),
        ("CR-109", "-24.55"),
        ("OT-142", "212.00"),
        ("NEW-9", "88.90"),
    ]
    .iter()
    .enumerate()
    {
        let index = i + 1;
        let amount = if i == 0 {
            r#"t="inlineStr"><is><t>Amount</t></is>"#.to_owned()
        } else {
            format!("t=\"n\"><v>{value}</v>")
        };
        sheet.push_str(&format!(r#"<row r="{index}"><c r="A{index}" t="inlineStr"><is><t>{key}</t></is></c><c r="B{index}" {amount}</c></row>"#));
    }
    fs::write(
        &paths[1],
        fixture_sheet(sheet + "</sheetData></worksheet>", None),
    )
    .unwrap();
    let begin = Instant::now();
    let log = std::sync::Mutex::new(Vec::new());
    let trace = |slot: usize, stage: &'static str| {
        log.lock()
            .unwrap()
            .push((slot, stage, begin.elapsed().as_micros()))
    };
    let p = plan(
        paths.clone(),
        &fixture(),
        "dot".into(),
        "USD".into(),
        token(),
        &stop,
        trace,
    )?;
    let approval = p.preview.approval.clone();
    let view = bytes(&p.preview.view)?;
    let preview = bytes(&p.preview)?;
    let t = &p.preview.view.totals;
    assert_eq!((t.matched, t.exceptions, t.delta.as_str()), (3, 4, "16.49"));
    let done = export::execute(&scratch.0, p, &approval, &stop, trace)?;
    let (table, _) = completed(&scratch.0, &done)?;
    assert!(table.contains("DB-804\t\t\t\tduplicate\n"));
    let workbook = read_output(&scratch.0.join(&done.folder).join(NAMES[0]), LIMIT)?;
    let comparison = part(&workbook, "xl/worksheets/sheet1.xml");
    for address in ["B4", "C4", "D4", "B5", "D5", "C7", "D7"] {
        assert!(comparison.contains(&format!(r#"<c r="{address}" s="2"/>"#)));
    }
    assert!(table.contains("000120\t500.00\t500.00\t0.00\tmatched\n"));
    assert_eq!(done.anchor.count, 14);
    // Optional one-time export with an explicit fixed inventory. No identity,
    // user path or secret is copied out of the test process's private folder.
    if std::env::var("SWARM_KEEP_RECONCILE_QA").as_deref() == Ok("1") {
        let work = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .ok_or(FAILED)?
            .join("work");
        directory(&work)?;
        let name = format!("reconcile-qa-{}", token());
        let out = work.join(&name);
        fs::create_dir(&out).map_err(|_| FAILED)?;
        directory(&out)?;
        for p in &paths {
            create(&out.join(p.file_name().ok_or(FAILED)?), &source::load(p)?)?;
        }
        create(&out.join("view.json"), &view)?;
        create(&out.join("preview.json"), &preview)?;
        create(&out.join("native-table.tsv"), table.as_bytes())?;
        create(
            &out.join("events.json"),
            &bytes(&log.into_inner().unwrap())?,
        )?;
        let folder = out.join(&done.folder);
        fs::create_dir(&folder).map_err(|_| FAILED)?;
        for item in
            NAMES
                .into_iter()
                .chain(["plan.json", "files.json", "anchor.json", "receipts.jsonl"])
        {
            create(
                &folder.join(item),
                &read_output(&scratch.0.join(&done.folder).join(item), LIMIT)?,
            )?;
        }
        export::verify_files(&out, &done)?;
        let pin = bytes(
            &serde_json::json!({"anchor":done.anchor,"approval":approval,"view_sha256":hash(&view)}),
        )?;
        create(&out.join("pin.json"), &pin)?;
        println!(
            "Synthetic QA {name}/{} pin SHA256 {}",
            done.folder,
            hash(pin)
        );
    }
    Ok(())
}

use std::io::{Cursor, Read};
fn rows(items: &[(&str, &str)]) -> Vec<money::Raw> {
    items
        .iter()
        .enumerate()
        .map(|(i, (id, amount))| money::Raw {
            at: format!("R{}", i + 2),
            reference: id.to_string(),
            amount: amount.to_string(),
            numeric: false,
        })
        .collect()
}

#[test]
fn locale_precision_and_credit_rules() {
    for (s, sep, n) in [
        ("17", '.', 1700),
        ("003.7", '.', 370),
        ("-3.09", '.', -309),
        ("(0,09)", ',', -9),
        ("-0.00", '.', 0),
        ("9999999999999.99", '.', 999999999999999),
    ] {
        assert_eq!(money::parse(s, sep).unwrap(), n)
    }
    for s in [
        "",
        "+12",
        "-",
        "1.",
        ".3",
        "(1",
        "1)",
        "(-3)",
        "--1",
        "1,23",
        "1,234.00",
        "1.001",
        "-3e2",
        "1 234",
        "$1.00",
        "12\n",
        "NaN",
        "9.9.9",
        "12345678901234",
    ] {
        assert!(money::parse(s, '.').is_err(), "{s}")
    }
    assert!(money::parse("1.25", ',').is_err());
    assert!(options("dot", "JPY").is_err());
    assert!(options("auto", "USD").is_err());
    let too_large = rows(&[("A", "9999999999999.99"), ("B", "0.01")]);
    assert!(money::reconcile([too_large, rows(&[("A", "3")])], ["csv"; 2], "dot").is_err());
}

#[test]
fn missing_duplicates_case_and_nets_stay_distinct() -> Result<()> {
    let left = rows(&[
        ("001", "1.25"),
        ("B", "-1.20"),
        ("B", "0.20"),
        ("a", "3.25"),
        ("X", "1.0"),
    ]);
    let right = rows(&[("001", "1.25"), ("B", "-1"), ("A", "3.24"), ("X", "1.01")]);
    let (lines, t) = money::reconcile([left, right], ["csv"; 2], "dot")?;
    assert_eq!((t.matched, t.exceptions), (1, 4));
    assert_eq!(
        (t.statement.as_str(), t.ledger.as_str(), t.delta.as_str()),
        ("4.50", "4.50", "0.00")
    );
    assert_eq!(
        lines.iter().map(|x| x.status).collect::<Vec<_>>(),
        [
            "matched",
            "ledger_only",
            "duplicate",
            "variance",
            "statement_only"
        ]
    );
    assert_eq!(lines[2].statement.len(), 2);
    assert!(lines[2].delta.is_none());
    assert_eq!(lines[3].delta.as_deref(), Some("-0.01"));
    let native = money::native(&lines)?;
    assert!(
        native.contains("B\t\t\t\tduplicate\n")
            && native.contains("001\t1.25\t1.25\t0.00\tmatched\n")
    );
    assert!(money::native(&vec![lines[0].clone(); 101]).is_err());
    Ok(())
}

#[test]
fn rejects_unsafe_cells_unknown_locations_and_untrusted_projection() {
    for bad in [
        "=SUM(A2:A3)",
        "+1",
        "@cmd",
        "x\ty",
        "🔑",
        "a_x0021_",
        " A",
        "a\u{2066}",
        "1:3",
        "ABC.1/xx",
        "<a>",
    ] {
        assert!(money::reconcile(
            [rows(&[(bad, "12")]), rows(&[("2", "22")])],
            ["csv"; 2],
            "dot"
        )
        .is_err())
    }
    for bad in ["P0:L2", "P33:L4", "P1:L1", "P1:L8193", "P2:L2", "R2"] {
        let mut r = rows(&[("A", "1")]);
        r[0].at = bad.into();
        assert!(money::reconcile([r, rows(&[("A", "1")])], ["pdf", "csv"], "dot").is_err())
    }
    let mut r = rows(&[("A", "1.23")]);
    r[0].numeric = true;
    r[0].at = "A2:B2".into();
    let (_, totals) =
        money::reconcile([rows(&[("A", "1,23")]), r], ["csv", "xlsx"], "comma").unwrap();
    assert_eq!(totals.matched, 1);
}

fn simple_pdf() -> Vec<u8> {
    let content="BT /F1 12 Tf 72 720 Td 18 TL (Reference   Amount) Tj T* (BR1         125.07) Tj T* (BR2         -0.07) Tj ET\n";
    pdf_content(content)
}
fn pdf_content(content: &str) -> Vec<u8> {
    let stream = format!(
        "<< /Length {} >>\nstream\n{content}endstream",
        content.len()
    );
    let mut pdf = "%PDF-1.4\n".to_string();
    let mut index = String::new();
    for (i,obj) in ["<< /Type /Catalog /Pages 2 0 R >>","<< /Type /Pages /Kids [3 0 R] /Count 1 >>","<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 4 0 R >> >> /Contents 5 0 R >>","<< /Type /Font /Subtype /Type1 /BaseFont /Courier >>",&stream].iter().enumerate(){
        index.push_str(&format!("{:010} 00000 n \n",pdf.len()));
        pdf.push_str(&format!("{} 0 obj\n{obj}\nendobj\n",i+1));
    }
    pdf.push_str(&format!("xref\n0 6\n0000000000 65535 f \n{index}trailer\n<< /Size 6 /Root 1 0 R >>\nstartxref\n{}\n%%EOF\n",pdf.len()));
    pdf.into_bytes()
}
fn simple_xlsx(value: &str, extra: &str) -> Vec<u8> {
    let sheet = format!(
        r#"<worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData><row r="1"><c r="A1" t="inlineStr"><is><t>Reference</t></is></c><c r="B1" t="inlineStr"><is><t>Amount</t></is></c></row><row r="2"><c r="A2" t="inlineStr"><is><t>BR1</t></is></c><c r="B2"><v>125.07</v></c></row><row r="3"><c r="A3" t="inlineStr"><is><t>BR2</t></is></c><c r="B3">{value}</c></row></sheetData>{extra}</worksheet>"#
    );
    fixture_sheet(sheet, None)
}
fn fixture_sheet(sheet: String, number_style: Option<u32>) -> Vec<u8> {
    let mut parts=vec![
      ("xl/workbook.xml","spreadsheetml.sheet.main",r#"<workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets><sheet name="Ledger" sheetId="1" r:id="rId1"/></sheets></workbook>"#.into()),
      ("xl/_rels/workbook.xml.rels","",r#"<Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships"><Relationship Id="rId1" Target="worksheets/sheet1.xml" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet"/></Relationships>"#.into()),
      ("xl/worksheets/sheet1.xml","spreadsheetml.worksheet",sheet)
    ];
    if let Some(code) = number_style {
        parts.push(("xl/styles.xml","spreadsheetml.styles",format!(r#"<styleSheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><cellXfs count="1"><xf numFmtId="{code}"/></cellXfs></styleSheet>"#)));
    }
    render::package(parts).unwrap()
}
fn fixture() -> Guest {
    Guest {
        distro: "SwarmOS-L2".into(),
        user: "swarm".into(),
    }
}
struct Scratch(PathBuf);
impl Scratch {
    fn open() -> Self {
        let p = std::env::temp_dir().join(format!("sr-{}", token()));
        fs::create_dir(&p).unwrap();
        Self(p)
    }
    fn inputs(&self) -> [PathBuf; 2] {
        let paths = [self.0.join("Statement.pdf"), self.0.join("Ledger.xlsx")];
        fs::write(&paths[0], simple_pdf()).unwrap();
        fs::write(&paths[1], simple_xlsx("<v>-0.08</v>", "")).unwrap();
        paths
    }
}
impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

#[test]
fn refuses_aliases_and_stale_writers() {
    let scratch = Scratch::open();
    let paths = scratch.inputs();
    assert!(source::validate(&paths).is_ok());
    assert_eq!(source::load(&paths[0]).unwrap(), simple_pdf());
    assert!(source::validate(&[paths[0].clone(), paths[0].clone()]).is_err());
    for name in [
        "creDential.csv",
        "Bad.csv:stream",
        "LPT1.xlsx",
        "file\u{202e}.xlsx",
        "not-a-ledger.xlsm",
    ] {
        assert!(source::validate(&[paths[0].clone(), scratch.0.join(name)]).is_err())
    }
    fs::hard_link(&paths[1], scratch.0.join("alias.xlsx")).unwrap();
    assert!(source::load(&paths[1]).is_err());
}
fn extract(data: Vec<u8>, kind: &str) -> Result<Vec<money::Raw>> {
    guest::extract(&fixture(), kind, "dot", data, &AtomicBool::new(false))
}

#[test]
#[ignore = "Uses the dedicated SwarmOS-L2 guest, only synthetic inputs"]
fn guest_refuses_ambiguous_and_active_content() {
    let sheet = part(&simple_xlsx("<v>1.25</v>", ""), "xl/worksheets/sheet1.xml");
    for code in [0, 2, 4] {
        assert!(extract(fixture_sheet(sheet.clone(), Some(code)), "xlsx").is_ok())
    }
    for code in [1, 9, 14, 22, 37, 164] {
        assert!(extract(fixture_sheet(sheet.clone(), Some(code)), "xlsx").is_err())
    }
    assert!(extract(
        fixture_sheet(
            sheet.replace(r#"<row r="2">"#, r#"<row r="2" hidden="1">"#),
            None
        ),
        "xlsx"
    )
    .is_err());
    assert!(extract(simple_pdf(), "pdf").is_ok());
    assert!(extract(simple_xlsx("<v>1.20</v>", ""), "xlsx").is_ok());
    for (v, extra) in [
        ("<f>1+2</f><v>3</v>", ""),
        ("<v>12</v>", "<hyperlinks/>"),
        ("<v>1</v>", "<!DOCTYPE x>"),
        ("<v>1</v>", "<autoFilter/>"),
        ("<v>1.008</v>", ""),
    ] {
        assert!(extract(simple_xlsx(v, extra), "xlsx").is_err())
    }
    for s in [
        "Reference,Amount\nA,1.23\n",
        "Reference,Amount\n001,(0.03)\r\n",
    ] {
        assert!(extract(s.as_bytes().to_vec(), "csv").is_ok())
    }
    for s in [
        "Reference,Amount\n=1,1.23\n",
        "Reference,Amount\nA,1.23,extra",
        "Reference,Amount\nX,1.005",
        "Reference,Amount\nA,=B3",
        "X,Amount\nA,1",
    ] {
        assert!(extract(s.as_bytes().to_vec(), "csv").is_err())
    }
}

fn part(data: &[u8], name: &str) -> String {
    let mut z = zip::ZipArchive::new(Cursor::new(data)).unwrap();
    let mut body = String::new();
    z.by_name(name).unwrap().read_to_string(&mut body).unwrap();
    body
}

#[test]
#[ignore = "Synthetic PDF and XLSX with two isolated SwarmOS-L2 readers. No Office or mail client."]
fn guest_to_signed_bundle() -> Result<()> {
    let root = Scratch::open();
    let paths = root.inputs();
    let stop = AtomicBool::new(false);
    let make = || {
        plan(
            paths.clone(),
            &fixture(),
            "dot".into(),
            "USD".into(),
            token(),
            &stop,
            |_, _| {},
        )
    };
    let p = make()?;
    let approval = p.preview.approval.clone();
    assert!(p.check(&hash("other")).is_err());
    assert!(p.prompt().encode_utf16().count() < 3500);
    assert_eq!(p.preview.view.totals.delta, "0.01");
    assert_eq!(p.preview.view.rows[0].statement[0].at, "P1:L2");
    assert_eq!(p.preview.view.rows[1].ledger[0].at, "A3:B3");
    let done = export::execute(&root.0, p, &approval, &stop, |_, _| {})?;
    assert_eq!(done.anchor.count, 14);
    let (table, brief) = completed(&root.0, &done)?;
    assert!(table.ends_with("BR2\t-0.07\t-0.08\t0.01\tvariance\n"));
    assert!(brief.contains("USD 0.01"));
    let dir = root.0.join(&done.folder);
    let ledger = fs::read(dir.join(NAMES[0])).unwrap();
    let page = part(&ledger, "xl/worksheets/sheet1.xml");
    assert!(page.contains("<v>0.01</v>") && !page.contains("<f>"));
    let book = part(&ledger, "xl/worksheets/sheet2.xml");
    assert!(book.contains("P1:L2") && book.contains("A3:B3"));
    let doc = part(&fs::read(dir.join(NAMES[1])).unwrap(), "word/document.xml");
    assert!(doc.contains("USD 0.01") && !doc.contains("instrText"));
    let eml = fs::read_to_string(dir.join(NAMES[2])).unwrap();
    let headers = eml.split_once("\r\n\r\n").unwrap().0;
    assert!(headers.starts_with("X-Unsent: 1\r\nSubject:"));
    for field in ["to:", "cc:", "bcc:", "from:", "reply-to:"] {
        assert!(!headers
            .lines()
            .any(|line| line.to_lowercase().starts_with(field)))
    }
    let signed = fs::read_to_string(dir.join("plan.json")).unwrap();
    assert!(!signed.contains("Statement.pdf") && !signed.contains("BR1"));
    fs::write(dir.join(NAMES[2]), "tamper").unwrap();
    assert!(completed(&root.0, &done).is_err());
    let mut p = make()?;
    let approval = p.preview.approval.clone();
    p.preview.view.brief.push('!');
    assert!(p.check(&approval).is_err());
    p.preview.view.brief.pop();
    fs::write(&paths[0], "altered").unwrap();
    assert!(export::execute(&root.0, p, &approval, &stop, |_, _| {}).is_err());
    assert!(guest::extract(&fixture(), "csv", "dot", vec![], &AtomicBool::new(true)).is_err());
    Ok(())
}
