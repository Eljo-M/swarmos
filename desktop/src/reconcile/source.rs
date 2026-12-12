// SPDX-License-Identifier: MIT
use super::*;
use std::{
    io::Read,
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Component, Prefix},
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, GetFinalPathNameByHandleW, BY_HANDLE_FILE_INFORMATION,
};

const UNSAFE:&str="Select two different available files on a fixed drive. Close writers and avoid links, cloud placeholders or private credential files.";

pub(super) fn pick(stop: &AtomicBool) -> Result<Option<[PathBuf; 2]>> {
    let Some(statement) = crate::windows::focus::pick(stop, || {
        rfd::FileDialog::new()
            .set_title("Statement · Reference and Amount")
            .add_filter("Statement", &["pdf", "csv"])
            .pick_file()
    })?
    else {
        return Ok(None);
    };
    let Some(ledger) = crate::windows::focus::pick(stop, || {
        rfd::FileDialog::new()
            .set_title("Ledger · Reference and Amount")
            .add_filter("Ledger", &["xlsx", "csv"])
            .pick_file()
    })?
    else {
        return Ok(None);
    };
    Ok(Some([statement, ledger]))
}

fn component(s: &str) -> bool {
    if s.is_empty() || s.ends_with([' ','.']) || s.chars().any(|c|c.is_control()||
        matches!(c,':'|'/'|'\\'|'<'|'>'|'|'|'"'|'*'|'?'|'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}')){return false}
    let base = s
        .split('.')
        .next()
        .unwrap_or_default()
        .trim_end()
        .to_ascii_uppercase();
    !matches!(
        base.as_str(),
        "AUX" | "CON" | "NUL" | "PRN" | "CLOCK$" | "CONIN$" | "CONOUT$"
    ) && !["COM", "LPT"].iter().any(|p| {
        base.strip_prefix(p).is_some_and(|x| {
            matches!(
                x,
                "0" | "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³"
            )
        })
    })
}
fn shape(p: &Path, slot: usize) -> Result<(String, String)> {
    let mut parts = p.components();
    if !matches!(parts.next(),Some(Component::Prefix(x)) if matches!(x.kind(),Prefix::Disk(_)))
        || !matches!(parts.next(), Some(Component::RootDir))
        || !parts.all(|x| matches!(x,Component::Normal(s) if s.to_str().is_some_and(component)))
    {
        return Err(UNSAFE.into());
    }
    let name = p.file_name().and_then(|n| n.to_str()).ok_or(UNSAFE)?;
    let kind = p
        .extension()
        .and_then(|n| n.to_str())
        .ok_or(UNSAFE)?
        .to_ascii_lowercase();
    let lower = name.to_ascii_lowercase();
    if name.encode_utf16().count() > 120
        || name.starts_with(['.', ' '])
        || crate::online::sensitive(name)
        || !matches!(
            (slot, kind.as_str()),
            (0, "csv" | "pdf") | (1, "xlsx" | "csv")
        )
        || [
            "passwords",
            "credential",
            "secret",
            "api_key",
            "apikey",
            "private_key",
            "token.",
            "cookies.",
        ]
        .iter()
        .any(|k| lower.contains(k))
    {
        return Err(UNSAFE.into());
    }
    Ok((name.to_owned(), kind))
}
pub(super) fn validate(paths: &[PathBuf; 2]) -> Result<[(String, String); 2]> {
    if paths[0]
        .to_string_lossy()
        .eq_ignore_ascii_case(&paths[1].to_string_lossy())
    {
        return Err(UNSAFE.into());
    }
    Ok([shape(&paths[0], 0)?, shape(&paths[1], 1)?])
}

fn valid(m: &fs::Metadata) -> bool {
    m.is_file() && m.file_attributes() & 0x541406 == 0 && (1..=LIMIT as u64).contains(&m.len())
}
pub(super) fn load(path: &Path) -> Result<Vec<u8>> {
    let parent = path.parent().ok_or(UNSAFE)?;
    directory(parent).map_err(|_| UNSAFE)?;
    for dir in parent.ancestors() {
        let m = fs::symlink_metadata(dir).map_err(|_| UNSAFE)?;
        if !m.is_dir() || m.file_attributes() & 0x541400 != 0 {
            return Err(UNSAFE.into());
        }
    }
    let initial = fs::symlink_metadata(path).map_err(|_| UNSAFE)?;
    if !valid(&initial) {
        return Err(UNSAFE.into());
    }
    let f = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00300000)
        .open(path)
        .map_err(|_| UNSAFE)?;
    let meta = f.metadata().map_err(|_| UNSAFE)?;
    if !valid(&meta) || meta.len() != initial.len() {
        return Err(UNSAFE.into());
    }
    // Reject hard links, aliases, and path substitutions even if the final
    // component itself has no reparse flag. Hold the handle through the read.
    let mut info: BY_HANDLE_FILE_INFORMATION = unsafe { std::mem::zeroed() };
    let mut buf = [0u16; 4096];
    let count = unsafe {
        if GetFileInformationByHandle(f.as_raw_handle(), &mut info) == 0 || info.nNumberOfLinks != 1
        {
            return Err(UNSAFE.into());
        }
        GetFinalPathNameByHandleW(f.as_raw_handle(), buf.as_mut_ptr(), buf.len() as u32, 0) as usize
    };
    if count == 0 || count >= buf.len() {
        return Err(UNSAFE.into());
    }
    let raw = String::from_utf16(&buf[..count]).map_err(|_| UNSAFE)?;
    if raw
        .strip_prefix(r"\\?\")
        .is_none_or(|s| !s.eq_ignore_ascii_case(path.to_str().unwrap_or_default()))
    {
        return Err(UNSAFE.into());
    }
    let mut bytes = Vec::with_capacity(meta.len() as usize);
    f.take(LIMIT as u64 + 1)
        .read_to_end(&mut bytes)
        .map_err(|_| UNSAFE)?;
    if bytes.len() as u64 != meta.len() {
        return Err(STALE.into());
    }
    Ok(bytes)
}
