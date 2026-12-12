// SPDX-License-Identifier: MIT
//! Optional, unmodified Microsoft Windows x64 stable ZIP, extracted beside
//! SwarmOS. No download path, placeholder, launch argument or registry default.
use super::*;
use editor::UNAVAILABLE;
use sha2::{Digest, Sha256};
use std::{collections::BTreeMap, fs::File, io::Read};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileInformationByHandle, BY_HANDLE_FILE_INFORMATION,
};
const VERSION: &str = "1.150.0";
const ARCHIVE: &str = "8c9d11299e55e46248c344542a9aa0b4943297ff06665fed4c3033b1c6e30f01";
const TREE: &str = "44cb9aec86f9e55b5f4a45399ae07d8c6ebf810cb62c9586b2faa854b8bf5b1a";
const IMAGE: &str = "5e7b5ef5514e5cbfe6011e374bc897f5f9afa7a6f4f05fadad9fc74036fc07f1";
const ENTRIES: usize = 4044;
const TOTAL: u64 = 1_007_254_493;
const REJECT: u32 = 0x541400;

pub(super) fn image() -> Result<PathBuf> {
    let current = std::env::current_exe().map_err(|_| UNAVAILABLE)?;
    let root = current.parent().ok_or(UNAVAILABLE)?;
    directory(root).map_err(|_| UNAVAILABLE)?;
    let mut p = root.to_owned();
    for dir in ["tools", "Microsoft VS Code", VERSION] {
        p.push(dir);
        let m = fs::symlink_metadata(&p).map_err(|_| UNAVAILABLE)?;
        if !m.is_dir() || m.file_attributes() & REJECT != 0 {
            return Err(UNAVAILABLE.into());
        }
    }
    Ok(p.join("Code.exe"))
}

pub(super) struct Lock {
    pub pin: String,
    // Hold the validated regular files through the process creation call.
    // The editor's subsequent execution is outside this integrity check.
    _handles: Vec<File>,
}
fn open(path: &Path, max: u64) -> Result<(File, u64)> {
    let file = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00300000)
        .open(path)
        .map_err(|_| UNAVAILABLE)?;
    let m = file.metadata().map_err(|_| UNAVAILABLE)?;
    let mut info = BY_HANDLE_FILE_INFORMATION::default();
    // SAFETY: query the same read-locked handle that supplies the digest.
    if !m.is_file()
        || m.file_attributes() & REJECT != 0
        || m.len() > max
        || unsafe { GetFileInformationByHandle(file.as_raw_handle(), &mut info) } == 0
        || info.nNumberOfLinks != 1
    {
        return Err(UNAVAILABLE.into());
    }
    Ok((file, m.len()))
}
pub(super) fn check(root: &Path, stop: Option<&AtomicBool>) -> Result<Lock> {
    directory(root).map_err(|_| UNAVAILABLE)?;
    let mut entries = BTreeMap::new();
    let mut pending = vec![root.to_owned()];
    while let Some(dir) = pending.pop() {
        if let Some(s) = stop {
            active(s)?;
        }
        for item in fs::read_dir(&dir).map_err(|_| UNAVAILABLE)? {
            if entries.len() >= ENTRIES {
                return Err(UNAVAILABLE.into());
            }
            let path = item.map_err(|_| UNAVAILABLE)?.path();
            let name = path
                .strip_prefix(root)
                .map_err(|_| UNAVAILABLE)?
                .to_str()
                .ok_or(UNAVAILABLE)?
                .replace('\\', "/");
            let m = fs::symlink_metadata(&path).map_err(|_| UNAVAILABLE)?;
            if !name.is_ascii()
                || name.len() > 175
                || name.split('/').count() > 14
                || m.file_attributes() & REJECT != 0
                || (!m.is_dir() && !m.is_file())
            {
                return Err(UNAVAILABLE.into());
            }
            if m.is_dir() {
                pending.push(path.clone())
            }
            if entries.insert(name, (path, m.is_dir())).is_some() {
                return Err(UNAVAILABLE.into());
            }
        }
    }
    if entries.len() != ENTRIES {
        return Err(UNAVAILABLE.into());
    }
    let mut manifest = Sha256::new();
    manifest.update(b"SwarmOS/vscode-tree/v1\0");
    let mut handles = Vec::new();
    let mut left = TOTAL;
    let mut buf = vec![0u8; 128 * 1024];
    for (name, (path, is_dir)) in entries {
        if let Some(s) = stop {
            active(s)?;
        }
        manifest.update((name.len() as u32).to_le_bytes());
        manifest.update(name.as_bytes());
        if is_dir {
            manifest.update(b"D");
            continue;
        }
        let (mut file, size) = open(&path, left)?;
        left -= size;
        let mut digest = Sha256::new();
        let mut count = 0u64;
        loop {
            if let Some(s) = stop {
                active(s)?;
            }
            let n = file.read(&mut buf).map_err(|_| UNAVAILABLE)?;
            if n == 0 {
                break;
            }
            count += n as u64;
            digest.update(&buf[..n]);
        }
        let hash = digest.finalize();
        if count != size || name == "Code.exe" && hex::encode(hash) != IMAGE {
            return Err(UNAVAILABLE.into());
        }
        manifest.update(b"F");
        manifest.update(size.to_le_bytes());
        manifest.update(hash);
        handles.push(file)
    }
    if left != 0 || hex::encode(manifest.finalize()) != TREE {
        return Err(UNAVAILABLE.into());
    }
    Ok(Lock {
        pin: hash(bytes(&("portable.v1", VERSION, ARCHIVE, TREE, IMAGE))?),
        _handles: handles,
    })
}
#[test]
fn unpinned_tree_is_not_an_installation() {
    let dir = std::env::temp_dir().join(token());
    fs::create_dir(&dir).unwrap();
    fs::write(dir.join("Code.exe"), b"fake").unwrap();
    assert!(check(&dir, None).is_err());
    fs::remove_file(dir.join("Code.exe")).unwrap();
    fs::remove_dir(dir).unwrap();
}
