// SPDX-License-Identifier: MIT
//! Accept a conventional Microsoft Code installation. No paths or flags
//! from WebView input, a model, shell associations or arbitrary App Paths.
use super::*;
use std::{
    fs::File,
    io::Read,
    os::windows::{
        ffi::OsStrExt,
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    process::{Command, Stdio},
};
use windows_api::{
    core::PCWSTR,
    Win32::{
        Foundation::{HANDLE, HWND},
        Security::{Cryptography::*, WinTrust::*},
    },
};
use windows_sys::Win32::Storage::FileSystem::{
    GetFileVersionInfoSizeW, GetFileVersionInfoW, VerQueryValueW,
};
pub(super) const UNAVAILABLE: &str =
    "A verified VS Code installation is unavailable. Save both copies locally instead.";
const SETTINGS: &[u8] = br#"{
  "telemetry.telemetryLevel":"off",
  "update.mode":"none",
  "extensions.autoCheckUpdates":false,
  "extensions.autoUpdate":false,
  "workbench.enableExperiments":false,
  "workbench.startupEditor":"none",
  "security.workspace.trust.enabled":true,
  "window.restoreWindows":"none",
  "git.enabled":false,
  "chat.disableAIFeatures":true,
  "editor.links":false
}"#;
const FLAGS: &[&str] = &[
    "--new-window",
    "--disable-extensions",
    "--disable-updates",
    "--disable-telemetry",
    "--skip-welcome",
    "--skip-release-notes",
];
pub(super) fn policy() -> Result<String> {
    Ok(hash(bytes(&(
        FLAGS,
        "--user-data-dir",
        "--extensions-dir",
        "--diff",
        hash(SETTINGS),
    ))?))
}
pub(super) struct Checked {
    exe: PathBuf,
    pub pin: String,
    // Keep the verified image open without write or delete sharing through CreateProcess.
    _file: File,
    _portable: Option<portable::Lock>,
}
pub(super) fn installed(stop: Option<&AtomicBool>) -> Result<Checked> {
    crate::launch::standard_user()?;
    if let Some(exe) = crate::app_inventory::code_diff_candidate() {
        return inspect(exe);
    }
    let mut checked = inspect(portable::image()?)?;
    let lock = portable::check(checked.exe.parent().ok_or(UNAVAILABLE)?, stop)?;
    checked.pin = hash(bytes(&(&checked.pin, &lock.pin))?);
    checked._portable = Some(lock);
    Ok(checked)
}
fn no_data(dir: &Path) -> bool {
    // VS Code portable mode silently overrides the two isolation arguments.
    matches!(fs::symlink_metadata(dir.join("data")),Err(e) if e.kind()==std::io::ErrorKind::NotFound)
}
fn microsoft(path: &[u16], file: &File) -> bool {
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(path.as_ptr()),
        hFile: HANDLE(file.as_raw_handle()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        dwStateAction: WTD_STATEACTION_VERIFY,
        ..Default::default()
    };
    // SAFETY: path and the open file outlive the provider. Read its verified
    // chain only while its state is open. Always close that state here.
    unsafe {
        let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
        let hwnd = HWND((-1isize) as _);
        let valid = WinVerifyTrustEx(hwnd, &mut action, &mut data) == 0;
        let provider = if valid && !data.hWVTStateData.is_invalid() {
            WTHelperProvDataFromStateData(data.hWVTStateData)
        } else {
            std::ptr::null_mut()
        };
        let ok = valid
            && !provider.is_null()
            && (|| {
                let signer = WTHelperGetProvSignerFromChain(provider, 0, false, 0);
                let n = signer.as_ref()?.csCertChain;
                if !(2..=16).contains(&n) {
                    return None;
                }
                for index in [0, n - 1] {
                    let cert = WTHelperGetProvCertFromChain(signer, index).as_ref()?;
                    if cert.pCert.is_null() || cert.fTestCert.as_bool() {
                        return None;
                    }
                    let mut subject = [0u16; 128];
                    let size = CertGetNameStringW(
                        cert.pCert,
                        CERT_NAME_ATTR_TYPE,
                        0,
                        Some(szOID_ORGANIZATION_NAME.as_ptr().cast()),
                        Some(&mut subject),
                    ) as usize;
                    if size == 0
                        || String::from_utf16(subject.get(..size - 1)?).ok()?
                            != "Microsoft Corporation"
                    {
                        return None;
                    }
                }
                Some(())
            })()
            .is_some();
        data.dwStateAction = WTD_STATEACTION_CLOSE;
        WinVerifyTrustEx(hwnd, &mut action, &mut data);
        ok
    }
}
fn code_product(path: &[u16]) -> bool {
    // SAFETY: Windows reads a NUL-terminated path, then a live buffer of
    // the reported size. Validate all returned offsets before slicing it.
    unsafe {
        let size = GetFileVersionInfoSizeW(path.as_ptr(), std::ptr::null_mut());
        if !(4..=1_048_576).contains(&size) {
            return false;
        }
        let mut info = vec![0u16; size.div_ceil(2) as usize];
        if GetFileVersionInfoW(path.as_ptr(), 0, size, info.as_mut_ptr().cast()) == 0 {
            return false;
        }
        let query = |s: &str, unit: u32| -> Option<&[u16]> {
            let name: Vec<u16> = s.encode_utf16().chain([0]).collect();
            let (mut p, mut len) = (std::ptr::null_mut(), 0u32);
            if VerQueryValueW(info.as_ptr().cast(), name.as_ptr(), &mut p, &mut len) == 0 {
                return None;
            }
            let off = (p as usize).checked_sub(info.as_ptr() as usize)?;
            if off % 2 != 0 || len % unit != 0 {
                return None;
            }
            let first = off / 2;
            info.get(first..first.checked_add((len / unit) as usize)?)
        };
        let Some(x) = query(r"\VarFileInfo\Translation", 2) else {
            return false;
        };
        x.chunks_exact(2).take(16).any(|pair| {
            let key = format!(
                r"\StringFileInfo\{:04x}{:04x}\ProductName",
                pair[0], pair[1]
            );
            query(&key, 1).is_some_and(|value| {
                value
                    .iter()
                    .copied()
                    .eq("Visual Studio Code\0".encode_utf16())
            })
        })
    }
}
pub(super) fn inspect(exe: PathBuf) -> Result<Checked> {
    let root = exe.parent().ok_or(UNAVAILABLE)?;
    directory(root).map_err(|_| UNAVAILABLE)?;
    if exe.file_name().and_then(|s| s.to_str()) != Some("Code.exe") || !no_data(root) {
        return Err(UNAVAILABLE.into());
    }
    let file = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00300000)
        .open(&exe)
        .map_err(|_| UNAVAILABLE)?;
    let m = file.metadata().map_err(|_| UNAVAILABLE)?;
    if !m.is_file()
        || m.file_attributes() & 0x541400 != 0
        || !(4096..=512 * 1024 * 1024).contains(&m.len())
    {
        return Err(UNAVAILABLE.into());
    }
    let path: Vec<u16> = exe.as_os_str().encode_wide().chain([0]).collect();
    if !microsoft(&path, &file) || !code_product(&path) {
        return Err(UNAVAILABLE.into());
    }
    let mut raw = vec![0u8; 128 * 1024];
    // Stream instead of allocating a second image during the launch check.
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    let mut reader = &file;
    let mut n = 0;
    loop {
        let length = reader.read(&mut raw).map_err(|_| UNAVAILABLE)?;
        if length == 0 {
            break;
        }
        n += length;
        digest.update(&raw[..length]);
    }
    if n as u64 != m.len() {
        return Err(UNAVAILABLE.into());
    }
    let pin = hash(bytes(&(
        "microsoft.vscode.v1",
        hash(exe.to_str().ok_or(UNAVAILABLE)?),
        hex::encode(digest.finalize()),
    ))?);
    Ok(Checked {
        exe,
        pin,
        _file: file,
        _portable: None,
    })
}
fn process(exe: &Path, dir: &Path) -> Command {
    let mut cmd = Command::new(exe);
    // Exclude ELECTRON_RUN_AS_NODE, VSCODE_*, NODE_OPTIONS and provider keys.
    cmd.env_clear();
    for name in [
        "SystemRoot",
        "WINDIR",
        "SystemDrive",
        "LOCALAPPDATA",
        "APPDATA",
        "USERPROFILE",
        "ProgramFiles",
        "ProgramFiles(x86)",
        "ProgramData",
        "HOMEDRIVE",
        "HOMEPATH",
    ] {
        if let Some(value) = std::env::var_os(name) {
            cmd.env(name, value);
        }
    }
    cmd.env("TEMP", dir.join("Temp"))
        .env("TMP", dir.join("Temp"))
        .current_dir(dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .args(FLAGS)
        .arg("--user-data-dir")
        .arg(dir.join("Profile"))
        .arg("--extensions-dir")
        .arg(dir.join("Extensions"))
        .arg("--diff")
        .arg(dir.join(BEFORE))
        .arg(dir.join(PROPOSED));
    cmd
}
pub(super) fn configure(dir: &Path) -> Result<()> {
    for name in ["Profile", "Extensions", "Temp", r"Profile\User"] {
        let sub = dir.join(name);
        fs::create_dir(&sub).map_err(|_| "Cannot create the separate editor profile.")?;
        directory(&sub).map_err(|_| UNAVAILABLE)?;
    }
    save(&dir.join(r"Profile\User\settings.json"), SETTINGS)
}
impl Checked {
    pub(super) fn start(&self, dir: &Path) -> Result<()> {
        if !no_data(self.exe.parent().ok_or(UNAVAILABLE)?)
            || read_output(&dir.join(r"Profile\User\settings.json"), 4096)? != SETTINGS
        {
            return Err(UNAVAILABLE.into());
        }
        // Only request the user's interactive editor. Never send input,
        // close their process or equate a launch request with a saved edit.
        let _child = process(&self.exe, dir).spawn().map_err(|_| UNAVAILABLE)?;
        Ok(())
    }
}
#[cfg(test)]
mod test {
    use super::*;
    #[test]
    fn only_two_inert_file_arguments() {
        let dir = Path::new(r"C:\Example with spaces & punctuation");
        let cmd = process(Path::new(r"C:\Microsoft VS Code\Code.exe"), dir);
        let args: Vec<_> = cmd.get_args().collect();
        let i = args.iter().position(|a| *a == "--diff").unwrap();
        assert_eq!(args.len(), i + 3);
        assert_eq!(args[i + 1], dir.join("Before.txt"));
        assert_eq!(args[i + 2], dir.join("Proposed.txt"));
        assert!(args.iter().any(|a| *a == "--disable-extensions"));
        assert!(!cmd
            .get_envs()
            .any(|(n, _)| n == "NODE_OPTIONS" || n == "VSCODE_PORTABLE"));
    }
}
