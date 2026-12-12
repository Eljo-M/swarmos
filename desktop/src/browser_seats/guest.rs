// SPDX-License-Identifier: MIT
//! WSL is invoked with fixed argv, never via a shell. No user bytes in argv.
//! Each transient service gets its own resource limits, private virtual display,
//! network namespace and private disposable Chrome profile.
use super::*;
use std::{
    io::{BufRead, BufReader, Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Child, Command, Stdio},
    sync::mpsc::{self, SyncSender},
    thread,
    time::{Duration, Instant},
};
const CONTROL: &str = include_str!("../../guest/browser_seats/controller.py");
const WORKER: &str = include_str!("../../guest/browser_seats/worker.py");
const PROJECT: &str = include_str!("../../guest/project_lab/worker.py");
const DISPLAY: &str = include_str!("../../guest/browser_seats/x11.txt");
const CHROME: &str = "159.0.8154.58";
const LIMITS: [&str; 10] = [
    "NoNewPrivileges=yes",
    "MemoryMax=896M",
    "MemorySwapMax=0",
    "CPUQuota=100%",
    "TasksMax=384",
    "RuntimeMaxSec=25",
    "TimeoutStopSec=2",
    "KillMode=control-group",
    "PrivateNetwork=yes",
    "PrivateTmp=yes",
];
const MAX: u64 = 1_405_000;
const EXIT: &[u8] = b"swarmos-browser-exit-ok\n";

fn control() -> String {
    let worker = WORKER
        .replace(
            "STUDIO_INDEX",
            &hash(include_bytes!("../../studio/index.html")),
        )
        .replace(
            "STUDIO_CSS",
            &hash(include_bytes!("../../studio/style.css")),
        )
        .replace(
            "STUDIO_JS",
            &hash(include_str!("../../studio/app.js").replace("\r\n", "\n")),
        );
    CONTROL
        .replace("XPOLICY", &serde_json::to_string(DISPLAY).unwrap())
        .replace("BROWSER_CODE", &serde_json::to_string(&worker).unwrap())
}
pub(super) fn policy() -> Result<String> {
    Ok(hash(bytes(&(
        "swarmos.browser.v1",
        "SwarmOS-L2",
        "swarm",
        CHROME,
        LIMITS,
        hash(control()),
        VIEWS,
    ))?))
}

fn project_control() -> String {
    CONTROL
        .replace("XPOLICY", &serde_json::to_string(DISPLAY).unwrap())
        .replace("BROWSER_CODE", &serde_json::to_string(PROJECT).unwrap())
}

pub(super) fn project_policy() -> Result<String> {
    Ok(hash(bytes(&(
        "swarmos.lab.test.v1",
        "SwarmOS-L2",
        "swarm",
        CHROME,
        LIMITS,
        hash(project_control()),
        VIEWS,
        "reviewed-local-assets/offline/one-revision/exact-steps/no-host-access",
    ))?))
}

fn command() -> Result<Command> {
    let mut path = [0u16; 512];
    let n = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW(
            path.as_mut_ptr(),
            path.len() as u32,
        )
    } as usize;
    if n == 0 || n >= path.len() {
        return Err(UNAVAILABLE.into());
    }
    let exe = PathBuf::from(String::from_utf16(&path[..n]).map_err(|_| UNAVAILABLE)?)
        .join("System32/wsl.exe");
    let mut cmd = Command::new(exe);
    cmd.args(["-d", "SwarmOS-L2", "-u", "swarm", "--cd", "/tmp", "--exec"])
        .env_remove("WSLENV")
        .creation_flags(0x08000000)
        .stderr(Stdio::null());
    Ok(cmd)
}
struct Worker {
    child: Child,
    unit: String,
    input: SyncSender<Vec<u8>>,
    exited: bool,
}
enum Line {
    Data(usize, Vec<u8>),
    Eof(usize),
    Error,
}
impl Worker {
    fn open(slot: usize, tx: SyncSender<Line>, status: bool, project: bool) -> Result<Self> {
        let unit = format!("swarmos-browser-{}.service", token());
        let mut cmd = command()?;
        cmd.args([
            "/usr/bin/systemd-run",
            "--user",
            "--quiet",
            "--wait",
            "--pipe",
            "--collect",
            "--service-type=exec",
        ])
        .arg(format!("--unit={unit}"));
        for limit in LIMITS {
            cmd.args(["-p", limit]);
        }
        let selector = if status {
            "status".to_owned()
        } else {
            slot.to_string()
        };
        let mut child = cmd
            .args(["/usr/bin/python3", "-I", "-B", "-S", "-c"])
            .arg(if project {
                project_control()
            } else {
                control()
            })
            .arg(selector)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .spawn()
            .map_err(|_| UNAVAILABLE)?;
        let stdout = child.stdout.take().ok_or(UNAVAILABLE)?;
        let mut stdin = child.stdin.take().ok_or(UNAVAILABLE)?;
        let (input, rx) = mpsc::sync_channel::<Vec<u8>>(2);
        let send = tx.clone();
        thread::spawn(move || {
            for data in rx {
                if stdin.write_all(&data).and_then(|_| stdin.flush()).is_err() {
                    let _ = send.send(Line::Error);
                    break;
                }
            }
        });
        thread::spawn(move || {
            let mut reader = BufReader::new(stdout);
            loop {
                let mut line = Vec::new();
                // Project results include up to ten bounded PNG observations.
                let limit = if project { 2_000_000 } else { MAX };
                let item = match reader.by_ref().take(limit).read_until(b'\n', &mut line) {
                    Ok(0) => Line::Eof(slot),
                    Ok(_) if line.ends_with(b"\n") => Line::Data(slot, line),
                    _ => Line::Error,
                };
                let end = !matches!(item, Line::Data(..));
                if tx.send(item).is_err() || end {
                    break;
                }
            }
        });
        Ok(Self {
            child,
            unit,
            input,
            exited: false,
        })
    }
    fn send(&self, mut data: Vec<u8>) -> Result<()> {
        data.push(b'\n');
        self.input.try_send(data).map_err(|_| BAD.into())
    }
}
impl Drop for Worker {
    fn drop(&mut self) {
        if self.exited {
            return;
        }
        // Never terminate a distro or app session. The random service name
        // only addresses this run. RuntimeMaxSec remains an independent bound.
        if let Ok(mut cmd) = command() {
            if let Ok(mut stopper) = cmd
                .args([
                    "/usr/bin/systemctl",
                    "--user",
                    "stop",
                    "--no-block",
                    &self.unit,
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .spawn()
            {
                thread::spawn(move || {
                    let start = Instant::now();
                    while matches!(stopper.try_wait(), Ok(None))
                        && start.elapsed() < Duration::from_secs(3)
                    {
                        thread::sleep(Duration::from_millis(30));
                    }
                    let _ = stopper.kill();
                    let _ = stopper.wait();
                });
            }
        }
        let _ = self.child.kill();
        let _ = self.child.wait();
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Ready {
    ready: bool,
    ns: [u64; 5],
}

pub(super) fn run(
    stop: &AtomicBool,
    source: Option<&Source>,
    on: impl FnMut(usize, usize, Vec<u8>) -> Result<()>,
) -> Result<()> {
    supervise(stop, source, None, on)
}
pub(super) fn run_project(
    stop: &AtomicBool,
    payload: &[u8],
    on: impl FnMut(usize, usize, Vec<u8>) -> Result<()>,
) -> Result<()> {
    if payload.is_empty() || payload.len() >= 262144 || payload.contains(&b'\n') {
        return Err(BAD.into());
    }
    supervise(stop, None, Some(payload), on)
}
fn supervise(
    stop: &AtomicBool,
    source: Option<&Source>,
    project: Option<&[u8]>,
    mut on: impl FnMut(usize, usize, Vec<u8>) -> Result<()>,
) -> Result<()> {
    let status = source.is_none() && project.is_none();
    let lab = project.is_some();
    let count = if status { 1 } else { 2 };
    let begin = Instant::now();
    let (tx, rx) = mpsc::sync_channel(4);
    let mut workers = vec![];
    for slot in 0..count {
        running(stop)?;
        workers.push(Worker::open(slot, tx.clone(), status, lab)?);
    }
    drop(tx);
    let mut namespaces = vec![];
    let mut stage = [0; 2];
    let mut eof = [false; 2];
    let mut approved = false;
    let mut started = false;
    while workers.iter().any(|w| !w.exited) {
        running(stop)?;
        if begin.elapsed() > Duration::from_secs(if status { 15 } else { 30 }) {
            return Err("Browser verification timed out. No completed report.".into());
        }
        match rx.recv_timeout(Duration::from_millis(20)) {
            Ok(Line::Data(slot, line)) => {
                if eof[slot] {
                    return Err(BAD.into());
                }
                match (status, stage[slot]) {
                    (true, 0) if line == b"swarmos-browser-v1\n" => {}
                    (false, 0) => {
                        let ready: Ready =
                            serde_json::from_slice(&line).map_err(|_| UNAVAILABLE)?;
                        if !ready.ready || ready.ns.contains(&0) {
                            return Err(BAD.into());
                        }
                        namespaces.push(ready.ns);
                        if namespaces.len() == 2 {
                            if namespaces[0]
                                .iter()
                                .zip(namespaces[1])
                                .any(|(a, b)| *a == b)
                            {
                                return Err(BAD.into());
                            }
                            let data = if let Some(p) = project {
                                p.to_owned()
                            } else {
                                source.ok_or(BAD)?.payload()?
                            };
                            for (seat, w) in workers.iter().enumerate() {
                                running(stop)?;
                                w.send(data.clone())?;
                                if lab {
                                    on(seat, 0, Vec::new())?;
                                }
                            }
                            approved = true;
                        }
                    }
                    (false, 1) if approved => on(slot, 1, line)?,
                    (false, 2) if lab && line == EXIT => {}
                    (false, 2..=3) if started => on(slot, stage[slot], line)?,
                    (false, 4) if line == EXIT => {}
                    _ => return Err(BAD.into()),
                }
                stage[slot] += 1;
                if !status && !lab && !started && stage == [2, 2] {
                    for w in &workers {
                        running(stop)?;
                        w.send(b"go".to_vec())?;
                    }
                    started = true;
                }
            }
            Ok(Line::Error) => return Err(BAD.into()),
            Ok(Line::Eof(slot)) => {
                if stage[slot]
                    != if status {
                        1
                    } else if lab {
                        3
                    } else {
                        5
                    }
                {
                    return Err(if stage[slot] == 0 { UNAVAILABLE } else { BAD }.into());
                }
                eof[slot] = true;
            }
            Err(mpsc::RecvTimeoutError::Disconnected) => thread::sleep(Duration::from_millis(5)),
            Err(mpsc::RecvTimeoutError::Timeout) => {}
        }
        for (slot, w) in workers.iter_mut().enumerate() {
            if eof[slot] && !w.exited {
                if let Some(status) = w.child.try_wait().map_err(|_| BAD)? {
                    if !status.success() {
                        return Err(BAD.into());
                    }
                    w.exited = true;
                }
            }
        }
    }
    running(stop)
}
pub(super) fn browser() -> &'static str {
    CHROME
}
