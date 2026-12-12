// SPDX-License-Identifier: MIT
//! Two one-shot readers. Only the chosen bytes, format and decimal convention
//! cross the boundary. The child has no host mounts and no network interface.
use super::{money::Raw, running};
use crate::{
    proof::{hash, Result},
    seats::Guest,
};
use std::{
    io::{Read, Write},
    os::windows::process::CommandExt,
    path::PathBuf,
    process::{Command, Stdio},
    sync::atomic::AtomicBool,
    thread,
    time::{Duration, Instant},
};
pub const BOUNDARY: &str = include_str!("boundary.txt");
pub const READER: &str = include_str!("reader.py");
const MAX_OUTPUT: usize = 96 * 1024;
const INCOMPATIBLE: &str =
    "Choose a trusted non-root SwarmOS guest with Python 3.12, Bubblewrap and Poppler.";
const FAILED: &str =
    "The private reader could not finish. Check the guest and select supported two-column files.";
const FORMAT:&str="Use 1–500 rows headed Reference and Amount. Use a text PDF, a single visible XLSX sheet without formulas, or UTF-8 CSV. Use plain amounts without grouping.";
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct Response {
    digest: String,
    rows: Vec<Raw>,
}
pub(super) fn validate(guest: &Guest) -> Result<()> {
    for value in [&guest.distro, &guest.user] {
        if value.is_empty()
            || value.len() > 64
            || value.starts_with(['-', '.'])
            || !value
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"_-.".contains(&b))
        {
            return Err(INCOMPATIBLE.into());
        }
    }
    if guest.user.eq_ignore_ascii_case("root") || guest.user.bytes().all(|b| b.is_ascii_digit()) {
        return Err(INCOMPATIBLE.into());
    }
    Ok(())
}
fn command(guest: &Guest, kind: &str, decimal: &str) -> Result<Command> {
    validate(guest)?;
    let mut path = [0u16; 512];
    let len = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW(
            path.as_mut_ptr(),
            path.len() as u32,
        )
    } as usize;
    if len == 0 || len >= path.len() {
        return Err(FAILED.into());
    }
    let exe = PathBuf::from(String::from_utf16(&path[..len]).map_err(|_| FAILED)?)
        .join("System32/wsl.exe");
    let mut cmd = Command::new(exe);
    cmd.args([
        "-d",
        &guest.distro,
        "-u",
        &guest.user,
        "--cd",
        "/tmp",
        "--exec",
    ])
    .args(BOUNDARY.split_ascii_whitespace())
    .args([
        "/usr/bin/python3",
        "-I",
        "-B",
        "-S",
        "-c",
        READER,
        kind,
        decimal,
    ])
    .env_remove("WSLENV")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .creation_flags(0x08000000);
    Ok(cmd)
}
pub(super) fn extract(
    guest: &Guest,
    kind: &str,
    decimal: &str,
    raw: Vec<u8>,
    stop: &AtomicBool,
) -> Result<Vec<Raw>> {
    running(stop)?;
    let digest = hash(&raw);
    let mut child = command(guest, kind, decimal)?
        .spawn()
        .map_err(|_| FAILED.to_owned())?;
    let result = (|| {
        let mut stdin = child.stdin.take().ok_or(FAILED.to_owned())?;
        let stdout = child.stdout.take().ok_or(FAILED.to_owned())?;
        let write = thread::spawn(move || stdin.write_all(&raw));
        let read = thread::spawn(move || {
            let mut v = Vec::new();
            stdout
                .take(MAX_OUTPUT as u64 + 1)
                .read_to_end(&mut v)
                .map(|_| v)
        });
        let start = Instant::now();
        loop {
            running(stop)?;
            if start.elapsed() > Duration::from_secs(12) {
                return Err(FAILED.to_owned());
            }
            if let Some(status) = child.try_wait().map_err(|_| FAILED.to_owned())? {
                if !status.success() {
                    return Err(if status.code() == Some(2) {
                        FORMAT.to_owned()
                    } else {
                        FAILED.to_owned()
                    });
                }
                if read.is_finished() && write.is_finished() {
                    break;
                }
            }
            thread::sleep(Duration::from_millis(25));
        }
        let output = read
            .join()
            .ok()
            .and_then(|r| r.ok())
            .ok_or(FAILED.to_owned())?;
        write
            .join()
            .ok()
            .and_then(|r| r.ok())
            .ok_or(FAILED.to_owned())?;
        if output.len() > MAX_OUTPUT {
            return Err(FORMAT.to_owned());
        }
        let answer: Response = serde_json::from_slice(&output).map_err(|_| FORMAT)?;
        if answer.digest != digest {
            return Err(FAILED.into());
        }
        Ok(answer.rows)
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}
