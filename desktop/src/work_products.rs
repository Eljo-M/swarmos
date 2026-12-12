// SPDX-License-Identifier: MIT
//! Pure renderers for approved local work. No filesystem, network or application calls.
use base64::{engine::general_purpose::STANDARD, Engine};
use sha2::{Digest, Sha256};

#[derive(Debug)]
pub struct Product {
    pub bytes: Vec<u8>,
    pub text: String,
    pub extension: &'static str,
}

pub fn extension(tool: &str) -> Option<&'static str> {
    match tool {
        "report" | "checklist" => Some("md"),
        "mail" => Some("eml"),
        "page" => Some("html"),
        _ => None,
    }
}

const LIMIT: usize = 16_000;

fn clean(input: &str) -> Result<String, String> {
    let s = input.replace("\r\n", "\n");
    if s.trim().is_empty() || s.chars().any(|c| {
        (c.is_control() && c != '\n' && c != '\t')
            || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' | '\u{2028}'..='\u{202e}' | '\u{2066}'..='\u{2069}' | '\u{feff}')
    }) {
        return Err("Use nonempty text without control or direction override characters.".into());
    }
    Ok(s)
}

pub fn render(tool: &str, task: &str, answer: &str) -> Result<Product, String> {
    let extension = extension(tool).ok_or("Unknown work product.")?;
    if task.len() > 4 * 240
        || !(3..=240).contains(&task.trim().chars().count())
        || answer.len() > LIMIT
    {
        return Err("Use a task of 3–240 characters and an answer of up to 16,000 bytes.".into());
    }
    let task = clean(task)?;
    let title = task
        .trim()
        .lines()
        .next()
        .unwrap_or_default()
        .trim()
        .replace('\t', " ");
    let cleaned = clean(answer)?;
    let body = if tool == "mail" {
        letter_body(&cleaned)?
    } else {
        &cleaned
    };
    let (file, preview) = match tool {
        "mail" => (mail(&title, body), format!("Subject: {title}\n\n{body}")),
        _ => {
            let content = blocks(body);
            if !content.iter().any(|block| match block {
                Block::Heading(_) => false,
                Block::Code(code) => tool != "checklist" && !code.trim().is_empty(),
                Block::Line(label) | Block::Item(_, label) => tool != "checklist" || is_task(label),
            }) {
                return Err(if tool == "checklist" {
                    "The model returned no checklist items. Ask for one action per line."
                } else {
                    "The model returned no document content. Ask for a complete draft."
                }
                .into());
            }
            if tool == "page" {
                (page(&title, &content), format!("{title}\n\n{body}"))
            } else {
                let md = markdown(&title, &content, tool == "checklist");
                (md.clone(), md)
            }
        }
    };
    if file.len() > 256 * 1024 {
        return Err("Rendered document exceeds the file size limit.".into());
    }
    // Markup may exceed the editor's budget. Preserve all answer text in that case.
    let text = if preview.encode_utf16().count() <= LIMIT {
        preview
    } else {
        body.to_owned()
    };
    Ok(Product {
        bytes: file.into_bytes(),
        text,
        extension,
    })
}

// Small chat models often emit a subject despite being asked for a body.
// Ignore only a standalone leading field. Header values always come from the
// approved task. In-body quotations, addresses and other lines remain text.
fn letter_body(answer: &str) -> Result<&str, String> {
    let trimmed = answer.trim_start();
    let (first, rest) = trimmed.split_once('\n').unwrap_or((trimmed, ""));
    let subject = first
        .split_once(':')
        .is_some_and(|(key, _)| key.trim().trim_matches('*').eq_ignore_ascii_case("subject"));
    if !subject {
        return Ok(answer);
    }
    if rest.trim().is_empty() {
        return Err("The model returned only a subject. Ask for the message body.".into());
    }
    if let Some((separator, text)) = rest.split_once('\n') {
        if separator.trim().is_empty() {
            return Ok(text);
        }
    }
    Ok(answer)
}

fn is_task(label: &str) -> bool {
    !matches!(label, "[x]" | "[X]" | "[ ]") && label.chars().any(char::is_alphanumeric)
}

// Use only a small structural grammar. Model text never supplies tags or attributes.
enum Block<'a> {
    Heading(&'a str),
    Line(&'a str),
    Item(Option<bool>, &'a str),
    Code(String),
}

fn classify(line: &str) -> Block<'_> {
    let heading = line.trim_start_matches('#');
    if heading.starts_with(' ') && !heading.trim().is_empty() {
        return Block::Heading(heading.trim());
    }
    let digits = line.trim_start_matches(|c: char| c.is_ascii_digit());
    let item = ["- ", "* ", "+ ", "• "]
        .iter()
        .find_map(|p| line.strip_prefix(p))
        .or_else(|| {
            if digits != line {
                digits
                    .strip_prefix(". ")
                    .or_else(|| digits.strip_prefix(") "))
            } else {
                None
            }
        });
    let text = item.unwrap_or(line).trim();
    for (mark, done) in [
        ("[ ]", false),
        ("[x]", true),
        ("[X]", true),
        ("☐", false),
        ("☑", true),
        ("✓", true),
        ("✅", true),
    ] {
        if let Some(label) = text.strip_prefix(mark) {
            if !label.trim().is_empty()
                && (!mark.starts_with('[') || label.starts_with(char::is_whitespace))
            {
                return Block::Item(Some(done), label.trim());
            }
        }
    }
    if item.is_some() && !text.is_empty() {
        Block::Item(None, text)
    } else {
        Block::Line(line)
    }
}

fn blocks(body: &str) -> Vec<Block<'_>> {
    // Some models wrap the entire response in a Markdown code block.
    let body = unwrap_document(body);
    let mut lines = body.lines();
    let mut result = Vec::new();
    while let Some(raw) = lines.next() {
        let line = raw.trim();
        if line.starts_with("```") || line.starts_with("~~~") {
            let marker = line.as_bytes()[0] as char;
            let width = line.len() - line.trim_start_matches(marker).len();
            if line[width..].contains(marker) {
                result.push(Block::Line(line));
                continue;
            }
            let mut code = String::new();
            for part in lines.by_ref() {
                let end = part.trim();
                if end.len() >= width && end.trim_matches(marker).is_empty() {
                    break;
                }
                code.push_str(part);
                code.push('\n');
            }
            result.push(Block::Code(code));
        } else if !line.is_empty() {
            result.push(classify(line));
        }
    }
    result
}

fn unwrap_document(body: &str) -> &str {
    if let Some((first, rest)) = body.trim().split_once('\n') {
        if matches!(
            first.trim(),
            "```md" | "```markdown" | "~~~md" | "~~~markdown"
        ) {
            if let Some((inside, last)) = rest.rsplit_once('\n') {
                if last.trim() == &first[..3]
                    && !inside.trim().is_empty()
                    && !inside.contains(&first[..3])
                {
                    return inside;
                }
            }
        }
    }
    body
}

fn escape(s: &str) -> String {
    s.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

// Escape delimiters including the escape character itself. An input cannot
// introduce a Markdown destination, HTML element, image, reference or fence.
fn literal(s: &str) -> String {
    let mut out = String::new();
    let escaped = escape(s);
    for (i, c) in escaped.char_indices() {
        // Also suppress GFM's automatic bare URL and email links.
        if (c == '.' && i >= 3 && escaped.as_bytes()[i - 3..i].eq_ignore_ascii_case(b"www"))
            || (c == ':' && escaped[i..].starts_with("://"))
            || c == '@'
            || (c == '(' && out.ends_with(']'))
            || matches!(
                c,
                '\\' | '[' | ']' | '`' | '~' | '|' | '{' | '}' | '$' | '#'
            )
        {
            out.push('\\');
        }
        out.push(c);
    }
    out
}

fn markdown(title: &str, blocks: &[Block<'_>], checklist: bool) -> String {
    let mut md = format!("# {}\n", literal(title));
    let explicit = blocks
        .iter()
        .any(|b| matches!(b, Block::Item(_,label) if is_task(label)));
    let mut in_list = false;
    for (index, block) in blocks.iter().enumerate() {
        // Preserve the approved title once. Repeated headings later in the
        // document and matching lines inside source listings remain content.
        if index == 0 && matches!(block, Block::Heading(label) if label.eq_ignore_ascii_case(title))
        {
            continue;
        }
        let item = matches!(block, Block::Item(..))
            || (checklist && !explicit && matches!(block, Block::Line(label) if is_task(label)));
        if !item || !in_list {
            md.push('\n');
        }
        in_list = item;
        match block {
            Block::Heading(label) => md.push_str(&format!("## {}", literal(label))),
            Block::Code(code) => {
                // The model cannot close this fence, even inside a source listing.
                let width = code.split(|c| c != '`').map(str::len).max().unwrap_or(0);
                let fence = "`".repeat(3.max(width + 1));
                md.push_str(&format!("{fence}text\n{code}{fence}"));
            }
            Block::Line(label) if !item => md.push_str(&literal(label)),
            Block::Line(label) => md.push_str(&format!("- [ ] {}", literal(label))),
            Block::Item(done, label) => {
                let prefix = match done {
                    Some(true) => "- [x] ",
                    _ if checklist || done.is_some() => "- [ ] ",
                    _ => "- ",
                };
                md.push_str(prefix);
                md.push_str(&literal(label));
            }
        }
        md.push('\n');
    }
    md
}

fn mail(title: &str, body: &str) -> String {
    // RFC 2047 words stay within 75 bytes without splitting a UTF-8 character.
    let mut subject = String::new();
    let mut remaining = title;
    while !remaining.is_empty() {
        let mut end = remaining.len().min(42);
        while !remaining.is_char_boundary(end) {
            end -= 1;
        }
        if !subject.is_empty() {
            subject.push_str("\r\n ");
        }
        let word = STANDARD.encode(&remaining[..end]);
        subject.push_str(&format!("=?UTF-8?B?{word}?="));
        remaining = &remaining[end..];
    }
    let mut file = format!("X-Unsent: 1\r\nSubject: {subject}\r\nMIME-Version: 1.0\r\nContent-Type: text/plain; charset=UTF-8\r\nContent-Transfer-Encoding: base64\r\n\r\n");
    let data = STANDARD.encode(body.replace('\n', "\r\n"));
    for line in data.as_bytes().chunks(76) {
        file.push_str(std::str::from_utf8(line).expect("base64 is ASCII"));
        file.push_str("\r\n");
    }
    file
}

const CSS: &str = r#"
:root{color-scheme:light dark;--bg:#f6f6f0;--ink:#182824;--accent:#165a50;--line:#cbd5ca;--card:#fff}
@media(prefers-color-scheme:dark){:root{--bg:#141c1b;--ink:#edf3f0;--accent:#8fdbbf;--line:#40544c;--card:#1d2a28}}
*{box-sizing:border-box}
body{margin:0;background:var(--bg);color:var(--ink);font:1.1rem/1.65 system-ui,sans-serif;overflow-wrap:anywhere}
main{max-width:48rem;margin:auto;padding:clamp(1rem,5vw,3rem) 6% 5rem;box-sizing:content-box}
header{display:flex;align-items:center;gap:.65rem;color:var(--accent);font-size:.85rem;font-weight:650}
header:before{content:"";width:1.1rem;height:.7rem;border:3px solid;border-radius:50%;transform:rotate(-35deg)}
header:after{content:"";flex:1;border-top:1px solid var(--line);margin-left:.65rem}
h1{font:500 clamp(2.1rem,5vw,3.7rem)/1.08 Georgia,serif;letter-spacing:-.036em;text-wrap:balance;margin:1em 0 .8em}
h2{font-size:1.36rem;line-height:1.3;margin:2rem 0 .65rem;letter-spacing:-.02em;color:var(--accent)}
h1,h2{break-after:avoid}p{margin:.65rem 0}ul,pre{padding:1rem 1.35rem;background:var(--card);border:1px solid var(--line);border-radius:.85rem}
ul{padding-left:2.5rem}li{padding:.48rem 0 .48rem .2rem;break-inside:avoid}
li+li{border-top:1px solid var(--line)}li::marker,strong{color:var(--accent)}
strong{font-size:.9rem;margin-right:.65rem}pre{white-space:pre-wrap;font: .94rem/1.55 Consolas,monospace}
@media print{:root{--ink:#000;--bg:#fff;--accent:#222;--line:#aaa;--card:#fff;color-scheme:light}main{padding:0}body{font-size:11pt}h1{font-size:25pt}}
"#;

// Pair a single layer of bold markers while escaping every byte of content.
// Unmatched markers stay literal. No HTML, images or links come from the model.
fn emphasis(mut s: &str) -> String {
    let mut html = String::with_capacity(s.len());
    while let Some((plain, rest)) = s.split_once("**") {
        html.push_str(&escape(plain));
        let Some((bold, tail)) = rest.split_once("**") else {
            html.push_str("**");
            s = rest;
            break;
        };
        if bold.trim().is_empty() {
            html.push_str(&format!("**{}**", escape(bold)));
        } else {
            html.push_str(&format!("<strong>{}</strong>", escape(bold)));
        }
        s = tail;
    }
    html.push_str(&escape(s));
    html
}

fn page(title: &str, blocks: &[Block<'_>]) -> String {
    let title = escape(title);
    let hash = STANDARD.encode(Sha256::digest(CSS.as_bytes()));
    let mut html = format!(
        r#"<!doctype html>
<html lang="en"><head><meta charset="utf-8">
<meta http-equiv="Content-Security-Policy" content="default-src 'none'; style-src 'sha256-{hash}'; base-uri 'none'; form-action 'none'">
<meta name="viewport" content="width=device-width, initial-scale=1">
<title>{title}</title><style>{CSS}</style></head>
<body><main><header>SwarmOS</header><article dir="auto"><h1>{title}</h1>
"#
    );
    let mut in_list = false;
    for (index, block) in blocks.iter().enumerate() {
        if index == 0
            && matches!(block,Block::Heading(label) if escape(label).eq_ignore_ascii_case(&title))
        {
            continue;
        }
        let item = matches!(block, Block::Item(..));
        if item != in_list {
            html.push_str(if item { "<ul>\n" } else { "</ul>\n" });
        }
        in_list = item;
        match block {
            Block::Heading(label) => html.push_str(&format!("<h2>{}</h2>\n", emphasis(label))),
            Block::Line(label) => html.push_str(&format!("<p>{}</p>\n", emphasis(label))),
            Block::Code(code) => {
                html.push_str(&format!("<pre><code>{}</code></pre>\n", escape(code)))
            }
            Block::Item(done, label) => {
                let status = match done {
                    Some(true) => "<strong>Done</strong> ",
                    Some(false) => "<strong>To do</strong> ",
                    None => "",
                };
                html.push_str(&format!("<li>{status}{}</li>\n", emphasis(label)));
            }
        }
    }
    if in_list {
        html.push_str("</ul>\n");
    }
    html.push_str("</article></main></body></html>\n");
    html
}

#[cfg(test)]
mod tests {
    #[test]
    fn page_emphasis_escapes_raw_text_and_keeps_the_approved_title_once() {
        let p = render(
            "page",
            "邀请 & News",
            "# 邀请 & News\nBring **gloves**, **<img src=x>**.\n- **未完成",
        )
        .unwrap();
        let text = file(&p);
        assert_eq!(text.matches("邀请 &amp; News").count(), 2); // metadata and h1
        assert!(text.contains("Bring <strong>gloves</strong>, <strong>&lt;img src=x&gt;</strong>."));
        assert!(!text.contains("<img"));
        assert!(text.contains("<li>**未完成</li>"));
    }
    use super::*;

    fn file(p: &Product) -> &str {
        std::str::from_utf8(&p.bytes).unwrap()
    }

    #[test]
    fn products_are_deterministic_and_closed_to_other_tools() {
        for (tool, ext) in [
            ("report", "md"),
            ("checklist", "md"),
            ("mail", "eml"),
            ("page", "html"),
        ] {
            let p = render(tool, "Update", "Ready").unwrap();
            assert_eq!(p.extension, ext);
            assert_eq!(extension(tool), Some(ext));
            assert_eq!(p.bytes, render(tool, "Update", "Ready").unwrap().bytes);
            assert!(p.text.contains("Ready"));
        }
        for tool in ["", "mail ", "MAIL", "send", "../html"] {
            assert_eq!(extension(tool), None);
            assert!(render(tool, "Update", "Ready").is_err());
        }
    }

    #[test]
    fn invalid_input_cannot_be_hidden_in_preview() {
        for bad in [
            "",
            "  \n",
            "abc\0def",
            "abc\rdef",
            "name\u{202e}eml",
            "abc\u{2066}def",
            "x\u{7f}yz",
        ] {
            assert!(render("mail", bad, "Body").is_err());
            assert!(render("page", "Title", bad).is_err());
        }
        assert!(render("mail", "xy", "Body").is_err());
        assert!(render("mail", &"猫".repeat(241), "Body").is_err());
        assert!(render("page", "Title", &"🐈".repeat(4001)).is_err());
    }

    #[test]
    fn upper_bounds_keep_all_text_and_fit_the_editor() {
        for tool in ["report", "checklist", "page", "mail"] {
            for value in [
                "a*".repeat(LIMIT / 2),
                "a&".repeat(LIMIT / 2),
                "x\n".repeat(LIMIT / 2),
                "🐈猫".repeat(LIMIT / 7),
            ] {
                let p = render(tool, &"🐈".repeat(240), &value).unwrap();
                assert!(p.bytes.len() <= 256 * 1024);
                assert!(p.text.encode_utf16().count() <= LIMIT);
                if value.is_ascii() {
                    assert_eq!(p.text, value);
                }
            }
        }
    }

    #[test]
    fn only_the_repeated_leading_title_is_removed() {
        let out = render("report", "Plan", "# PLAN\n\nNotes\n\n## Plan\n\nNext").unwrap();
        assert_eq!(out.text, "# Plan\n\nNotes\n\n## Plan\n\nNext\n");
        assert_eq!(out.text.as_bytes(), out.bytes);
        let other = render("report", "Plan", "# Schedule\n\nDay 1").unwrap();
        assert!(other.text.contains("## Schedule"));
        let fenced = render("report", "Plan", "```\n# Plan\n```").unwrap();
        assert!(fenced.text.contains("text\n# Plan\n"));
    }
    #[test]
    fn markdown_renders_headings_and_escapes_active_content() {
        let answer = "# Review\nNotes & costs\n- First\n- Second\n<script>bad()</script>\n![bad](https://example.invalid/track)\n[link](javascript:bad)\n![ref][id]\n[id]: file:///danger\n\\![x](test)\n<img src=x>";
        for tool in ["report", "checklist"] {
            let p = render(tool, "</title> & [ref]", answer).unwrap();
            let text = file(&p);
            assert_eq!(text, p.text);
            assert!(text.contains("## Review\n\nNotes &amp; costs"));
            assert!(text.contains("&lt;script&gt;bad()&lt;/script&gt;"));
            assert!(text.contains("!\\[bad\\]"));
            for bad in ["<", "![", "](", "[id]", "[ref]"] {
                assert!(!text.contains(bad));
            }
        }
    }

    #[test]
    fn wrapped_documents_are_readable_without_automatic_links() {
        let p = render("checklist", "Review", "```markdown\n- [ ] Read https://sample.invalid\n- Review WWW.example.invalid\n- [x] Find a@b.c\n```").unwrap();
        assert_eq!(file(&p), "# Review\n\n- [ ] Read https\\://sample.invalid\n- [ ] Review WWW\\.example.invalid\n- [x] Find a\\@b.c\n");
        let p = render("report", "Review", "```This line must remain```").unwrap();
        assert!(file(&p).contains("This line must remain"));
    }

    #[test]
    fn code_cannot_break_out_of_its_fence() {
        let src = "~~~rust\n    x < y\n````\n[escape](bad)\n~~~\nExplanation";
        let p = render("report", "Example", src).unwrap();
        assert!(
            file(&p).contains("`````text\n    x < y\n````\n[escape](bad)\n`````\n\nExplanation")
        );
        assert!(file(&render("page", "Example", src).unwrap()).contains("<pre><code>    x &lt; y"));
    }

    #[test]
    fn checklist_keeps_real_status_and_context() {
        let tasks = "## This week\r\nBefore release\r\n- [X] Build\r\n* [ ] Test\r\n2) Review\r\n☑ File\r\n☐ Sign\r\n✅ Publish";
        let p = render("checklist", "Tasks", tasks).unwrap();
        assert_eq!(file(&p),"# Tasks\n\n## This week\n\nBefore release\n\n- [x] Build\n- [ ] Test\n- [ ] Review\n- [x] File\n- [ ] Sign\n- [x] Publish\n");
        let plain = render("checklist", "Tasks", "Prepare\nCheck the result").unwrap();
        assert!(file(&plain).ends_with("- [ ] Prepare\n- [ ] Check the result\n"));
    }

    #[test]
    fn page_has_only_fixed_tags_and_a_pinned_stylesheet() {
        let x = "</title><script>bad()</script><img src='https://example.invalid'><style>@import 'bad';</style>";
        let p = render(
            "page",
            x,
            &format!("# {x}\n- [x] Yes\n- [ ] No\n{x}\n~~~\n{x}"),
        )
        .unwrap();
        let page = file(&p);
        assert!(page.contains("&lt;script&gt;bad()&lt;/script&gt;"));
        for tag in [
            "<script", "<img", "<iframe", "<link", "<a ", "<form", "<base",
        ] {
            assert!(!page.contains(tag));
        }
        assert_eq!(page.matches("<style>").count(), 1);
        assert!(page.contains(
            "<ul>\n<li><strong>Done</strong> Yes</li>\n<li><strong>To do</strong> No</li>\n</ul>"
        ));
        let css = page
            .split_once("<style>")
            .unwrap()
            .1
            .split_once("</style>")
            .unwrap()
            .0;
        assert!(!css.contains("url(") && !css.contains("@import"));
        assert!(page.contains(&format!(
            "default-src 'none'; style-src 'sha256-{}'",
            STANDARD.encode(Sha256::digest(css.as_bytes()))
        )));
    }

    #[test]
    fn mail_removes_only_an_isolated_leading_subject() {
        for first in [
            "Subject: Wrong",
            "**Subject:** Wrong",
            "SUBJECT: Wrong",
            "**Subject**: Wrong",
        ] {
            let body = "  Hello!\n\nSubject: quoted text\nBcc: sample@example.invalid";
            let p = render("mail", "Invitation", &format!("{first}\r\n\r\n{body}")).unwrap();
            assert_eq!(p.text, format!("Subject: Invitation\n\n{body}"));
            let (headers, payload) = file(&p).split_once("\r\n\r\n").unwrap();
            assert!(!headers.contains("Bcc:"));
            assert_eq!(
                STANDARD.decode(payload.replace("\r\n", "")).unwrap(),
                body.replace('\n', "\r\n").as_bytes()
            );
        }
        let s = "Subject: quoted title\nquoted paragraph";
        assert_eq!(letter_body(s).unwrap(), s);
        assert!(render("mail", "Invitation", "Subject: No body\n\n").is_err());
    }

    #[test]
    fn missing_content_cannot_generate_an_empty_document_or_checklist() {
        for tool in ["page", "report", "checklist"] {
            for empty in ["# Heading only", "~~~\n~~~", "```markdown\n## Heading\n```"] {
                assert!(render(tool, "Review", empty).is_err());
            }
        }
        for empty in [
            "~~~js\nsomeCode()\n~~~",
            "- [ ]",
            "[x]",
            "☐",
            "### Checklist\n---",
        ] {
            assert!(render("checklist", "Review", empty).is_err());
        }
        assert!(
            file(&render("checklist", "Review", "## 明日\n準備する").unwrap())
                .contains("- [ ] 準備する")
        );
        assert!(render("report", "Review", "~~~js\nsomeCode()\n~~~").is_ok());
    }

    #[test]
    fn unicode_mail_round_trips_with_no_address_headers() {
        let title = "Café 🐈 猫".repeat(21);
        let task = format!("{title}\r\nBcc: fake@example.invalid");
        let body = "To: user@example.invalid\n\n🕊️ A & B\r\n<script>inert</script>\n".repeat(30);
        let p = render("mail", &task, &body).unwrap();
        let (headers, payload) = file(&p).split_once("\r\n\r\n").unwrap();
        assert!(file(&p).is_ascii());
        assert!(file(&p)
            .split("\r\n")
            .all(|l| l.len() <= 78 && !l.contains(['\n', '\r'])));
        assert!(headers.starts_with("X-Unsent: 1\r\nSubject: "));
        assert!(headers.contains("Content-Type: text/plain; charset=UTF-8"));
        assert_eq!(
            headers
                .lines()
                .filter(|line| !line.starts_with(' '))
                .count(),
            5
        );
        let subject = headers
            .split_once("Subject: ")
            .unwrap()
            .1
            .split_once("\r\nMIME-Version")
            .unwrap()
            .0;
        let mut decoded = String::new();
        for word in subject.split_whitespace() {
            assert!(word.len() <= 75);
            let data = word
                .strip_prefix("=?UTF-8?B?")
                .unwrap()
                .strip_suffix("?=")
                .unwrap();
            decoded.push_str(&String::from_utf8(STANDARD.decode(data).unwrap()).unwrap());
        }
        assert_eq!(decoded, title);
        assert!(payload.lines().all(|l| l.len() <= 76));
        assert_eq!(
            STANDARD.decode(payload.replace("\r\n", "")).unwrap(),
            body.replace("\r\n", "\n").replace('\n', "\r\n").as_bytes()
        );
        assert!(!p.text.contains("Bcc:"));
    }
}
