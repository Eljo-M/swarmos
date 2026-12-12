// SPDX-License-Identifier: MIT
//! App launch is distinct from access to its windows. Never use a user path,
//! shell command, registry command, execution alias or shortcut arguments.
//! COM is confined to a short-lived apartment. No COM interface crosses it.
use crate::{
    audit::{directory, token},
    dispatch::read_output,
    permissions,
    proof::*,
    root, work, Session,
};
use serde::Serialize;
use std::{
    collections::BTreeMap,
    fs,
    io::{Read, Seek, SeekFrom},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
    },
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::atomic::{AtomicBool, Ordering},
    time::{Duration, Instant},
};
use tauri::State;
use windows_api::{
    core::{Interface, HSTRING, PCWSTR, PWSTR},
    ApplicationModel::{AppInfo, PackageSignatureKind},
    Win32::{
        Foundation::{HANDLE, HWND},
        Security::WinTrust::*,
        Storage::EnhancedStorage::{PKEY_AppUserModel_ID, PKEY_Link_TargetParsingPath},
        System::{
            Com::{CoCreateInstance, CoTaskMemFree, CLSCTX_LOCAL_SERVER},
            WinRT::{RoInitialize, RoUninitialize, RO_INIT_SINGLETHREADED},
        },
        UI::Shell::{
            ApplicationActivationManager, BHID_EnumItems, FOLDERID_AppsFolder,
            FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86, IApplicationActivationManager,
            IEnumShellItems, IShellItem, IShellItem2, SHGetKnownFolderItem, SHGetKnownFolderPath,
            AO_NONE, KF_FLAG_DEFAULT, KF_FLAG_DONT_VERIFY,
        },
    },
};
pub mod batch;
const MISSING: &str = "The app is unavailable or has changed. Refresh installed apps.";
const FAILED: &str =
    "Windows did not confirm the launch request. Check the desktop before retrying.";
const STOPPED: &str = "Launch stopped before activation.";
const ELEVATED: &str = "Start SwarmOS as a standard user to open installed apps.";
const POLICY: &str = "launch.v1:AppsFolder+reviewed-GUI+signed+no-arguments+native-approval";
#[derive(Clone, Serialize, PartialEq, Eq)]
pub struct Entry {
    pub id: String,
    pub name: String,
    pub kind: &'static str,
}
#[derive(Serialize)]
pub struct Outcome {
    pub anchor: Anchor,
    pub status: &'static str,
    pub name: String,
    pub message: String,
}

#[derive(Clone, PartialEq, Eq, Serialize)]
enum Destination {
    Packaged {
        aumid: String,
        full: String,
    },
    Desktop {
        path: PathBuf,
        size: u64,
        modified: u64,
    },
}
#[derive(Clone, PartialEq, Eq)]
struct Target {
    entry: Entry,
    dest: Destination,
}

impl Target {
    fn new(name: &str, dest: Destination) -> Result<Self> {
        let kind = match &dest {
            Destination::Packaged { .. } => "packaged",
            Destination::Desktop { .. } => "desktop",
        };
        let id = hash(bytes(&(POLICY, name, kind, &dest))?);
        Ok(Self {
            entry: Entry {
                id,
                name: name.into(),
                kind,
            },
            dest,
        })
    }
    fn confirmation(&self) -> Result<String> {
        let identity = match &self.dest {
            Destination::Packaged { aumid, full } => format!("{aumid}\n{full}"),
            Destination::Desktop { path, .. } => path.to_str().ok_or(MISSING)?.into(),
        };
        Ok(format!("Open {} once on this PC?\n\n{}\n\nWindows may bring it to the foreground. The app can restore previous windows, use its existing sign-in and connect to its own services.\n\nNo file, URL, command or other argument will be passed. This grants no permission to inspect or control the app.",self.entry.name,identity))
    }
}

pub(crate) fn standard_user() -> Result<()> {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        Security::{GetTokenInformation, TokenElevation, TokenUIAccess, TOKEN_QUERY},
        System::Threading::{GetCurrentProcess, OpenProcessToken},
    };
    // SAFETY: query-only current process token. Both fields are DWORD sized.
    unsafe {
        let mut h = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut h) == 0 {
            return Err(ELEVATED.into());
        }
        let ok = [TokenElevation, TokenUIAccess].into_iter().all(|kind| {
            let (mut v, mut n) = (1u32, 0u32);
            GetTokenInformation(h, kind, (&mut v as *mut u32).cast(), 4, &mut n) != 0
                && n == 4
                && v == 0
        });
        CloseHandle(h);
        if !ok {
            return Err(ELEVATED.into());
        }
    }
    Ok(())
}
fn permitted(stop: &AtomicBool, start: Instant) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        return Err(STOPPED.into());
    }
    if start.elapsed() > Duration::from_secs(90) {
        return Err(MISSING.into());
    }
    Ok(())
}
struct Apartment;
impl Drop for Apartment {
    fn drop(&mut self) {
        unsafe { RoUninitialize() }
    }
}
fn apartment<T: Send>(f: impl FnOnce() -> Result<T> + Send) -> Result<T> {
    std::thread::scope(|s| {
        s.spawn(|| {
            // SAFETY: initialized and uninitialized once on this dedicated thread.
            unsafe { RoInitialize(RO_INIT_SINGLETHREADED) }.map_err(|_| MISSING)?;
            let _guard = Apartment;
            f()
        })
        .join()
        .map_err(|_| MISSING.to_string())?
    })
}
fn string(raw: windows_api::core::Result<PWSTR>) -> Option<String> {
    let raw = raw.ok()?;
    if raw.is_null() {
        return None;
    }
    // SAFETY: only owned NUL-terminated strings returned by shell getters.
    unsafe {
        let result = raw.to_string().ok();
        CoTaskMemFree(Some(raw.0.cast()));
        result.filter(|s| !s.is_empty() && s.len() <= 512)
    }
}

// Positive identities only. No wildcard activation of arbitrary packages,
// including terminal, settings, installer or shell-host registrations.
fn package_name(id: &str) -> Option<&'static str> {
    Some(match id {
        "Microsoft.WindowsCalculator_8wekyb3d8bbwe!App" => "Calculator",
        "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App" => "Notepad",
        "Microsoft.Paint_8wekyb3d8bbwe!App" => "Paint",
        "Microsoft.WindowsAlarms_8wekyb3d8bbwe!App" => "Clock",
        "Microsoft.ScreenSketch_8wekyb3d8bbwe!App" => "Snipping Tool",
        "Microsoft.Windows.Photos_8wekyb3d8bbwe!App" => "Photos",
        "Microsoft.WindowsCamera_8wekyb3d8bbwe!App" => "Camera",
        "Microsoft.MicrosoftStickyNotes_8wekyb3d8bbwe!App" => "Sticky Notes",
        "Microsoft.Todos_8wekyb3d8bbwe!App" => "Microsoft To Do",
        "Microsoft.Office.OneNote_8wekyb3d8bbwe!microsoft.onenoteim" => "OneNote",
        "Microsoft.ZuneMusic_8wekyb3d8bbwe!Microsoft.ZuneMusic" => "Media Player",
        "Microsoft.Whiteboard_8wekyb3d8bbwe!Microsoft.Whiteboard" => "Whiteboard",
        "Microsoft.OutlookForWindows_8wekyb3d8bbwe!Microsoft.OutlookforWindows" => "Outlook",
        "MSTeams_8wekyb3d8bbwe!MSTeams" => "Microsoft Teams",
        "SpotifyAB.SpotifyMusic_zpdnekdrzrea0!Spotify" => "Spotify",
        "Clipchamp.Clipchamp_yxz26nhyzhsrt!App" => "Clipchamp",
        _ => return None,
    })
}
fn packaged(aumid: &str) -> Option<Target> {
    let name = package_name(aumid)?;
    let info = AppInfo::GetFromAppUserModelId(&HSTRING::from(aumid)).ok()?;
    let package = info.Package().ok()?;
    if info.AppUserModelId().ok()?.to_string_lossy() != aumid
        || info.PackageFamilyName().ok()?.to_string_lossy() != aumid.split_once('!')?.0
        || package.IsDevelopmentMode().ok()?
        || package.IsFramework().ok()?
        || package.IsResourcePackage().ok()?
        || !matches!(
            package.SignatureKind().ok()?,
            PackageSignatureKind::Store | PackageSignatureKind::System
        )
    {
        return None;
    }
    let full = package.Id().ok()?.FullName().ok()?.to_string_lossy();
    if full.len() > 255
        || full.is_empty()
        || !full
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b"._-~".contains(&b))
    {
        return None;
    }
    Target::new(
        name,
        Destination::Packaged {
            aumid: aumid.into(),
            full,
        },
    )
    .ok()
}
fn roots() -> Vec<PathBuf> {
    [FOLDERID_ProgramFiles, FOLDERID_ProgramFilesX86]
        .iter()
        .filter_map(|id| {
            string(unsafe { SHGetKnownFolderPath(id, KF_FLAG_DONT_VERIFY, None) })
                .map(PathBuf::from)
        })
        .collect()
}
fn classic_name(path: &Path, roots: &[PathBuf]) -> Option<&'static str> {
    let raw = path.to_str()?;
    if raw.len() > 512
        || !path.is_absolute()
        || raw.as_bytes().get(1) != Some(&b':')
        || raw.contains(['"', '/', '%', '\0'])
        || !raw.is_ascii()
        || raw.chars().any(char::is_control)
        || raw
            .split('\\')
            .skip(1)
            .any(|s| s.is_empty() || s.ends_with(['.', ' ']) || s.contains(':'))
    {
        return None;
    }
    let lower = raw.to_ascii_lowercase();
    let rel = roots.iter().find_map(|root| {
        lower.strip_prefix(&format!("{}\\", root.to_str()?.to_ascii_lowercase()))
    })?;
    Some(match rel {
        r"microsoft\edge\application\msedge.exe" => "Microsoft Edge",
        r"google\chrome\application\chrome.exe" => "Google Chrome",
        r"mozilla firefox\firefox.exe" => "Firefox",
        r"bravesoftware\brave-browser\application\brave.exe" => "Brave",
        r"microsoft vs code\code.exe" => "Visual Studio Code",
        r"bambu studio\bambu-studio.exe" | r"bambu studio\bambu-studio-launcher.exe" => {
            "Bambu Studio"
        }
        r"videolan\vlc\vlc.exe" => "VLC",
        r"obs-studio\bin\64bit\obs64.exe" => "OBS Studio",
        r"notepad++\notepad++.exe" => "Notepad++",
        r"libreoffice\program\soffice.exe" => "LibreOffice",
        r"inkscape\bin\inkscape.exe" => "Inkscape",
        r"krita (x64)\bin\krita.exe" => "Krita",
        r"audacity\audacity.exe" => "Audacity",
        r"blackmagic design\davinci resolve\resolve.exe" => "DaVinci Resolve",
        r"adobe\acrobat dc\acrobat\acrobat.exe" => "Adobe Acrobat",
        _ => {
            if let Some(version) = rel
                .strip_prefix(r"blender foundation\blender ")
                .and_then(|s| s.strip_suffix(r"\blender.exe"))
            {
                if !version.is_empty()
                    && version.len() <= 12
                    && version.bytes().all(|b| b.is_ascii_digit() || b == b'.')
                {
                    return Some("Blender");
                }
            }
            let file = rel
                .strip_prefix("microsoft office\\root\\office16\\")
                .or_else(|| rel.strip_prefix("microsoft office\\office16\\"))?;
            match file {
                "excel.exe" => "Excel",
                "winword.exe" => "Word",
                "powerpnt.exe" => "PowerPoint",
                "onenote.exe" => "OneNote",
                "outlook.exe" => "Outlook (classic)",
                "visio.exe" => "Visio",
                "winproj.exe" => "Project",
                _ => return None,
            }
        }
    })
}
fn open_local(path: &Path) -> Option<fs::File> {
    directory(path.parent()?).ok()?;
    let file = fs::OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x200000)
        .open(path)
        .ok()?;
    let m = file.metadata().ok()?;
    (m.is_file()
        && (4096..=512 * 1024 * 1024).contains(&m.len())
        && m.file_attributes() & 0x541400 == 0)
        .then_some(file)
}
fn gui(file: &mut fs::File) -> Option<()> {
    let mut dos = [0u8; 64];
    file.read_exact(&mut dos).ok()?;
    let offset = u32::from_le_bytes(dos[60..64].try_into().ok()?);
    if &dos[..2] != b"MZ" || !(64..=1048576).contains(&offset) {
        return None;
    }
    file.seek(SeekFrom::Start(offset.into())).ok()?;
    let mut pe = [0u8; 94];
    file.read_exact(&mut pe).ok()?;
    if &pe[..4] != b"PE\0\0"
        || pe[23] & 0x20 != 0
        || !matches!(&pe[24..26], [11, 1] | [11, 2])
        || pe[92..94] != [2, 0]
    {
        return None;
    }
    file.rewind().ok()
}
fn signed(path: &Path, file: &fs::File) -> bool {
    let Some(name) = path.to_str() else {
        return false;
    };
    let wide: Vec<u16> = name.encode_utf16().chain([0]).collect();
    let mut info = WINTRUST_FILE_INFO {
        cbStruct: std::mem::size_of::<WINTRUST_FILE_INFO>() as u32,
        pcwszFilePath: PCWSTR(wide.as_ptr()),
        hFile: HANDLE(file.as_raw_handle()),
        ..Default::default()
    };
    let mut data = WINTRUST_DATA {
        cbStruct: std::mem::size_of::<WINTRUST_DATA>() as u32,
        dwUIChoice: WTD_UI_NONE,
        dwUnionChoice: WTD_CHOICE_FILE,
        Anonymous: WINTRUST_DATA_0 { pFile: &mut info },
        dwProvFlags: WTD_CACHE_ONLY_URL_RETRIEVAL,
        ..Default::default()
    };
    // SAFETY: no UI or remote retrieval. The file handle, path and WINTRUST
    // structures live through validation. Only exactly zero indicates success.
    let mut action = WINTRUST_ACTION_GENERIC_VERIFY_V2;
    unsafe { WinVerifyTrustEx(HWND((-1isize) as _), &mut action, &mut data) == 0 }
}
fn classic(path: PathBuf, roots: &[PathBuf]) -> Option<Target> {
    let name = classic_name(&path, roots)?;
    let mut file = open_local(&path)?;
    gui(&mut file)?;
    if !signed(&path, &file) {
        return None;
    }
    let m = file.metadata().ok()?;
    Target::new(
        name,
        Destination::Desktop {
            path,
            size: m.len(),
            modified: m.last_write_time(),
        },
    )
    .ok()
}
fn catalog(stop: &AtomicBool) -> Result<Vec<Target>> {
    let start = Instant::now();
    let roots = roots();
    // SAFETY: caller owns an initialized COM apartment for this entire scope.
    let folder: IShellItem =
        unsafe { SHGetKnownFolderItem(&FOLDERID_AppsFolder, KF_FLAG_DEFAULT, None) }
            .map_err(|_| MISSING)?;
    let items: IEnumShellItems =
        unsafe { folder.BindToHandler(None, &BHID_EnumItems) }.map_err(|_| MISSING)?;
    let mut found = BTreeMap::new();
    for _ in 0..2048 {
        permitted(stop, start)?;
        let mut next = [None];
        let mut count = 0;
        unsafe { items.Next(&mut next, Some(&mut count)) }.map_err(|_| MISSING)?;
        if count == 0 {
            break;
        }
        let Some(item) = next[0].as_ref().and_then(|i| i.cast::<IShellItem2>().ok()) else {
            continue;
        };
        let id = string(unsafe { item.GetString(&PKEY_AppUserModel_ID) });
        let target = match id {
            Some(id) if id.contains('!') => packaged(&id),
            _ => {
                // The shell item's label, working directory and launch flags
                // are deliberately ignored, even for a browser shortcut.
                string(unsafe { item.GetString(&PKEY_Link_TargetParsingPath) })
                    .and_then(|path| classic(PathBuf::from(path), &roots))
            }
        };
        if let Some(t) = target {
            found.insert(t.entry.id.clone(), t);
        }
    }
    let mut result: Vec<_> = found.into_values().collect();
    result.sort_by_key(|t| t.entry.name.to_ascii_lowercase());
    Ok(result)
}

fn registered(catalog: &[Target], id: &str) -> Result<Target> {
    if id.len() != 64
        || !id
            .bytes()
            .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
    {
        return Err(MISSING.into());
    }
    let mut matches = catalog.iter().filter(|t| t.entry.id == id);
    let found = matches.next().ok_or(MISSING)?;
    if matches.next().is_some() {
        return Err(MISSING.into());
    }
    Ok(found.clone())
}

fn image_digest(file: &mut fs::File, stop: &AtomicBool, start: Instant) -> Result<String> {
    use sha2::{Digest, Sha256};
    file.rewind().map_err(|_| MISSING)?;
    let mut buffer = [0u8; 65536];
    let mut digest = Sha256::new();
    loop {
        permitted(stop, start)?;
        let count = file.read(&mut buffer).map_err(|_| MISSING)?;
        if count == 0 {
            break;
        }
        digest.update(&buffer[..count]);
    }
    Ok(hex::encode(digest.finalize()))
}
fn activate(
    t: &Target,
    pin: &str,
    stop: &AtomicBool,
    start: Instant,
    attempted: &AtomicBool,
) -> Result<u32> {
    standard_user()?;
    permitted(stop, start)?;
    if registered(&catalog(stop)?, &t.entry.id)? != *t {
        return Err(MISSING.into());
    }
    let pid = match &t.dest {
        Destination::Packaged { aumid, .. } => {
            if pin != t.entry.id || packaged(aumid).as_ref() != Some(t) {
                return Err(MISSING.into());
            }
            // SAFETY: exact trusted AUMID in the current user's app catalog,
            // generic launch contract, null arguments. No URI or file verb.
            let manager: IApplicationActivationManager = unsafe {
                CoCreateInstance(&ApplicationActivationManager, None, CLSCTX_LOCAL_SERVER)
            }
            .map_err(|_| FAILED)?;
            let name = HSTRING::from(aumid);
            permitted(stop, start)?;
            attempted.store(true, Ordering::SeqCst);
            unsafe { manager.ActivateApplication(&name, PCWSTR::null(), AO_NONE) }
                .map_err(|_| FAILED)?
        }
        Destination::Desktop {
            path,
            size,
            modified,
        } => {
            // Hold the signed image open without write/delete sharing through
            // process creation. Never ask the shell to resolve an association,
            // shortcut, executable basename, arguments or elevation verb.
            let mut file = open_local(path).ok_or(MISSING)?;
            let m = file.metadata().map_err(|_| MISSING)?;
            if classic_name(path, &roots()) != Some(t.entry.name.as_str())
                || m.len() != *size
                || m.last_write_time() != *modified
                || gui(&mut file).is_none()
                || !signed(path, &file)
                || image_digest(&mut file, stop, start)? != pin
            {
                return Err(MISSING.into());
            }
            let mut cmd = Command::new(path);
            cmd.current_dir(path.parent().ok_or(MISSING)?)
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
            for name in [
                "NODE_OPTIONS",
                "ELECTRON_RUN_AS_NODE",
                "NODE_PATH",
                "DOTNET_STARTUP_HOOKS",
                "COR_ENABLE_PROFILING",
                "CORECLR_ENABLE_PROFILING",
                "__COMPAT_LAYER",
            ] {
                cmd.env_remove(name);
            }
            permitted(stop, start)?;
            attempted.store(true, Ordering::SeqCst);
            cmd.spawn().map_err(|_| FAILED)?.id()
        }
    };
    if pid == 0 {
        return Err(FAILED.into());
    }
    Ok(pid)
}

fn seal(
    folder: &Path,
    mut chain: Chain,
    id: &str,
    bind: &str,
    result: &Result<u32>,
) -> Result<Anchor> {
    let (status, post) = match result {
        Ok(pid) => ("observed", hash(bytes(&(id, pid, &chain.anchor.run))?)),
        Err(_) => ("failed", id.to_owned()),
    };
    chain.record(
        bind,
        &hash(POLICY),
        id,
        &post,
        "launch.request",
        status,
        "none",
    )?;
    let anchor = chain.anchor.clone();
    drop(chain);
    verify(
        &read_output(&folder.join("receipts.jsonl"), 65536)?,
        &anchor,
    )?;
    create(&folder.join("anchor.json"), &bytes(&anchor)?)?;
    Ok(anchor)
}
fn run(app: &tauri::AppHandle, stop: &AtomicBool, id: String) -> Result<Outcome> {
    standard_user()?;
    let start = Instant::now();
    let target = apartment(|| registered(&catalog(stop)?, &id))?;
    let pin = match &target.dest {
        Destination::Packaged { .. } => id.clone(),
        Destination::Desktop { path, .. } => {
            image_digest(&mut open_local(path).ok_or(MISSING)?, stop, start)?
        }
    };
    permitted(stop, start)?;
    let focus = crate::windows::focus::acquire(stop)?;
    permissions::approve_leased(
        &focus,
        app,
        "Open installed application?",
        &target.confirmation()?,
        stop,
    )?;
    permitted(stop, start)?;
    let base = root(app)?;
    let run = token();
    let folder = base.join(format!("launch-{run}"));
    fs::create_dir(&folder).map_err(|_| "Cannot create the launch receipt folder.")?;
    directory(&folder)?;
    let document = bytes(&(POLICY, &run, &target.entry, &pin))?;
    let bind = hash(&document);
    create(&folder.join("plan.json"), &document)?;
    let receipts = folder.join("receipts.jsonl");
    let mut chain = Chain::new(
        &receipts,
        &run,
        &hash(rand::random::<[u8; 32]>()),
        identity(&base)?,
    )?;
    let policy = hash(POLICY);
    chain.record(
        &bind,
        &policy,
        &id,
        &id,
        "launch.approve",
        "prepared",
        "none",
    )?;
    let result = apartment(|| activate(&target, &pin, stop, start, &AtomicBool::new(false)));
    let anchor=seal(&folder,chain,&id,&bind,&result).map_err(|err|{
        if result.is_ok(){
            "Windows accepted the launch request, but the receipt could not be verified. Check the app before retrying.".to_string()
        }else{err}
    })?;
    result?;
    let name = target.entry.name;
    let message=format!("Windows accepted the request to open {name}. No visible window or app action was verified.");
    Ok(Outcome {
        anchor,
        status: "accepted",
        name,
        message,
    })
}

#[tauri::command]
pub async fn launch_list(state: State<'_, Session>) -> Result<Vec<Entry>> {
    work(state, |t, stop| {
        t.launch_batch = None;
        standard_user()?;
        let entries = apartment(|| catalog(stop))?;
        Ok(entries.into_iter().map(|target| target.entry).collect())
    })
    .await
}
#[tauri::command]
pub async fn launch_app(
    app: tauri::AppHandle,
    state: State<'_, Session>,
    id: String,
) -> Result<Outcome> {
    work(state, move |t, stop| {
        t.launch_batch = None;
        let result=run(&app,stop,id)?;
        if result.status=="accepted" && !stop.load(Ordering::SeqCst){
            t.handoffs.launch(&result.name,&result.anchor);
        }
        Ok(result)
    }).await
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn exact_only() {
        for bad in [
            "Microsoft.WindowsTerminal_8wekyb3d8bbwe!App",
            "Microsoft.WindowsNotepad_8wekyb3d8bbwe!App /x",
            "shell:AppsFolder",
            "Microsoft.WindowsCalculator_8wekyb3d8bbwe!Admin",
            "Windows.PowerShell",
            "",
        ] {
            assert!(package_name(bad).is_none());
        }
        let roots = [PathBuf::from(r"C:\Program Files")];
        assert_eq!(
            classic_name(
                Path::new(r"C:\Program Files\Microsoft Office\root\Office16\WINWORD.EXE"),
                &roots
            ),
            Some("Word")
        );
        for invalid in [
            r"C:\Program Files\cmd.exe",
            r"C:\Users\me\chrome.exe",
            r"C:\Program Files\Microsoft Office\root\Office16\EXCEL.EXE:other",
            r"C:\Program Files\Microsoft VS Code\Code.exe --help",
            r"C:\Program Files\..\Microsoft VS Code\Code.exe",
            r"C:\Program Files\PowerShell\pwsh.exe",
            r"\\host\Program Files\Microsoft VS Code\Code.exe",
            r"C:\Program Files\Vendor\installer.exe",
            r"C:\Program Files\Blender Foundation\Blender ..\blender.exe",
            r"C:\Program Files\Microsoft VS Code\Code.exe.lnk",
        ] {
            assert!(
                classic_name(Path::new(invalid), &roots).is_none(),
                "{invalid}"
            );
        }
    }
    #[test]
    fn pin_binds_registration_and_version() -> Result<()> {
        let package = |full: &str| {
            Target::new(
                "Paint",
                Destination::Packaged {
                    aumid: "Microsoft.Paint_8wekyb3d8bbwe!App".into(),
                    full: full.into(),
                },
            )
        };
        let before = package("Microsoft.Paint_1")?;
        let after = package("Microsoft.Paint_2")?;
        assert!(registered(std::slice::from_ref(&before), &before.entry.id).is_ok());
        assert!(registered(&[after], &before.entry.id).is_err());
        assert!(registered(&[before.clone(), before.clone()], &before.entry.id).is_err());
        assert!(registered(&[before], r"C:\some.exe").is_err());
        assert!(permitted(&AtomicBool::new(true), Instant::now()).is_err());
        assert!(permitted(
            &AtomicBool::new(false),
            Instant::now() - Duration::from_secs(91)
        )
        .is_err());
        Ok(())
    }
    #[test]
    fn request_proof_only() -> Result<()> {
        for (result, state) in [(Ok(17), "observed"), (Err(STOPPED.into()), "failed")] {
            let run = token();
            let folder = std::env::temp_dir().join(format!("launch-test-{run}"));
            fs::create_dir(&folder).unwrap();
            let path = folder.join("receipts.jsonl");
            let key = ed25519_dalek::SigningKey::from_bytes(&[7; 32]);
            let id = hash("test-target");
            let plan = hash("test-plan");
            let mut chain = Chain::new(&path, &run, &hash("nonce"), key)?;
            chain.record(
                &plan,
                &hash(POLICY),
                &id,
                &id,
                "launch.approve",
                "prepared",
                "none",
            )?;
            let anchor = seal(&folder, chain, &id, &plan, &result)?;
            let records = verify(&read_output(&path, 65536)?, &anchor)?;
            assert_eq!(records.len(), 2);
            assert_eq!(records[1].status, state);
            fs::remove_file(path).unwrap();
            fs::remove_file(folder.join("anchor.json")).unwrap();
            fs::remove_dir(folder).unwrap();
        }
        Ok(())
    }
    #[test]
    #[ignore = "Read-only inventory of local installed apps. Never launches apps."]
    fn installed_inventory() -> Result<()> {
        standard_user()?;
        let found = apartment(|| catalog(&AtomicBool::new(false)))?;
        for t in &found {
            assert!(registered(&found, &t.entry.id)? == *t);
            assert!(!bytes(&t.entry)?.contains(&b'\\'));
            println!("{} {}", t.entry.kind, t.entry.name);
        }
        println!("{} eligible launch targets", found.len());
        Ok(())
    }
}
