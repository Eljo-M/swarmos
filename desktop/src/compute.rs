// SPDX-License-Identifier: MIT
//! Local runtime selection. A recommendation is a preflight estimate based
//! on live OS budgets, not a hardware guarantee or a model permission.
use crate::{
    audit::directory,
    proof::Result,
    windows::{job::Job, worker::Worker},
    Session,
};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::Read,
    os::windows::fs::{MetadataExt, OpenOptionsExt},
    path::{Path, PathBuf},
    process::{Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc, Mutex, OnceLock,
    },
    thread,
    time::{Duration, Instant, SystemTime, UNIX_EPOCH},
};
use windows_api::{core::Interface, Win32::Graphics::Dxgi::*};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};

const MIB: u64 = 1024 * 1024;
const GPU_MIN: u64 = 1536;
const SMALL: u64 = 491400032;
const LARGE: u64 = 2740937888;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
struct Preferences {
    mode: &'static str,
    cpu_percent: u8,
    slots: u8,
}
impl Preferences {
    fn revised(self, mode: &str, cpu_percent: Option<u8>, slots: Option<u8>) -> Result<Self> {
        let mode = match mode {
            "auto" => "auto",
            "cpu" => "cpu",
            "gpu" => "gpu",
            _ => return Err("Unknown runtime preference.".into()),
        };
        let slots = slots.unwrap_or(self.slots);
        if !matches!(slots, 1 | 2) {
            return Err("Choose one or two simultaneous local generations.".into());
        }
        Ok(Self {
            mode,
            cpu_percent: percentage(cpu_percent.unwrap_or(self.cpu_percent))?,
            slots,
        })
    }
}

fn session() -> &'static Mutex<Preferences> {
    static PREFS: OnceLock<Mutex<Preferences>> = OnceLock::new();
    PREFS.get_or_init(|| {
        Mutex::new(Preferences {
            mode: "auto",
            cpu_percent: initial_percent(std::env::var("SWARM_MODEL_CPU_PERCENT").ok().as_deref()),
            slots: 2,
        })
    })
}
fn settings() -> Preferences {
    *session().lock().unwrap_or_else(|error| error.into_inner())
}

fn percentage(n: u8) -> Result<u8> {
    if (10..=90).contains(&n) && n % 5 == 0 {
        Ok(n)
    } else {
        Err("Choose a local CPU cap from 10% to 90% in 5% increments.".into())
    }
}
fn initial_percent(value: Option<&str>) -> u8 {
    value
        .filter(|s| s.len() == 2 && s.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|s| s.parse::<u8>().ok())
        .and_then(|n| percentage(n).ok())
        .unwrap_or(60)
}

#[derive(Serialize, Clone, Debug)]
pub struct Adapter {
    name: String,
    dedicated_mib: u64,
    budget_mib: u64,
    available_mib: u64,
}
#[derive(Serialize)]
pub struct Info {
    mode: &'static str,
    cpu_percent: u8,
    slots: u8,
    threads: usize,
    ram_mib: u64,
    free_mib: u64,
    vulkan: bool,
    can_gpu: bool,
    recommend_4b: bool,
    adapters: Vec<Adapter>,
}
fn ram() -> (u64, u64) {
    let mut mem = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut mem) } == 0 {
        return (0, 0);
    }
    (mem.ullTotalPhys / MIB, mem.ullAvailPhys / MIB)
}
fn video() -> Vec<Adapter> {
    let mut result = vec![];
    // DXGI can fail in a headless session. Unknown budgets never count as
    // available VRAM. UMA/shared system RAM is not discrete adapter memory.
    unsafe {
        let Ok(factory) = CreateDXGIFactory1::<IDXGIFactory1>() else {
            return result;
        };
        for n in 0..16 {
            let Ok(device) = factory.EnumAdapters1(n) else {
                break;
            };
            let Ok(desc) = device.GetDesc1() else {
                continue;
            };
            if desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32 != 0 {
                continue;
            }
            let length = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..length])
                .trim()
                .to_owned();
            if name.is_empty() || name.chars().any(char::is_control) {
                continue;
            }
            let dedicated_mib = desc.DedicatedVideoMemory as u64 / MIB;
            let mut budget = DXGI_QUERY_VIDEO_MEMORY_INFO::default();
            let ok = device.cast::<IDXGIAdapter3>().is_ok_and(|d| {
                d.QueryVideoMemoryInfo(0, DXGI_MEMORY_SEGMENT_GROUP_LOCAL, &mut budget)
                    .is_ok()
            });
            // This is DXGI headroom for the calling UI process. The runner
            // separately checks Vulkan availability before a GPU launch.
            let (available_mib, budget_mib) = if ok {
                (
                    (budget.Budget.saturating_sub(budget.CurrentUsage) / MIB).min(dedicated_mib),
                    budget.Budget / MIB,
                )
            } else {
                (0, 0)
            };
            result.push(Adapter {
                name,
                dedicated_mib,
                available_mib,
                budget_mib,
            });
        }
    }
    result.sort_by_key(|v| std::cmp::Reverse(v.available_mib));
    result
}
fn check_file(file: &Path, size: u64, expected: &str) -> Result<File> {
    let mut f = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(0x00200000)
        .open(file)
        .map_err(|_| "Could not pin a local runtime file.")?;
    let m = f.metadata().map_err(|_| "Runtime metadata unavailable.")?;
    if !m.is_file()
        || m.len() != size
        || m.file_attributes() & (0x400 | 0x1000 | 0x40000 | 0x100000 | 0x400000) != 0
    {
        return Err("Local runtime file changed. Restore the verified package.".into());
    }
    let mut hash = Sha256::new();
    let mut part = vec![0; 1024 * 1024];
    loop {
        let n = f
            .read(&mut part)
            .map_err(|_| "Local integrity check failed.")?;
        if n == 0 {
            break;
        }
        hash.update(&part[..n])
    }
    if hex::encode(hash.finalize()) != expected {
        return Err("The file does not match the reviewed build. Restore the package.".into());
    }
    Ok(f)
}
pub(crate) fn bundled_model(home: &Path, file: &Path) -> Result<Option<File>> {
    if file.parent() != Some(home.join("models").as_path()) {
        return Ok(None);
    }
    let name = file
        .file_name()
        .and_then(|s| s.to_str())
        .unwrap_or_default();
    let (size, digest) = match name {
        "Qwen3.5-4B-Q4_K_M.gguf" => (
            LARGE,
            "00fe7986ff5f6b463e62455821146049db6f9313603938a70800d1fb69ef11a4",
        ),
        "Qwen2.5-0.5B-Instruct-Q4_K_M.gguf" => (
            SMALL,
            "74a4da8c9fdbcd15bd1f6d01d621410d31c6fc00986f5eb687824e7b93d7a9db",
        ),
        _ => return Ok(None),
    };
    check_file(file, size, digest).map(Some)
}
// ggml-org/llama.cpp b13171 Windows Vulkan x64. The installer extracts
// only the following runtime binaries from the SHA-256 verified archive.
const VK_FILES: &[(&str, u64, &str)] = &[
    (
        "ggml-base.dll",
        857600,
        "98b61e5f1fa447c1805d7599ab1ddcccd70251c82079d5c3f27f7fbef0a7cac9",
    ),
    (
        "ggml-cpu-alderlake.dll",
        1521664,
        "a549250affa980778027b7111c26324e6e68e53caf3c57ca28e32f6b97c07686",
    ),
    (
        "ggml-cpu-cannonlake.dll",
        1756672,
        "906ba35ce7df2ab5b47a387229c1ebc69caaf5d1d025ddcdf8f8abeac6dd5740",
    ),
    (
        "ggml-cpu-cascadelake.dll",
        1726464,
        "b8d527157d9e842aba89430868cd6b6d27b24cc2a6d30fdf56cba7761ef214ba",
    ),
    (
        "ggml-cpu-cooperlake.dll",
        1735168,
        "a1c0213789442dcf66f43755a73bcbc42354adef2a545de2b5fb38c2d9c0c508",
    ),
    (
        "ggml-cpu-haswell.dll",
        1528320,
        "e1be941ade1082d8b04b3aedc382348d9be19ce0d21f505c12596bc9d200670d",
    ),
    (
        "ggml-cpu-icelake.dll",
        1735168,
        "94ec674c20a8cae73b556791fdcf557a9d801de0c7575c51a1dc92c2e057050a",
    ),
    (
        "ggml-cpu-ivybridge.dll",
        1393664,
        "0ad30830ba11692cbc985875037a1600b892aec90380782e71430f5c3157e17f",
    ),
    (
        "ggml-cpu-piledriver.dll",
        1389056,
        "b6904559a6e1cd644557bd0e6047aa88f1fa3105c9de74c058461e6929f00aac",
    ),
    (
        "ggml-cpu-sandybridge.dll",
        1364992,
        "6ca06a8b28d010af5880e3ee9f7214974281b79f94de7aaf562ac5ca3d602fd5",
    ),
    (
        "ggml-cpu-sapphirerapids.dll",
        2013696,
        "8e24c7977d6252b2271c9f27c286817241546c9654d4d60020d470fd8fbedb5c",
    ),
    (
        "ggml-cpu-skylakex.dll",
        1747968,
        "cae807d6d236aa286a7a4f1a6f8a411c4774561d2f3057308fd47d16d6d70acf",
    ),
    (
        "ggml-cpu-sse42.dll",
        988160,
        "20529e3d659ec44e8edb0f577788e6f264d04a35a17b7bbafd0ecf8f583079f1",
    ),
    (
        "ggml-cpu-x64.dll",
        979968,
        "fd4957f8306ae6fbf67282a1cad9ba0cd9a74630e7763f1296a85d8931e7bfa8",
    ),
    (
        "ggml-cpu-zen4.dll",
        1743872,
        "b64fe9d85be2c679e486901a8149afee27fbbaa636b49f540908c91d5f3c30bc",
    ),
    (
        "ggml-vulkan.dll",
        44141568,
        "8d253880afd92677c8c51629a5bfaf5f6bf6be96571d9a4f39738b43f97f067c",
    ),
    (
        "ggml.dll",
        78848,
        "5287c4d70ff6b95af6fa4404657f4ecd703090b22d37edf84c3cb03860239a55",
    ),
    (
        "libomp.dll",
        856064,
        "1e4222f195d84e7355109d778e751dfe3c085e42c947f7fe3d7853181329dd40",
    ),
    (
        "llama-common.dll",
        8863744,
        "464eabe4fb2f37e2c517e7e4b670238bd43bc7916283c2f6d32e96eedc6402de",
    ),
    (
        "llama-server-impl.dll",
        10194432,
        "a8ab4e81483359fd9a684af64518026caf326c4ed0afbf67f36d6753b15b2a33",
    ),
    (
        "llama-server.exe",
        10240,
        "8f3d4c007ce18d85ceb1258030510c4270a4a6d4cc6273a29ac348d4a580f9a9",
    ),
    (
        "llama.dll",
        4367872,
        "487bdf111f932819f892907f4b66c0dac21a4bb8380374ed1f42b931cecd10c2",
    ),
    (
        "mtmd.dll",
        3096064,
        "6567296e0f8560075027600ba4c76231148f07d2bcc4d29941b0c12c099bde88",
    ),
];
fn gpu_files(dir: &Path) -> Result<Vec<File>> {
    directory(dir)?;
    for entry in fs::read_dir(dir).map_err(|_| "Graphics runtime unavailable.")? {
        let file = entry
            .map_err(|_| "Graphics runtime unavailable.")?
            .file_name();
        if !VK_FILES
            .iter()
            .any(|(n, _, _)| *n == file.to_string_lossy())
        {
            return Err("The graphics runtime directory contains an unexpected component.".into());
        }
    }
    VK_FILES
        .iter()
        .map(|(n, s, h)| check_file(&dir.join(n), *s, h))
        .collect()
}
fn budget(model_bytes: u64) -> u64 {
    let m = model_bytes.div_ceil(MIB);
    m.saturating_add((m / 4).max(1024)).max(GPU_MIN)
}
fn hardware(here: &Path) -> Info {
    let Preferences {
        mode,
        cpu_percent,
        slots,
    } = settings();
    let (ram_mib, free_mib) = ram();
    let threads = std::thread::available_parallelism().map_or(1, |n| n.get());
    let adapters = video();
    let vulkan = gpu_files(&here.join("runtime-gpu")).is_ok();
    let can_gpu = vulkan && adapters.iter().any(|a| a.available_mib >= GPU_MIN);
    let recommend_4b = free_mib >= 8192
        || (free_mib >= 4096
            && mode != "cpu"
            && vulkan
            && adapters.iter().any(|a| a.available_mib >= budget(LARGE)));
    Info {
        mode,
        cpu_percent,
        slots,
        threads,
        ram_mib,
        free_mib,
        vulkan,
        can_gpu,
        recommend_4b,
        adapters,
    }
}
fn home() -> Result<PathBuf> {
    std::env::current_exe()
        .ok()
        .and_then(|s| s.parent().map(Path::to_owned))
        .ok_or_else(|| "App folder unavailable.".into())
}
#[tauri::command]
pub async fn compute_info() -> Result<Info> {
    tauri::async_runtime::spawn_blocking(|| Ok(hardware(&home()?)))
        .await
        .map_err(|_| "Cannot read hardware.")?
}
#[tauri::command]
pub async fn compute_set(
    state: tauri::State<'_, Session>,
    mode: String,
    cpu_percent: Option<u8>,
    slots: Option<u8>,
) -> Result<Info> {
    crate::work(state, move |_, _| {
        let proposed = settings().revised(&mode, cpu_percent, slots)?;
        let folder = home()?;
        if proposed.mode == "gpu" && !hardware(&folder).can_gpu {
            return Err("No supported GPU with sufficient dedicated memory is available.".into());
        }
        // Session::run serializes all settings writes. Publish all three
        // settings together so refreshes never see a half-applied preset.
        *session()
            .lock()
            .map_err(|_| "Cannot change this session's limits.")? = proposed;
        Ok(hardware(&folder))
    })
    .await
}

fn norm(name: &str) -> String {
    name.chars()
        .filter(|c| c.is_ascii_alphanumeric())
        .map(|c| c.to_ascii_lowercase())
        .collect()
}
fn select(list: &str, adapters: &[Adapter], needed: u64) -> Option<String> {
    for adapter in adapters {
        if adapter.available_mib < needed {
            continue;
        }
        let name = norm(&adapter.name);
        if name.len() < 4 {
            continue;
        }
        let mut matches = list.lines().filter_map(|line| {
            let (id, rest) = line.trim().split_once(": ")?;
            let id_num = id.strip_prefix("Vulkan")?;
            if id_num.is_empty() || id_num.len() > 2 || !id_num.chars().all(|c| c.is_ascii_digit())
            {
                return None;
            }
            let (gpu, memory) = rest.rsplit_once(" (")?;
            let free = memory
                .split_once(", ")?
                .1
                .strip_suffix(" MiB free)")?
                .parse::<u64>()
                .ok()?;
            if norm(gpu) != name || free < needed {
                return None;
            }
            Some(id.to_string())
        });
        // A duplicate marketing name is ambiguous for a per-adapter budget.
        if let Some(id) = matches.next() {
            if matches.next().is_none()
                && adapters.iter().filter(|a| norm(&a.name) == name).count() == 1
            {
                return Some(id);
            }
        }
    }
    None
}
fn drain(pipe: impl Read + Send + 'static) -> Result<mpsc::Receiver<Result<String>>> {
    let (tx, rx) = mpsc::sync_channel(1);
    thread::Builder::new()
        .spawn(move || {
            let mut data = Vec::new();
            let result = if pipe.take(65537).read_to_end(&mut data).is_ok() && data.len() <= 65536 {
                Ok(String::from_utf8_lossy(&data).into_owned())
            } else {
                Err("Invalid device probe output.".into())
            };
            let _ = tx.send(result);
        })
        .map_err(|_| "Cannot read GPU device information.")?;
    Ok(rx)
}

fn probe(runtime: &Path, stop: &AtomicBool) -> Result<String> {
    let mut cmd = Command::new(runtime.join("llama-server.exe"));
    cmd.current_dir(runtime)
        .env_clear()
        .env(
            "SystemRoot",
            std::env::var_os("SystemRoot").unwrap_or_default(),
        )
        .args(["--list-devices"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped());
    let mut child = Worker::start_suspended(&mut cmd, Job::probe()?)?;
    let stdout = drain(child.take_stdout()?)?;
    let stderr = drain(child.take_stderr()?)?;
    child.resume(stop)?;
    let t = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(code)) if code.success() => break,
            Ok(None) if t.elapsed() < Duration::from_secs(6) && !stop.load(Ordering::SeqCst) => {
                thread::sleep(Duration::from_millis(30))
            }
            _ => {
                return Err("Graphics probe failed.".into());
            }
        }
    }
    drop(child);
    let read = |rx: mpsc::Receiver<Result<String>>| -> Result<String> {
        rx.recv_timeout(Duration::from_millis(500))
            .map_err(|_| "Graphics probe timed out.")?
    };
    Ok(format!("{}\n{}", read(stdout)?, read(stderr)?))
}
pub(crate) struct Engine {
    pub dir: PathBuf,
    pub device: Option<String>,
    pub pins: Vec<File>,
    preferences: Preferences,
}

/// Immutable per-host policy. A phase may reuse a host, but another start
/// with identical settings is still a distinct allocation.
pub(crate) struct Launch {
    pub device: Option<String>,
    pub slots: usize,
    pub cpu_percent: u8,
}
impl Engine {
    pub(crate) fn launch(&self, parallel: bool) -> Arc<Launch> {
        Arc::new(Launch {
            device: self.device.clone(),
            slots: if parallel {
                self.preferences.slots.into()
            } else {
                1
            },
            cpu_percent: self.preferences.cpu_percent,
        })
    }
}
pub(crate) fn width(launch: Option<&Arc<Launch>>) -> usize {
    launch.map_or(2, |l| l.slots)
}
/// Preserve absolute agent indices across differently sized work groups.
pub(crate) fn batches<T>(items: &mut [T], width: usize) -> impl Iterator<Item = (usize, &mut [T])> {
    items
        .chunks_mut(width)
        .enumerate()
        .map(move |(n, group)| (n * width, group))
}

/// Route setup observation only. External provider readiness does not imply
/// a remote inference call, and setup time can include permission dialogs.
#[derive(Clone, Serialize)]
pub(crate) struct Runtime {
    phase: &'static str,
    pub backend: String,
    slots: Option<usize>,
    cpu_percent: Option<u8>,
    reused: bool,
    elapsed_ms: u64,
    ready_utc_ms: u64,
}
impl Runtime {
    pub(crate) fn observed(
        phase: &'static str,
        host: Option<&Arc<Launch>>,
        prior: Option<&Arc<Launch>>,
        online: bool,
        started: Instant,
    ) -> Option<Self> {
        let ready = SystemTime::now().duration_since(UNIX_EPOCH).ok()?;
        Some(Self {
            phase,
            backend: match host {
                Some(h) => h.device.as_deref().unwrap_or("CPU"),
                None if online => "Online",
                None => "Server",
            }
            .into(),
            slots: host.map(|h| h.slots),
            cpu_percent: host.map(|h| h.cpu_percent),
            reused: host.zip(prior).is_some_and(|(a, b)| Arc::ptr_eq(a, b)),
            elapsed_ms: started.elapsed().as_millis().try_into().ok()?,
            ready_utc_ms: ready.as_millis().try_into().ok()?,
        })
    }
}
pub(crate) fn resolve(
    home: &Path,
    file: &Path,
    model_bytes: u64,
    stop: &AtomicBool,
) -> Result<Engine> {
    let preferences = settings();
    let mode = preferences.mode;
    let mut pins: Vec<File> = bundled_model(home, file)?.into_iter().collect();
    let needed = budget(model_bytes);
    if mode != "cpu" && (mode == "gpu" || model_bytes >= MIB * 1024) {
        let dir = home.join("runtime-gpu");
        let adapters = video();
        if adapters.iter().any(|a| a.available_mib >= needed) {
            if let Ok(vk) = gpu_files(&dir) {
                if let Some(device) = probe(&dir, stop)
                    .ok()
                    .and_then(|list| select(&list, &adapters, needed))
                {
                    pins.extend(vk);
                    return Ok(Engine {
                        dir,
                        device: Some(device),
                        pins,
                        preferences,
                    });
                }
            }
        }
        if mode == "gpu" {
            return Err(format!("No verified Vulkan device has a matching live budget of {needed} MiB. Use Auto, CPU or a smaller GGUF."));
        }
    }
    let (_, free) = ram();
    if free > 0 && free < model_bytes.div_ceil(MIB).saturating_add(768) {
        return Err(
            "Low available memory. Free up RAM or choose a smaller GGUF before loading.".into(),
        );
    }
    Ok(Engine {
        dir: home.join("runtime"),
        device: None,
        pins,
        preferences,
    })
}
#[cfg(test)]
mod tests {
    use super::*;

    fn default_prefs() -> Preferences {
        Preferences {
            mode: "auto",
            cpu_percent: 60,
            slots: 2,
        }
    }
    fn fixture(preferences: Preferences, device: Option<&str>) -> Engine {
        Engine {
            dir: PathBuf::new(),
            device: device.map(str::to_string),
            pins: vec![],
            preferences,
        }
    }
    #[test]
    fn presets_apply_together_and_solo_never_reserves_an_idle_slot() {
        let defaults = default_prefs();
        let quiet = defaults.revised("cpu", Some(25), Some(1)).unwrap();
        assert_eq!(quiet.revised("cpu", None, None).unwrap(), quiet);
        assert_eq!(quiet.revised("gpu", Some(55), None).unwrap().slots, 1);
        assert_eq!(quiet.revised("auto", Some(60), Some(2)).unwrap(), defaults);
        for bad in [0, 3, 4, 255] {
            assert!(defaults.revised("cpu", Some(25), Some(bad)).is_err());
        }
        assert!(defaults.revised("unknown", None, Some(1)).is_err());
        assert!(defaults.revised("cpu", Some(22), Some(1)).is_err());
        assert_eq!(fixture(defaults, None).launch(false).slots, 1);
        assert_eq!(fixture(defaults, None).launch(true).slots, 2);
        assert_eq!(fixture(quiet, None).launch(true).slots, 1);
        assert_eq!(width(None), 2); // other endpoints retain their own policy
    }
    #[test]
    fn changing_slots_never_reorders_or_loses_an_assignment() {
        for n in 0..=6 {
            for limit in [1, 2] {
                let mut results = vec![0; n];
                for (offset, batch) in batches(&mut results, limit) {
                    assert!(batch.len() <= limit);
                    // Finish in reverse order, like independent workers.
                    for (i, result) in batch.iter_mut().enumerate().rev() {
                        *result = offset + i + 1;
                    }
                }
                assert_eq!(results, (1..=n).collect::<Vec<_>>());
            }
        }
    }
    #[test]
    fn telemetry_reports_actual_transitions_without_a_path_or_provider_key() {
        let start = Instant::now() - Duration::from_millis(25);
        let gpu = fixture(default_prefs(), Some("Vulkan9"));
        let host = gpu.launch(true);
        let next = gpu.launch(true);
        let observe = |current: Option<&Arc<Launch>>, online| {
            Runtime::observed("Worker", current, Some(&host), online, start).unwrap()
        };
        let same = observe(Some(&host), false);
        assert!(same.reused && same.elapsed_ms >= 25 && same.ready_utc_ms > 0);
        assert_eq!(same.backend, "Vulkan9");
        assert_eq!(same.slots, Some(2));
        assert_eq!(same.cpu_percent, Some(60));
        assert!(!observe(Some(&next), false).reused);
        let cpu = fixture(default_prefs(), None).launch(false);
        let local = observe(Some(&cpu), false);
        assert_eq!(local.backend, "CPU");
        assert_eq!(local.slots, Some(1));
        assert!(!local.reused);
        for (online, label) in [(false, "Server"), (true, "Online")] {
            let report = observe(None, online);
            assert_eq!(report.backend, label);
            assert!(!report.reused);
            let wire = serde_json::to_value(&report).unwrap();
            assert_eq!(wire.as_object().unwrap().len(), 7);
            assert!(wire["slots"].is_null() && wire["cpu_percent"].is_null());
            assert_eq!(wire["phase"], "Worker");
        }
    }

    #[test]
    fn local_cpu_session_limit_is_bounded_and_optional() {
        assert_eq!(initial_percent(None), 60);
        for text in ["5", "11", "+5", " 30", "0", "100", "60%", "90 "] {
            assert_eq!(initial_percent(Some(text)), 60);
        }
        for n in (10..=90).step_by(5) {
            assert_eq!(initial_percent(Some(&n.to_string())), n);
            assert_eq!(percentage(n), Ok(n));
        }
        for n in [0, 9, 11, 91, 255] {
            assert!(percentage(n).is_err());
        }
    }

    #[test]
    fn device_readers_are_bounded_and_drain_independently() {
        let stdout = drain(std::io::Cursor::new(vec![b'x'; 65536])).unwrap();
        let stderr = drain(std::io::Cursor::new(vec![b'y'; 65537])).unwrap();
        assert!(stderr
            .recv_timeout(Duration::from_secs(2))
            .unwrap()
            .is_err());
        assert_eq!(
            stdout
                .recv_timeout(Duration::from_secs(2))
                .unwrap()
                .unwrap()
                .len(),
            65536
        );
    }
    fn adapter(name: &str, amount: u64) -> Adapter {
        Adapter {
            name: name.into(),
            dedicated_mib: amount,
            budget_mib: amount,
            available_mib: amount,
        }
    }
    #[test]
    fn select_only_unique_observed_hardware() {
        let list="Available devices:\n Vulkan0: Fast GPU (8192 MiB, 2800 MiB free)\n Vulkan1: Wide GPU (24576 MiB, 12456 MiB free)";
        let names = [adapter("Fast GPU", 4500), adapter("Wide GPU", 14950)];
        assert_eq!(
            select(list, &names, budget(LARGE)).as_deref(),
            Some("Vulkan1")
        );
        assert_eq!(
            select(list, &names, budget(SMALL)).as_deref(),
            Some("Vulkan0")
        );
        assert_eq!(select(list, &names, budget(20 * 1024 * MIB)), None);
        assert_eq!(select(list, &[adapter("Wide GPU", 64)], 1000), None);
        assert_eq!(
            select(
                list,
                &[adapter("Fast GPU", 4800), adapter("Fast GPU", 6000)],
                1200
            ),
            None
        );
        assert_eq!(
            select(&list.replace("Vulkan1", "Vulkan0 --host"), &names, 4100),
            None
        );
        assert_eq!(select(list, &[adapter("Other GPU", 4800)], 1100), None)
    }
    #[test]
    fn no_model_is_required_for_system_info() {
        let info = hardware(&home().unwrap());
        assert!(info.threads > 0 && info.ram_mib >= info.free_mib);
        for gpu in &info.adapters {
            assert!(gpu.available_mib <= gpu.dedicated_mib && gpu.available_mib <= gpu.budget_mib)
        }
    }
    #[test]
    fn known_bundles_reject_different_bytes() {
        let dir = std::env::temp_dir().join(crate::audit::token());
        fs::create_dir_all(dir.join("models")).unwrap();
        let file = dir.join("models/Qwen3.5-4B-Q4_K_M.gguf");
        fs::write(&file, b"not a model").unwrap();
        assert!(bundled_model(&dir, &file).is_err());
        assert!(check_file(&file, 11, &"0".repeat(64)).is_err());
        assert!(check_file(&file, 11, &crate::proof::hash(b"not a model")).is_ok());
        fs::remove_dir_all(dir).unwrap()
    }
}
