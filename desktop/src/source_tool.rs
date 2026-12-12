// SPDX-License-Identifier: MIT
//! Read a native picker selection and prepare one optional literal edit.
//! The desktop renders all strings as untrusted plain text. Neither the picker
//! path nor the document belongs in model context. Only the caller can write.
use crate::{
    audit::directory,
    proof::{hash, Result},
};
use serde::Serialize;
use std::{
    fs,
    io::Read,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Component, Path, PathBuf},
};

const MAX_FILE: usize = 256 * 1024;
const MAX_LITERAL: usize = 8 * 1024;
const MAX_HUNK: usize = 32 * 1024;
const MAX_EXCERPT: usize = 1600;
const BOM: &str = "\u{feff}";
const RESELECT: &str = "The selected source changed. Choose it again and review a fresh preview.";

#[derive(Clone, Serialize, Debug, PartialEq, Eq)]
pub struct Change {
    /// One-based location in the selected source.
    pub line: usize,
    pub before: String,
    pub after: String,
    pub unified: String,
    pub updated_bytes: usize,
    pub updated_digest: String,
}

#[derive(Clone, Serialize, Debug, PartialEq, Eq)]
pub struct Preview {
    pub name: String,
    pub extension: String,
    pub bytes: usize,
    pub lines: usize,
    pub words: usize,
    pub blank_lines: usize,
    pub trailing_whitespace_lines: usize,
    pub newline: &'static str,
    pub digest: String,
    pub excerpt: String,
    pub excerpt_truncated: bool,
    pub plan_hash: String,
    pub change: Option<Change>,
}

// No Deserialize, Debug or Serialize on this authority. Only a native selection
// can construct it. A later edit reuses the same private path and source digest.
#[derive(Clone)]
pub struct Plan {
    pub preview: Preview,
    selected: PathBuf,
    seal: String,
    updated: Option<Vec<u8>>,
}

fn unsafe_display(c: char) -> bool {
    c.is_control()
        || matches!(c, '\u{061c}' | '\u{200e}' | '\u{200f}' |
        '\u{202a}'..='\u{202e}' | '\u{2066}'..='\u{2069}')
}

fn plain(s: &str) -> Result<()> {
    if s.chars()
        .any(|c| !matches!(c, '\r' | '\n' | '\t') && unsafe_display(c))
        || s.matches('\r').count() != s.matches("\r\n").count()
        || s.contains(['\u{2028}', '\u{2029}', '\u{feff}'])
    {
        return Err(
            "Use plain UTF-8 text with LF or CRLF and no hidden direction controls.".into(),
        );
    }
    Ok(())
}

fn safe_component(s: &str) -> bool {
    if s.is_empty() || s.ends_with(['.', ' ']) || s.contains(':') || s.chars().any(unsafe_display) {
        return false;
    }
    // Win32 device aliases can carry extensions. Never open a device or stream.
    let base = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    if matches!(
        base.as_str(),
        "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$" | "CLOCK$"
    ) {
        return false;
    }
    !["COM", "LPT"].iter().any(|prefix| {
        base.strip_prefix(prefix).is_some_and(|n| {
            matches!(
                n,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}

fn read(selected: &Path) -> Result<String> {
    let mut parts = selected.components();
    if !matches!(parts.next(),Some(Component::Prefix(p)) if matches!(p.kind(),std::path::Prefix::Disk(_)))
        || !matches!(parts.next(), Some(Component::RootDir))
        || !parts
            .all(|p| matches!(p,Component::Normal(n) if n.to_str().is_some_and(safe_component)))
    {
        return Err("Select a normal file on a local fixed drive.".into());
    }
    let parent = selected.parent().ok_or("Select a source file.")?;
    directory(parent)
        .map_err(|_| "Select a regular local folder without links or placeholders.")?;
    const INVALID: u32 = 0x541400; // reparse, offline, unpinned, recall on open/data
    let check = |m: &fs::Metadata| {
        m.is_file() && m.file_attributes() & INVALID == 0 && m.len() <= MAX_FILE as u64
    };
    let invalid =
        "Use a regular local UTF-8 file of at most 256 KiB, without links or placeholders.";
    let initial = fs::symlink_metadata(selected).map_err(|_| invalid)?;
    if !check(&initial) {
        return Err(invalid.into());
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .share_mode(1) // deny new write and delete handles for the snapshot
        .custom_flags(0x00200000 | 0x00100000) // OPEN_REPARSE_POINT | OPEN_NO_RECALL
        .open(selected)
        .map_err(|_| "Close other writers and choose an available local file.")?;
    let meta = file.metadata().map_err(|_| invalid)?;
    if !check(&meta) || initial.len() != meta.len() {
        return Err(RESELECT.into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    file.take(MAX_FILE as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| invalid)?;
    if bytes.len() as u64 != meta.len() {
        return Err(RESELECT.into());
    }
    let text = String::from_utf8(bytes).map_err(|_| "Choose a UTF-8 text file.")?;
    plain(text.strip_prefix(BOM).unwrap_or(&text))?;
    Ok(text)
}

fn append_lines(out: &mut String, prefix: char, block: &str) {
    for line in block.split_inclusive('\n') {
        out.push(prefix);
        out.push_str(line);
        if !line.ends_with('\n') {
            out.push_str("\n\\ No newline at end of file\n");
        }
    }
}

// A single replacement means the unaffected prefix and suffix are already
// known. Include complete touched lines and, where short, one line on each side.
fn hunk(
    before: &str,
    after: &str,
    start: usize,
    old_end: usize,
    new_end: usize,
) -> Result<(usize, String)> {
    let line = 1 + before[..start].matches('\n').count();
    let from = before[..start].rfind('\n').map_or(0, |n| n + 1);
    let prev = before[..from]
        .split_inclusive('\n')
        .next_back()
        .filter(|s| s.len() <= 512)
        .unwrap_or("");
    let suffix = &before[old_end..];
    let tail = if before[..old_end].ends_with('\n')
        && (new_end == 0 || after[..new_end].ends_with('\n'))
    {
        0
    } else {
        suffix.find('\n').map_or(suffix.len(), |p| p + 1)
    };
    let next = suffix[tail..]
        .split_inclusive('\n')
        .next()
        .filter(|s| s.len() <= 512)
        .unwrap_or("");
    let deleted = &before[from..old_end + tail];
    let added = &after[from..new_end + tail];
    if deleted.len() + added.len() > MAX_HUNK {
        return Err("The changed lines are too long to preview in full.".into());
    }
    let first = line - usize::from(!prev.is_empty());
    let range = |block: &str| {
        let count = prev.lines().count() + block.lines().count() + next.lines().count();
        format!("{},{}", if count == 0 { first - 1 } else { first }, count)
    };
    let mut out = format!("@@ -{} +{} @@\n", range(deleted), range(added));
    append_lines(&mut out, ' ', prev);
    append_lines(&mut out, '-', deleted);
    append_lines(&mut out, '+', added);
    append_lines(&mut out, ' ', next);
    if out.len() > MAX_HUNK {
        return Err("Choose a smaller edit to show the full change.".into());
    }
    Ok((line, out))
}

fn replace(source: &str, old: &str, new: &str) -> Result<(Change, Vec<u8>)> {
    if old.is_empty() || old == new || old.len() > MAX_LITERAL || new.len() > MAX_LITERAL {
        return Err(
            "Enter a nonempty search and a different replacement, up to 8 KiB each.".into(),
        );
    }
    plain(old)?;
    plain(new)?;
    let body = source.strip_prefix(BOM).unwrap_or(source);
    let pos = body
        .find(old)
        .ok_or("The exact text was not found. Check spacing and line endings.")?;
    // str::matches skips overlaps. For example, "aa" occurs twice in "aaa".
    let second = pos + old.chars().next().ok_or("Missing search text")?.len_utf8();
    if body[second..].contains(old) {
        return Err(
            "More than one match. Include adjacent text to identify one occurrence.".into(),
        );
    }
    if body[..pos].ends_with('\r') {
        return Err("Match the complete CRLF line ending.".into());
    }
    let length = source.len() - old.len() + new.len();
    if length > MAX_FILE {
        return Err("Edited text exceeds 256 KiB.".into());
    }
    let end = pos + old.len();
    let mut output = String::with_capacity(length);
    output.push_str(&source[..source.len() - body.len() + pos]);
    output.push_str(new);
    output.push_str(&body[end..]);
    let after = &output[source.len() - body.len()..];
    let (line, unified) = hunk(body, after, pos, end, pos + new.len())?;
    let change = Change {
        line,
        before: old.into(),
        after: new.into(),
        unified,
        updated_bytes: length,
        updated_digest: hash(output.as_bytes()),
    };
    Ok((change, output.into_bytes()))
}

fn binding(path: &Path, preview: &Preview) -> Result<String> {
    let mut info = preview.clone();
    info.plan_hash.clear();
    let bytes = serde_json::to_vec(&(
        "swarmos.source.copy.v1",
        hash(path.to_str().ok_or("Invalid path")?),
        info,
    ))
    .map_err(|_| "Cannot bind file review.")?;
    Ok(hash(bytes))
}

fn plan(selected: PathBuf, text: &str, edit: Option<(&str, &str)>) -> Result<Plan> {
    let body = text.strip_prefix(BOM).unwrap_or(text);
    let (change, updated) = match edit {
        None => (None, None),
        Some((old, new)) => {
            let (c, b) = replace(text, old, new)?;
            (Some(c), Some(b))
        }
    };
    let lf = body.matches('\n').count();
    let crlf = body.matches("\r\n").count();
    let excerpt: String = body.chars().take(MAX_EXCERPT).collect();
    let mut preview = Preview {
        name: selected
            .file_name()
            .and_then(|n| n.to_str())
            .ok_or("Unsupported filename.")?
            .into(),
        extension: selected
            .extension()
            .and_then(|e| e.to_str())
            .unwrap_or_default()
            .to_ascii_lowercase(),
        bytes: text.len(),
        lines: body.lines().count(),
        words: body.split_whitespace().count(),
        blank_lines: body.lines().filter(|l| l.trim().is_empty()).count(),
        trailing_whitespace_lines: body.lines().filter(|l| l.ends_with([' ', '\t'])).count(),
        newline: if lf == 0 {
            "None"
        } else if crlf == 0 {
            "LF"
        } else if lf == crlf {
            "CRLF"
        } else {
            "Mixed"
        },
        digest: hash(text.as_bytes()),
        excerpt_truncated: excerpt.len() != body.len(),
        excerpt,
        plan_hash: String::new(),
        change,
    };
    let seal = binding(&selected, &preview)?;
    preview.plan_hash = seal.clone();
    Ok(Plan {
        preview,
        selected,
        seal,
        updated,
    })
}

/// Pass only the result of a native file picker. Never expose a path argument
/// in a model-facing command or deserialize a Plan from the frontend.
pub fn prepare(selected: PathBuf, edit: Option<(&str, &str)>) -> Result<Plan> {
    let text = read(&selected)?;
    plan(selected, &text, edit)
}

impl Plan {
    pub(crate) fn recheck(&self) -> Result<String> {
        if self.preview.plan_hash != self.seal
            || binding(&self.selected, &self.preview)? != self.seal
        {
            return Err("This review was modified. Review the current plan again.".into());
        }
        let current = read(&self.selected)?;
        if hash(current.as_bytes()) != self.preview.digest {
            return Err(RESELECT.into());
        }
        Ok(current)
    }

    pub fn with_edit(&self, edit: Option<(&str, &str)>) -> Result<Plan> {
        plan(self.selected.clone(), &self.recheck()?, edit)
    }

    /// Return content only. The caller consumes the approval and uses create-new
    /// plus independent readback in a managed workspace, never at the source path.
    pub fn approved_bytes(&self, expected_plan_hash: &str) -> Result<Option<Vec<u8>>> {
        if expected_plan_hash != self.seal {
            return Err("Approval does not match this preview.".into());
        }
        self.recheck()?;
        match (&self.preview.change, &self.updated) {
            (None, None) => Ok(None),
            (Some(change), Some(bytes))
                if bytes.len() == change.updated_bytes && hash(bytes) == change.updated_digest =>
            {
                Ok(Some(bytes.clone()))
            }
            _ => Err("The reviewed copy failed its integrity check.".into()),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);
    impl Fixture {
        fn new(contents: impl AsRef<[u8]>) -> Self {
            let home = std::env::temp_dir().join(crate::audit::token());
            fs::create_dir(&home).unwrap();
            let selected = home.join("example.Rs");
            fs::write(&selected, contents).unwrap();
            Self(selected)
        }
    }
    impl Drop for Fixture {
        fn drop(&mut self) {
            let _ = fs::remove_file(&self.0);
            let _ = fs::remove_dir(self.0.parent().unwrap());
        }
    }

    #[test]
    fn inspection_is_local_and_read_only() {
        let example = "\u{feff}first line  \r\n\t\r\nΩ 😀\nlast";
        let file = Fixture::new(example);
        let p = prepare(file.0.clone(), None).unwrap();
        let v = &p.preview;
        assert_eq!(v.name, "example.Rs");
        assert_eq!(v.extension, "rs");
        assert_eq!((v.bytes, v.lines, v.words), (example.len(), 4, 5));
        assert_eq!(
            (v.blank_lines, v.trailing_whitespace_lines, v.newline),
            (1, 2, "Mixed")
        );
        assert_eq!(v.excerpt, example.trim_start_matches(BOM));
        assert_eq!(v.digest, hash(example));
        assert!(!serde_json::to_string(v).unwrap().contains(
            file.0
                .parent()
                .unwrap()
                .file_name()
                .unwrap()
                .to_str()
                .unwrap()
        ));
        assert_eq!(p.approved_bytes(&v.plan_hash).unwrap(), None);
        assert_eq!(fs::read_to_string(&file.0).unwrap(), example);
        let empty = Fixture::new("");
        assert_eq!(prepare(empty.0.clone(), None).unwrap().preview.lines, 0);
    }

    #[test]
    fn exactly_one_literal_replacement_retains_bom_encoding_and_line_endings() {
        let file = Fixture::new("\u{feff}a\r\né (x.*) Ω\r\nb\r\n");
        let base = prepare(file.0.clone(), None).unwrap();
        let p = base.with_edit(Some(("(x.*)", "$1\n😀"))).unwrap();
        assert!(p.approved_bytes(&base.preview.plan_hash).is_err());
        let updated = p.approved_bytes(&p.preview.plan_hash).unwrap().unwrap();
        assert_eq!(updated, "\u{feff}a\r\né $1\n😀 Ω\r\nb\r\n".as_bytes());
        let c = p.preview.change.as_ref().unwrap();
        assert_eq!(c.line, 2);
        assert_eq!(
            c.unified,
            "@@ -1,3 +1,4 @@\n a\r\n-é (x.*) Ω\r\n+é $1\n+😀 Ω\r\n b\r\n"
        );
        assert_eq!(c.updated_bytes, updated.len());
        assert_eq!(c.updated_digest, hash(updated));
        assert_eq!(p.with_edit(None).unwrap().preview, base.preview);
        assert_eq!(hash(fs::read(&file.0).unwrap()), base.preview.digest);
        assert_eq!(fs::read_dir(file.0.parent().unwrap()).unwrap().count(), 1);
    }

    #[test]
    fn unambiguous_deletion_and_missing_newline_hunks() {
        let (change, bytes) = replace("one\ntwo\nthree", "two\n", "").unwrap();
        assert_eq!(bytes, b"one\nthree");
        assert_eq!(
            change.unified,
            "@@ -1,3 +1,2 @@\n one\n-two\n three\n\\ No newline at end of file\n"
        );
        let (change, bytes) = replace("a\nb", "\n", "").unwrap();
        assert_eq!(bytes, b"ab");
        assert_eq!(change.unified,"@@ -1,2 +1,1 @@\n-a\n-b\n\\ No newline at end of file\n+ab\n\\ No newline at end of file\n");
        let (change, bytes) = replace("all", "all", "").unwrap();
        assert!(bytes.is_empty());
        assert!(change.unified.starts_with("@@ -1,1 +0,0 @@"));
    }

    #[test]
    fn rejects_ambiguous_oversized_or_hidden_edits() {
        for (body, old, new) in [
            ("aaa", "aa", "b"),
            ("ééé", "éé", "z"),
            ("foo foo", "foo", "bar"),
            ("abc", "", "x"),
            ("abc", "abc", "abc"),
            ("abc", "no", "x"),
            ("a\r\nb", "\n", "z"),
            ("x", "x", "\0"),
            ("x", "x", "\u{202e}txt"),
        ] {
            assert!(replace(body, old, new).is_err());
        }
        assert!(replace("x", "x", &"y".repeat(MAX_LITERAL + 1)).is_err());
        assert!(replace(&format!("x{}", "a".repeat(MAX_HUNK)), "x", "b").is_err());
        assert!(replace(&format!("x{}", "a".repeat(MAX_FILE - 1)), "x", "bb").is_err());
        for data in [
            vec![0xff, 0xfe],
            vec![0],
            vec![27],
            b"one\rtwo".to_vec(),
            vec![b'a'; MAX_FILE + 1],
        ] {
            let file = Fixture::new(data);
            assert!(prepare(file.0.clone(), None).is_err());
        }
        for name in [
            "NUL.rs",
            "COM¹",
            "CON",
            "LPT8.ext",
            "file.txt:stream",
            "x.",
            "\u{2066}.rs",
        ] {
            assert!(!safe_component(name));
        }
        assert!(prepare(PathBuf::from("relative.rs"), None).is_err());
        assert!(prepare(PathBuf::from(r"\\host\share\test"), None).is_err());
    }

    #[test]
    fn rechecks_input_preview_and_copy_before_release() {
        let file = Fixture::new("x".repeat(2000) + "\noriginal");
        let p = prepare(file.0.clone(), Some(("original", "updated"))).unwrap();
        assert!(p.preview.excerpt_truncated);
        assert!(!p.preview.excerpt.contains("original"));
        assert!(p
            .preview
            .change
            .as_ref()
            .unwrap()
            .unified
            .contains("-original"));
        let mut tampered = p.clone();
        tampered.preview.change.as_mut().unwrap().unified.clear();
        assert!(tampered.approved_bytes(&p.preview.plan_hash).is_err());
        let mut tampered = p.clone();
        tampered.updated.as_mut().unwrap()[0] = b'?';
        assert!(tampered.approved_bytes(&p.preview.plan_hash).is_err());
        fs::write(&file.0, "x".repeat(2000) + "\nmodified").unwrap();
        assert!(p.approved_bytes(&p.preview.plan_hash).is_err());
        assert!(p.with_edit(None).is_err());
    }
}
