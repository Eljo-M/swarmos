// SPDX-License-Identifier: MIT
//! Windows adapter preflight. Only fixed application IDs are queried.
//! Presence is not publisher verification, permission to open an application,
//! proof of a running service, or a grant to inspect any document.
use serde::Serialize;
use std::{
    ffi::c_void,
    fs,
    os::windows::fs::MetadataExt,
    path::{Component, Path, PathBuf, Prefix},
    ptr::{null, null_mut},
};
use windows_sys::Win32::Storage::FileSystem::{GetDriveTypeW, QueryDosDeviceW};

#[derive(Clone, Serialize, Debug)]
pub struct App {
    pub id: &'static str,
    pub name: &'static str,
    pub detected: bool,
    pub capability: &'static str,
    pub detail: &'static str,
}

// These two APIs are outside the enabled windows-sys features. Keep the
// declarations private and match the documented Windows ABI.
#[link(name = "advapi32")]
extern "system" {
    fn RegGetValueW(
        hive: *mut c_void,
        key: *const u16,
        value: *const u16,
        flags: u32,
        kind: *mut u32,
        data: *mut c_void,
        bytes: *mut u32,
    ) -> u32;
}
#[link(name = "kernel32")]
extern "system" {
    fn GetPackagesByPackageFamily(
        family: *const u16,
        count: *mut u32,
        names: *mut *mut u16,
        length: *mut u32,
        buffer: *mut u16,
    ) -> u32;
}

const MACHINE: isize = -2147483646;
const USER: isize = -2147483647;
const VIEW64: u32 = 0x10000;
const VIEW32: u32 = 0x20000;
const VERSION: &str = r"SOFTWARE\Microsoft\Windows\CurrentVersion";

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

// Only REG_SZ, no environment expansion, commands, argument parsing, file
// associations, registry walks or ShellExecute resolution.
fn registry(hive: isize, key: &str, value: Option<&str>, view: u32) -> Option<String> {
    let key = wide(key);
    let value = value.map(wide);
    let mut raw = [0u16; 513];
    let mut bytes = std::mem::size_of_val(&raw) as u32;
    // SAFETY: both input strings live through the call, the output is sized in
    // bytes, and a null value name requests only the documented default value.
    let status = unsafe {
        RegGetValueW(
            hive as *mut c_void,
            key.as_ptr(),
            value.as_ref().map_or(null(), |s| s.as_ptr()),
            view | 0x10000000 | 0x2,
            null_mut(),
            raw.as_mut_ptr().cast(),
            &mut bytes,
        )
    };
    if status != 0 || bytes % 2 != 0 {
        return None;
    }
    let s = raw.get(..bytes as usize / 2)?.strip_suffix(&[0])?;
    if s.is_empty() || s.contains(&0) {
        return None;
    }
    String::from_utf16(s).ok()
}

// Look up one package family for this account. A system32 launcher alone does
// not establish that a Store application is installed.
fn registered(family: &str) -> bool {
    let family = wide(family);
    let (mut count, mut length) = (0u32, 0u32);
    // SAFETY: a size query takes null output arrays. Query only fixed IDs.
    let result = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            null_mut(),
            &mut length,
            null_mut(),
        )
    };
    if result != 122 || !(1..=32).contains(&count) || !(1..=16384).contains(&length) {
        return false;
    }
    let mut names = vec![null_mut(); count as usize];
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: arrays match the element counts returned by the size query.
    // Reject failure if the set of installed packages changes between calls.
    let result = unsafe {
        GetPackagesByPackageFamily(
            family.as_ptr(),
            &mut count,
            names.as_mut_ptr(),
            &mut length,
            buffer.as_mut_ptr(),
        )
    };
    result == 0 && count > 0 && !names[0].is_null()
}

fn path_shape(path: &Path, exe: &str) -> Option<u8> {
    let s = path.to_str()?;
    if s.len() > 512 || s.contains(['"', '/']) || s.chars().any(char::is_control) {
        return None;
    }
    let mut parts = path.components();
    let Component::Prefix(prefix) = parts.next()? else {
        return None;
    };
    let Prefix::Disk(letter) = prefix.kind() else {
        return None;
    };
    if parts.next() != Some(Component::RootDir)
        || !path.file_name()?.to_str()?.eq_ignore_ascii_case(exe)
    {
        return None;
    }
    for (index, component) in parts.enumerate() {
        let Component::Normal(name) = component else {
            return None;
        };
        let name = name.to_str()?;
        if index >= 16
            || name.ends_with(['.', ' '])
            || name.contains([':', '*', '?', '<', '>', '|'])
        {
            return None;
        }
    }
    Some(letter)
}

// Reject mapped network drives and substituted paths before any file metadata
// request. Only query each known path from its root down, stopping at the first
// link, placeholder, missing component or non-directory ancestor.
fn local_drive(letter: u8) -> bool {
    let drive = [u16::from(letter), b':' as u16, 0];
    let mut device = [0u16; 512];
    // SAFETY: drive is NUL terminated. The output count is in UTF-16 units.
    let n = unsafe { QueryDosDeviceW(drive.as_ptr(), device.as_mut_ptr(), device.len() as u32) };
    if n == 0 {
        return false;
    }
    let entry = device.split(|&v| v == 0).next().unwrap_or_default();
    let name = String::from_utf16_lossy(entry);
    if !name
        .strip_prefix(r"\Device\HarddiskVolume")
        .is_some_and(|suffix| !suffix.is_empty() && suffix.bytes().all(|v| v.is_ascii_digit()))
    {
        return false;
    }
    let root = [drive[0], drive[1], b'\\' as u16, 0];
    // SAFETY: root is a local, NUL-terminated drive root.
    unsafe { GetDriveTypeW(root.as_ptr()) == 3 }
}

fn present(path: &Path, exe: &str) -> bool {
    let Some(letter) = path_shape(path, exe) else {
        return false;
    };
    if !local_drive(letter) {
        return false;
    }
    let mut cursor = PathBuf::new();
    for component in path.components() {
        cursor.push(component.as_os_str());
        if !matches!(component, Component::Normal(_)) {
            continue;
        }
        let Ok(m) = fs::symlink_metadata(&cursor) else {
            return false;
        };
        if m.file_attributes() & 0x541400 != 0 {
            return false;
        }
        if cursor == path {
            return m.is_file() && m.len() > 0;
        }
        if !m.is_dir() {
            return false;
        }
    }
    false
}

fn app_path(exe: &str) -> Option<PathBuf> {
    let key = format!(r"{VERSION}\App Paths\{exe}");
    for (hive, view) in [(MACHINE, VIEW64), (MACHINE, VIEW32), (USER, 0)] {
        if let Some(value) = registry(hive, &key, None, view) {
            let raw = value
                .strip_prefix('"')
                .and_then(|s| s.strip_suffix('"'))
                .unwrap_or(&value);
            let path = Path::new(raw);
            if present(path, exe) {
                return Some(path.to_owned());
            }
        }
    }
    None
}

fn roots() -> Vec<PathBuf> {
    [
        registry(MACHINE, VERSION, Some("ProgramFilesDir"), VIEW64),
        registry(MACHINE, VERSION, Some("ProgramFilesDir (x86)"), VIEW64),
        registry(
            USER,
            r"SOFTWARE\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders",
            Some("Local AppData"),
            0,
        ),
    ]
    .into_iter()
    .flatten()
    .map(PathBuf::from)
    .collect()
}

fn find(roots: &[PathBuf], exe: &str, folders: &[&str]) -> Option<PathBuf> {
    for root in roots {
        for folder in folders {
            let path = root.join(folder).join(exe);
            if present(&path, exe) {
                return Some(path);
            }
        }
    }
    app_path(exe)
}

/// Opaque discovery result. Future opening must recheck the executable, its
/// publisher and the approved workspace under a separate explicit user action.
/// There is deliberately no invocation method or serializable path.
pub struct VsCodeCandidate {
    _path: PathBuf,
}

// The diff adapter accepts only the conventional install locations. App
// Paths can aid discovery but must not supply a process to receive files.
pub(crate) fn code_diff_candidate() -> Option<PathBuf> {
    roots().into_iter().find_map(|root| {
        [
            r"Microsoft VS Code\Code.exe",
            r"Programs\Microsoft VS Code\Code.exe",
        ]
        .iter()
        .map(|suffix| root.join(suffix))
        .find(|path| present(path, "Code.exe"))
    })
}

pub fn vscode_candidate() -> Option<VsCodeCandidate> {
    find(
        &roots(),
        "Code.exe",
        &[r"Microsoft VS Code", r"Programs\Microsoft VS Code"],
    )
    .map(|path| VsCodeCandidate { _path: path })
}

pub fn inventory() -> Vec<App> {
    let roots = roots();
    let installed = |exe: &str, folders: &[&str]| find(&roots, exe, folders).is_some();
    let office = |exe: &str| {
        installed(
            exe,
            &[
                r"Microsoft Office\root\Office16",
                r"Microsoft Office\Office16",
                r"Microsoft Office\Office15",
                r"Microsoft Office\Office14",
            ],
        )
    };
    let calculator = registered("Microsoft.WindowsCalculator_8wekyb3d8bbwe");
    let mut apps = Vec::new();
    let mut add = |id, name, detected, capability, detail| {
        apps.push(App {
            id,
            name,
            detected,
            capability: if !detected && capability == "control" {
                "unconnected"
            } else {
                capability
            },
            detail,
        })
    };
    add(
        "vscode",
        "Visual Studio Code",
        vscode_candidate().is_some(),
        "handoff",
        "Review a text edit in a separate VS Code window if verified. Without the editor, save both copies locally.",
    );
    add(
        "git",
        "Git",
        installed("git.exe", &[r"Git\cmd", r"Git\bin", r"Programs\Git\cmd"]),
        "unconnected",
        "No repository access or Git commands.",
    );
    add(
        "excel",
        "Excel (classic)",
        office("EXCEL.EXE"),
        "control",
        "Create a new workbook from reviewed figures and check the saved cells.",
    );
    add(
        "word",
        "Word (classic)",
        office("WINWORD.EXE"),
        "control",
        "Write a new document from reviewed text and check its saved paragraphs.",
    );
    add(
        "outlook",
        "Outlook (classic)",
        office("OUTLOOK.EXE"),
        "handoff",
        "Review a prepared EML file manually. No mailbox access or sending.",
    );
    add(
        "blender",
        "Blender",
        installed(
            "blender.exe",
            &[
                r"Blender Foundation\Blender 5.2",
                r"Blender Foundation\Blender 5.1",
                r"Blender Foundation\Blender 5.0",
                r"Blender Foundation\Blender 4.5",
                r"Blender Foundation\Blender 4.4",
                r"Blender Foundation\Blender 4.3",
                r"Blender Foundation\Blender 4.2",
                r"Blender Foundation\Blender 4.1",
                r"Blender Foundation\Blender 4.0",
                r"Blender Foundation\Blender 3.6",
            ],
        ),
        "unconnected",
        "No scene editing or rendering adapter.",
    );
    for (id, name, exe, folder) in [
        (
            "edge",
            "Microsoft Edge",
            "msedge.exe",
            r"Microsoft\Edge\Application",
        ),
        (
            "chrome",
            "Google Chrome",
            "chrome.exe",
            r"Google\Chrome\Application",
        ),
        (
            "firefox",
            "Mozilla Firefox",
            "firefox.exe",
            r"Mozilla Firefox",
        ),
        (
            "brave",
            "Brave",
            "brave.exe",
            r"BraveSoftware\Brave-Browser\Application",
        ),
    ] {
        add(
            id,
            name,
            installed(exe, &[folder]),
            "handoff",
            "Review an exported HTML page manually. No live browser control.",
        );
    }
    add(
        "calculator",
        "Windows Calculator",
        calculator,
        if calculator { "control" } else { "unconnected" },
        if calculator {
            "Approved arithmetic only. Requires a verified Windows bridge and a blank calculator."
        } else {
            "Calculator package registration was not confirmed."
        },
    );
    add(
        "notepad",
        "Notepad",
        registered("Microsoft.WindowsNotepad_8wekyb3d8bbwe"),
        "handoff",
        "Open a saved UTF-8 note manually. No editing of open tabs.",
    );
    add(
        "bambu-studio",
        "Bambu Studio",
        installed(
            "bambu-studio.exe",
            &["Bambu Studio", r"Programs\Bambu Studio"],
        ),
        "handoff",
        "Import a 3MF geometry file manually. No slicing or printing.",
    );
    add(
        "ollama",
        "Ollama",
        installed("ollama.exe", &["Ollama", r"Programs\Ollama"]),
        "endpoint",
        "Optional local API connection. Service state and models were not queried.",
    );
    add(
        "lm-studio",
        "LM Studio",
        installed("LM Studio.exe", &["LM Studio", r"Programs\LM Studio"]),
        "endpoint",
        "Optional OpenAI-compatible local API. Service state and models were not queried.",
    );
    apps
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::HashSet;

    #[test]
    fn rejects_nonlocal_paths_arguments_and_alternate_streams() {
        for value in [
            "Code.exe",
            r"C:Code.exe",
            r"\\server\share\Code.exe",
            r"\\?\C:\Apps\Code.exe",
            r"\\.\C:\Apps\Code.exe",
            r"C:\Apps\..\Code.exe",
            r"C:\Apps\Code.exe --open",
            r"C:\Apps\Other.exe",
            r"C:\Apps\Code.exe:Code.exe",
            r"C:\Apps.\Code.exe",
            r"C:\Apps\Code.exe ",
            r#""C:\Apps\Code.exe" --folder"#,
        ] {
            assert_eq!(path_shape(Path::new(value), "Code.exe"), None);
        }
        assert_eq!(
            path_shape(Path::new(r"C:\My Editor\CODE.EXE"), "Code.exe"),
            Some(b'C')
        );
    }

    #[test]
    fn metadata_does_not_grant_control() {
        let inventory = inventory();
        assert_eq!(inventory.len(), 15);
        let mut ids = HashSet::new();
        for app in &inventory {
            assert!(ids.insert(app.id));
            assert!(matches!(
                app.capability,
                "control" | "unconnected" | "handoff" | "endpoint"
            ));
            if app.capability == "control" {
                assert!(matches!(app.id, "calculator" | "excel" | "word"));
                assert!(app.detected);
            }
            let json = serde_json::to_value(app).unwrap();
            assert_eq!(json.as_object().unwrap().len(), 5);
            assert!(!json.to_string().contains('\\'));
            println!("{}  {}  {}", app.id, app.detected, app.capability);
        }
        assert!(!registered("SwarmOS.TestAbsent_0000000000000"));
    }
}
