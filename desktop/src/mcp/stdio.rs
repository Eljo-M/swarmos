//! One approved local MCP server, one agent, one request at a time.
//! A process job limits lifetime and resources. This is not a sandbox. Only
//! run trusted installed applications, whose supporting DLLs are not pinned.
use crate::windows::job::Job;
use anyhow::{anyhow, bail, ensure, Result};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::{
    collections::HashSet,
    fs::{self, File, OpenOptions},
    io::{BufRead, BufReader, Read, Seek, SeekFrom, Write},
    os::windows::{
        fs::{MetadataExt, OpenOptionsExt},
        io::AsRawHandle,
        process::{ChildExt, CommandExt},
    },
    path::{Component, Path, PathBuf},
    process::{Child, Command, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc::{self, Receiver, SyncSender},
    },
    thread,
    time::{Duration, Instant},
};
use windows_sys::Win32::System::{
    SystemInformation::GetSystemWindowsDirectoryW,
    Threading::{ResumeThread, CREATE_NO_WINDOW, CREATE_SUSPENDED},
};

const LIMIT: usize = 512 * 1024;
const IMAGE_LIMIT: u64 = 256 * 1024 * 1024;
const MAX_NOTIFICATIONS: usize = 32;
const PATH_ERROR: &str = "Choose a local, installed MCP executable on a fixed drive.";
const INVALID: &str = "Invalid MCP stdio message.";
const CLOSED: &str = "MCP transport closed. Reconnect before retrying.";
const UNSAFE_ATTRIBUTES: u32 = 0x541400;
const OPEN_REPARSE_POINT: u32 = 0x00200000;

#[derive(Clone, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Spec {
    pub program: PathBuf,
    pub args: Vec<String>,
}

fn allowed_name(name: &str) -> bool {
    let lower = name.to_ascii_lowercase();
    let Some(stem) = lower.strip_suffix(".exe") else {
        return false;
    };
    !stem.is_empty()
        && !stem.ends_with([' ', '.'])
        && !stem.contains([':', '/', '\\', '~'])
        && !matches!(
            stem,
            "cmd"
                | "command"
                | "powershell"
                | "powershell_ise"
                | "pwsh"
                | "wsl"
                | "wslhost"
                | "bash"
                | "sh"
                | "zsh"
                | "dash"
                | "fish"
                | "busybox"
                | "git-bash"
                | "nu"
                | "cscript"
                | "wscript"
                | "mshta"
                | "rundll32"
                | "regsvr32"
                | "msiexec"
                | "explorer"
                | "conhost"
                | "wt"
                | "msbuild"
                | "dotnet"
                | "java"
                | "javaw"
                | "node"
                | "nodejs"
                | "npm"
                | "npx"
                | "deno"
                | "bun"
                | "ruby"
                | "php"
                | "perl"
                | "py"
                | "pyw"
                | "uv"
                | "uvx"
                | "cargo"
                | "rustc"
                | "csc"
                | "installutil"
        )
        && !stem.starts_with("python")
}

fn check_spec(spec: &Spec) -> Result<()> {
    ensure!(
        spec.program
            .file_name()
            .and_then(|n| n.to_str())
            .is_some_and(allowed_name),
        PATH_ERROR
    );
    ensure!(
        spec.args.len() <= 32
            && spec
                .args
                .iter()
                .all(|s| s.len() <= 4096 && !s.chars().any(char::is_control))
            && spec
                .args
                .iter()
                .map(|s| s.encode_utf16().count())
                .sum::<usize>()
                <= 4096,
        "Use at most 32 short, single-line MCP arguments."
    );
    Ok(())
}

// Walk from the drive root down, holding directories without delete sharing.
// Validate every opened handle again before allowing the next path component.
fn lock_dir(path: &Path, held: &mut Vec<File>) -> Result<()> {
    let text = path.to_str().ok_or_else(|| anyhow!(PATH_ERROR))?;
    ensure!(
        path.is_absolute()
            && text.len() <= 1024
            && text.as_bytes().get(1) == Some(&b':')
            && !text.chars().any(char::is_control)
            && path.components().all(|c| match c {
                Component::Normal(n) => n
                    .to_str()
                    .is_some_and(|s| !s.ends_with([' ', '.']) && !s.contains(':')),
                Component::Prefix(_) | Component::RootDir => true,
                _ => false,
            }),
        PATH_ERROR
    );
    let dirs: Vec<_> = path.ancestors().collect();
    ensure!(
        dirs.len() <= 64
            && dirs
                .last()
                .is_some_and(|root| crate::audit::directory(root).is_ok()),
        PATH_ERROR
    );
    for dir in dirs.into_iter().rev().skip(1) {
        let file = OpenOptions::new()
            .access_mode(0x80)
            .share_mode(3)
            .custom_flags(OPEN_REPARSE_POINT | 0x02000000) // FILE_FLAG_BACKUP_SEMANTICS
            .open(dir)
            .map_err(|_| anyhow!(PATH_ERROR))?;
        let meta = file.metadata().map_err(|_| anyhow!(PATH_ERROR))?;
        ensure!(
            meta.is_dir() && meta.file_attributes() & UNSAFE_ATTRIBUTES == 0,
            PATH_ERROR
        );
        held.push(file);
    }
    Ok(())
}

// Check an executable PE image, excluding renamed scripts, data and DLLs.
fn image(file: &mut File, len: u64) -> std::io::Result<bool> {
    let mut dos = [0; 64];
    file.read_exact(&mut dos)?;
    let offset = u32::from_le_bytes(dos[60..64].try_into().unwrap()) as u64;
    if &dos[..2] != b"MZ" || offset < 64 || offset + 26 > len {
        return Ok(false);
    }
    file.seek(SeekFrom::Start(offset))?;
    let mut pe = [0; 26];
    file.read_exact(&mut pe)?;
    let flags = u16::from_le_bytes([pe[22], pe[23]]);
    file.rewind()?;
    Ok(&pe[..4] == b"PE\0\0"
        && flags & 0x2002 == 2
        && matches!(u16::from_le_bytes([pe[24], pe[25]]), 0x10b | 0x20b))
}

fn pinned(spec: &Spec, held: &mut Vec<File>, stop: Option<&AtomicBool>) -> Result<String> {
    check_spec(spec)?;
    lock_dir(
        spec.program.parent().ok_or_else(|| anyhow!(PATH_ERROR))?,
        held,
    )?;
    let mut file = OpenOptions::new()
        .read(true)
        .share_mode(1)
        .custom_flags(OPEN_REPARSE_POINT)
        .open(&spec.program)
        .map_err(|_| anyhow!(PATH_ERROR))?;
    let meta = file.metadata().map_err(|_| anyhow!(PATH_ERROR))?;
    ensure!(
        meta.is_file()
            && meta.file_attributes() & UNSAFE_ATTRIBUTES == 0
            && (90..=IMAGE_LIMIT).contains(&meta.len())
            && image(&mut file, meta.len()).unwrap_or(false),
        PATH_ERROR
    );
    let mut digest = Sha256::new();
    digest.update(b"swarmos.mcp.stdio.v1\0");
    digest.update(serde_json::to_vec(spec).map_err(|_| anyhow!(PATH_ERROR))?);
    digest.update([0]);
    let mut bytes = [0u8; 32768];
    let mut left = meta.len();
    while left != 0 {
        ensure!(
            !stop.is_some_and(|s| s.load(Ordering::SeqCst)),
            "MCP launch cancelled."
        );
        let read = file.read(&mut bytes).map_err(|_| anyhow!(PATH_ERROR))?;
        ensure!(read > 0 && read as u64 <= left, PATH_ERROR);
        digest.update(&bytes[..read]);
        left -= read as u64;
    }
    held.push(file);
    Ok(hex::encode(digest.finalize()))
}

pub fn inspect(spec: &Spec) -> Result<String> {
    pinned(spec, &mut Vec::new(), None)
}

fn root() -> Result<String> {
    let mut buf = [0u16; 1024];
    // SAFETY: This is a writable UTF-16 array and the count is in code units.
    let n = unsafe { GetSystemWindowsDirectoryW(buf.as_mut_ptr(), buf.len() as u32) } as usize;
    ensure!(n > 0 && n < buf.len(), "Windows folder unavailable.");
    String::from_utf16(&buf[..n]).map_err(|_| anyhow!("Invalid Windows folder."))
}

fn valid_method(msg: &Value) -> bool {
    msg["jsonrpc"] == "2.0"
        && msg
            .get("method")
            .and_then(Value::as_str)
            .is_some_and(|s| !s.is_empty() && s.len() <= 256 && !s.chars().any(char::is_control))
        && msg.get("params").is_none_or(Value::is_object)
        && msg.as_object().is_some_and(|o| {
            o.keys()
                .all(|k| matches!(k.as_str(), "jsonrpc" | "id" | "method" | "params"))
        })
}
fn notification(msg: &Value) -> bool {
    valid_method(msg)
        && msg.get("id").is_none()
        && msg["method"].as_str().is_some_and(|m| {
            m.strip_prefix("notifications/")
                .is_some_and(|n| !n.is_empty())
        })
}
fn response(msg: &Value, id: i64) -> bool {
    msg["jsonrpc"] == "2.0"
        && msg["id"].as_i64() == Some(id)
        && msg.as_object().is_some_and(|o| o.len() == 3)
        && (msg.get("result").is_some_and(Value::is_object)
            || msg
                .get("error")
                .is_some_and(|e| e["code"].as_i64().is_some() && e["message"].is_string()))
}

// Derive-based deserialization checks duplicate top-level protocol fields,
// including duplicate IDs that Value would otherwise silently overwrite.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Envelope {
    jsonrpc: String,
    #[serde(default, deserialize_with = "present")]
    id: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    method: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    params: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    result: Option<Value>,
    #[serde(default, deserialize_with = "present")]
    error: Option<Value>,
}
fn present<'de, D: serde::Deserializer<'de>>(d: D) -> std::result::Result<Option<Value>, D::Error> {
    Value::deserialize(d).map(Some)
}
fn parse(line: &[u8]) -> Result<Value> {
    ensure!(
        line.len() <= LIMIT && !line.contains(&b'\r') && !line.contains(&b'\n'),
        INVALID
    );
    let e: Envelope = serde_json::from_slice(line).map_err(|_| anyhow!(INVALID))?;
    let mut out = serde_json::Map::new();
    out.insert("jsonrpc".into(), Value::String(e.jsonrpc));
    for (key, item) in [
        ("id", e.id),
        ("method", e.method),
        ("params", e.params),
        ("result", e.result),
        ("error", e.error),
    ] {
        if let Some(v) = item {
            out.insert(key.into(), v);
        }
    }
    Ok(Value::Object(out))
}
fn read_line(reader: &mut impl BufRead) -> Result<Value> {
    let mut bytes = Vec::new();
    reader
        .take((LIMIT + 3) as u64)
        .read_until(b'\n', &mut bytes)
        .map_err(|_| anyhow!(CLOSED))?;
    ensure!(bytes.pop() == Some(b'\n'), INVALID);
    if bytes.last() == Some(&b'\r') {
        bytes.pop();
    }
    parse(&bytes)
}
fn tick(stop: &AtomicBool, until: Instant) -> Result<Duration> {
    ensure!(!stop.load(Ordering::SeqCst), "MCP operation cancelled.");
    let left = until.saturating_duration_since(Instant::now());
    ensure!(!left.is_zero(), "MCP server timed out.");
    Ok(left.min(Duration::from_millis(20)))
}
fn wait<T>(rx: &Receiver<T>, stop: &AtomicBool, until: Instant) -> Result<T> {
    loop {
        match rx.recv_timeout(tick(stop, until)?) {
            Ok(v) => return Ok(v),
            Err(mpsc::RecvTimeoutError::Timeout) => continue,
            Err(_) => bail!(CLOSED),
        }
    }
}
type WriteJob = (Vec<u8>, SyncSender<bool>);
pub struct Transport {
    child: Child,
    job: Option<Job>,
    writes: Option<SyncSender<WriteJob>>,
    responses: Receiver<Value>,
    ids: HashSet<i64>,
    _locks: Vec<File>,
}
impl Transport {
    pub fn open(spec: &Spec, pin: &str, folder: &Path, stop: &AtomicBool) -> Result<Self> {
        let until = Instant::now() + Duration::from_secs(15);
        tick(stop, until)?;
        let mut held = Vec::new();
        ensure!(
            pinned(spec, &mut held, Some(stop))? == pin,
            "MCP executable or arguments changed. Approve again."
        );
        lock_dir(folder, &mut held)?;
        ensure!(
            fs::read_dir(folder).is_ok_and(|mut files| files.next().is_none()),
            "Provide a new empty MCP workspace."
        );
        let root = root()?;
        let job = Job::new().map_err(|_| anyhow!("MCP resource controls unavailable."))?;
        tick(stop, until)?;
        let mut child = Command::new(&spec.program)
            .args(&spec.args)
            .current_dir(folder)
            .env_clear()
            .env("SystemRoot", root)
            .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| anyhow!("Could not start the approved MCP executable."))?;
        job.bind(&mut child)
            .map_err(|_| anyhow!("Could not constrain the MCP process."))?;
        let mut input = child.stdin.take().ok_or_else(|| anyhow!(CLOSED))?;
        let mut output = BufReader::new(child.stdout.take().ok_or_else(|| anyhow!(CLOSED))?);
        let (tx, responses) = mpsc::sync_channel(4);
        let (writes, rx) = mpsc::sync_channel::<WriteJob>(1);
        let transport = Transport {
            child,
            job: Some(job),
            writes: Some(writes),
            responses,
            ids: HashSet::new(),
            _locks: held,
        };
        thread::Builder::new()
            .spawn(move || {
                while let Ok(line) = read_line(&mut output) {
                    if tx.send(line).is_err() {
                        break;
                    }
                }
            })
            .map_err(|_| anyhow!(CLOSED))?;
        thread::Builder::new()
            .spawn(move || {
                while let Ok((data, ack)) = rx.recv() {
                    let ok = input.write_all(&data).and_then(|_| input.flush()).is_ok();
                    if ack.send(ok).is_err() || !ok {
                        break;
                    }
                }
            })
            .map_err(|_| anyhow!(CLOSED))?;
        tick(stop, until)?;
        // SAFETY: The borrowed primary thread belongs to this suspended child.
        // No server code can run before its job and pipes are established.
        let count = unsafe { ResumeThread(transport.child.main_thread_handle().as_raw_handle()) };
        ensure!(count == 1, "MCP process did not start cleanly.");
        Ok(transport)
    }

    fn shutdown(&mut self) {
        self.writes.take();
        if self.job.take().is_none() {
            return;
        }
        // Closing the job terminates all members even if a pipe thread blocks.
        let _ = self.child.kill();
        let until = Instant::now() + Duration::from_millis(500);
        while Instant::now() < until && matches!(self.child.try_wait(), Ok(None)) {
            thread::sleep(Duration::from_millis(5));
        }
    }

    pub fn exchange(&mut self, req: &Value, stop: &AtomicBool) -> Result<Option<Value>> {
        let result = self.try_exchange(req, stop);
        if result.is_err() {
            self.shutdown();
        }
        result
    }
    fn try_exchange(&mut self, req: &Value, stop: &AtomicBool) -> Result<Option<Value>> {
        let secs = if req["method"] == "tools/call" {
            45
        } else {
            15
        };
        let until = Instant::now() + Duration::from_secs(secs);
        tick(stop, until)?;
        ensure!(valid_method(req), INVALID);
        let id = if notification(req) {
            None
        } else {
            let id = req["id"].as_i64().ok_or_else(|| anyhow!(INVALID))?;
            ensure!(
                self.ids.len() < 4096 && self.ids.insert(id),
                "MCP request ID reused or session limit reached."
            );
            Some(id)
        };
        let mut data = serde_json::to_vec(req).map_err(|_| anyhow!(INVALID))?;
        ensure!(data.len() <= LIMIT, "MCP request is too large.");
        data.push(b'\n');
        let mut notices = 0;
        loop {
            match self.responses.try_recv() {
                Ok(v) => {
                    notices += 1;
                    ensure!(
                        notification(&v) && notices <= MAX_NOTIFICATIONS,
                        "Unexpected MCP server request or response."
                    );
                }
                Err(mpsc::TryRecvError::Empty) => break,
                Err(_) => bail!(CLOSED),
            }
        }
        let (done, ack) = mpsc::sync_channel(1);
        self.writes
            .as_ref()
            .ok_or_else(|| anyhow!(CLOSED))?
            .try_send((data, done))
            .map_err(|_| anyhow!(CLOSED))?;
        ensure!(wait(&ack, stop, until)?, CLOSED);
        let Some(id) = id else { return Ok(None) };
        loop {
            let reply = wait(&self.responses, stop, until)?;
            if notification(&reply) {
                notices += 1;
                ensure!(notices <= MAX_NOTIFICATIONS, "Too many MCP notifications.");
                continue;
            }
            ensure!(
                response(&reply, id),
                "Unexpected MCP request or mismatched response."
            );
            tick(stop, until)?;
            return Ok(Some(reply));
        }
    }
}
impl Drop for Transport {
    fn drop(&mut self) {
        self.shutdown();
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn strict_messages() {
        let line = b"{\"jsonrpc\":\"2.0\",\"id\":3,\"result\":{}}\r\n";
        let reply = read_line(&mut &line[..]).unwrap();
        assert!(response(&reply, 3));
        assert!(!response(&reply, 4));
        assert!(!notification(&reply));
        assert!(notification(
            &json!({"jsonrpc":"2.0","method":"notifications/progress","params":{"progress":7}})
        ));
        assert!(response(
            &json!({"jsonrpc":"2.0","id":2,"error":{"code":-32601,"message":"unsupported"}}),
            2
        ));
        for bad in [
            json!({"jsonrpc":"2.0","id":3,"method":"sampling/createMessage"}),
            json!({"jsonrpc":"2.0","id":3,"result":{},"error":{}}),
            json!({"jsonrpc":"2.0","id":3,"method":"notifications/log"}),
            json!({"jsonrpc":"2.0","id":null,"method":"notifications/log"}),
            json!({"jsonrpc":"2.0","id":"3","result":{}}),
            json!({"jsonrpc":"2.0","id":3,"error":{"message":"missing code"}}),
        ] {
            assert!(!response(&bad, 3) && !notification(&bad));
        }
        assert!(parse(br#"{"jsonrpc":"2.0","id":3,"id":3,"result":{}}"#).is_err());
        assert!(read_line(&mut &line[..line.len() - 2]).is_err());
        assert!(read_line(&mut &vec![b' '; LIMIT + 4][..]).is_err());
        assert!(parse(b"\xff").is_err());
    }

    #[test]
    fn preflight_rejects_hosts_and_nonlocal_paths() {
        for name in [
            "cmd.exe",
            "Powershell.ExE",
            "PowerShell_ISE.exe",
            "WScript.exe",
            "pwsh.exe",
            "wsl.exe",
            "python3.13.exe",
            "node.exe",
            "launch.cmd",
            "command.com",
            "test.exe:extra.exe",
            "x.exe ",
        ] {
            assert!(!allowed_name(name));
        }
        for path in [
            r"..\Fixture.exe",
            r"\\server\share\Fixture.exe",
            r"C:\foo\..\Fixture.exe",
        ] {
            assert!(inspect(&Spec {
                program: path.into(),
                args: vec![]
            })
            .is_err());
        }
        assert!(check_spec(&Spec {
            program: "Server.exe".into(),
            args: vec!["\n".into()]
        })
        .is_err());
        let off = AtomicBool::new(false);
        assert!(tick(&off, Instant::now()).is_err());
        assert!(tick(
            &AtomicBool::new(true),
            Instant::now() + Duration::from_secs(1)
        )
        .is_err());
    }

    // Opt in only after compiling the reviewed test source and recording the
    // binary's SHA-256 in SWARM_MCP_FIXTURE_SHA256. No arbitrary server path.
    #[test]
    #[ignore = "requires a locally compiled, explicitly pinned ReferenceTools.exe"]
    fn two_local_servers() -> Result<()> {
        let work = Path::new(env!("CARGO_MANIFEST_DIR"))
            .parent()
            .unwrap()
            .join("work");
        let program = work.join("devbuild").join("ReferenceTools.exe");
        let expected = std::env::var("SWARM_MCP_FIXTURE_SHA256")?.to_lowercase();
        let stop = AtomicBool::new(false);
        let root = work.join(format!("stdio-{}", crate::audit::token()));
        fs::create_dir(&root)?;
        let spec = |mode: &str| Spec {
            program: program.clone(),
            args: vec![mode.into()],
        };
        let a = spec("stats");
        let b = spec("math");
        let mut held = vec![];
        let pa = pinned(&a, &mut held, None)?;
        let pb = inspect(&b)?;
        assert_ne!(pa, pb);
        ensure!(
            fs::metadata(&program)?.len() < 1024 * 1024
                && crate::proof::hash(fs::read(&program)?) == expected,
            "Fixture changed."
        );
        let dir_a = root.join("stats");
        let dir_b = root.join("math");
        fs::create_dir(&dir_a)?;
        fs::create_dir(&dir_b)?;
        assert!(Transport::open(&a, &pb, &dir_a, &stop).is_err());
        let mut stats = Transport::open(&a, &pa, &dir_a, &stop)?;
        let mut math = Transport::open(&b, &pb, &dir_b, &stop)?;
        assert_ne!(stats.child.id(), math.child.id());
        for (server, name) in [(&mut stats, "text_stats"), (&mut math, "calculate")] {
            let init=server.exchange(&json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{
                "protocolVersion":"2025-11-25","capabilities":{},"clientInfo":{"name":"fixture","version":"1.0"}}}),&stop)?.unwrap();
            assert_eq!(init["result"]["protocolVersion"], "2025-11-25");
            assert!(init["result"]["capabilities"]["tools"].is_object());
            assert!(server
                .exchange(
                    &json!({"jsonrpc":"2.0","method":"notifications/initialized"}),
                    &stop
                )?
                .is_none());
            let list = server
                .exchange(
                    &json!({"jsonrpc":"2.0","method":"tools/list","id":2}),
                    &stop,
                )?
                .unwrap();
            assert_eq!(list["result"]["tools"][0]["name"], name);
        }
        let call = |id: u32, name: &str, args: Value| json!({"jsonrpc":"2.0","method":"tools/call","id":id,"params":{"name":name,"arguments":args}});
        let r = stats
            .exchange(
                &call(3, "text_stats", json!({"text":"Café 世界\nswarm"})),
                &stop,
            )?
            .unwrap();
        let result: Value =
            serde_json::from_str(r["result"]["content"][0]["text"].as_str().unwrap())?;
        assert_eq!(result, json!({"words":3,"lines":2,"utf16":13}));
        let r = math
            .exchange(
                &call(
                    3,
                    "calculate",
                    json!({"left":7,"right":6,"operation":"multiply"}),
                ),
                &stop,
            )?
            .unwrap();
        assert_eq!(r["result"]["content"][0]["text"], "42");
        let wrong = math
            .exchange(&call(4, "text_stats", json!({"text":"unavailable"})), &stop)?
            .unwrap();
        assert_eq!(wrong["error"]["code"], -32602);
        stop.store(true, Ordering::SeqCst);
        for server in [&mut stats, &mut math] {
            assert!(server
                .exchange(&json!({"jsonrpc":"2.0","method":"ping","id":5}), &stop)
                .is_err());
            assert!(server.child.try_wait()?.is_some());
        }
        drop(stats);
        drop(math);
        fs::remove_dir(&dir_a)?;
        fs::remove_dir(&dir_b)?;
        fs::remove_dir(root)?;
        Ok(())
    }
}
