// SPDX-License-Identifier: MIT
//! The only parser input on stdin is a bounded response body. Neither the
//! approved URL nor its request headers are forwarded to the guest.
use super::{running, Error, Kind, Projection, Raw};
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
pub(super) const BOUNDARY: &str = include_str!("../../guest/boundary.txt");
pub(super) const READER: &str = include_str!("extract.py");
const INCOMPATIBLE:&str="The isolated web reader needs the trusted SwarmOS WSL guest with Python and Bubblewrap. No pages were requested.";
const MAX_OUTPUT: usize = 16 * 1024;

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
fn command(guest: &Guest, kind: Kind) -> std::result::Result<Command, Error> {
    validate(guest).map_err(|_| Error::Blocked)?;
    let mut path = [0u16; 512];
    let len = unsafe {
        windows_sys::Win32::System::SystemInformation::GetSystemWindowsDirectoryW(
            path.as_mut_ptr(),
            path.len() as u32,
        )
    } as usize;
    if len == 0 || len >= path.len() {
        return Err(Error::Failed);
    }
    let exe = PathBuf::from(String::from_utf16(&path[..len]).map_err(|_| Error::Failed)?)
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
        match kind {
            Kind::Html => "html",
            Kind::Plain => "plain",
        },
    ])
    .env_remove("WSLENV")
    .stdin(Stdio::piped())
    .stdout(Stdio::piped())
    .stderr(Stdio::null())
    .creation_flags(0x08000000);
    Ok(cmd)
}
fn parse(output: &[u8], digest: &str) -> std::result::Result<Projection, Error> {
    let result: Projection = serde_json::from_slice(output).map_err(|_| Error::Failed)?;
    let clean = |s: &str, limit: usize| {
        s.chars().count()<=limit && s==s.trim()
        && !s.chars().any(|c|c.is_control()||matches!(c,'\u{061c}'|'\u{200b}'..='\u{200f}'|'\u{2028}'..='\u{202e}'|'\u{2060}'..='\u{206f}'|'\u{feff}'))
    };
    if result.digest != digest
        || result.excerpt.is_empty()
        || !clean(&result.excerpt, 3000)
        || !clean(&result.title, 200)
    {
        return Err(Error::Blocked);
    }
    Ok(result)
}
pub(super) fn extract(
    guest: &Guest,
    raw: Raw,
    stop: &AtomicBool,
) -> std::result::Result<Projection, Error> {
    running(stop)?;
    let digest = hash(&raw.data);
    let mut child = command(guest, raw.kind)?
        .spawn()
        .map_err(|_| Error::Failed)?;
    let result = (|| {
        let mut stdin = child.stdin.take().ok_or(Error::Failed)?;
        let stdout = child.stdout.take().ok_or(Error::Failed)?;
        let write = thread::spawn(move || stdin.write_all(&raw.data));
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
                return Err(Error::Failed);
            }
            if let Some(status) = child.try_wait().map_err(|_| Error::Failed)? {
                if !status.success() {
                    return Err(Error::Failed);
                }
                if read.is_finished() && write.is_finished() {
                    break;
                }
            }
            thread::sleep(Duration::from_millis(25));
        }
        let output = read.join().ok().and_then(|r| r.ok()).ok_or(Error::Failed)?;
        write
            .join()
            .ok()
            .and_then(|r| r.ok())
            .ok_or(Error::Failed)?;
        if output.len() > MAX_OUTPUT {
            return Err(Error::Blocked);
        }
        parse(&output, &digest)
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let _ = child.wait();
    result
}
pub(super) fn preflight(guest: &Guest, stop: &AtomicBool) -> Result<()> {
    let raw=Raw{kind:Kind::Html,data:b"<html><head><title>Test</title></head><body><main>Ready<script>blocked</script></main></body></html>".to_vec()};
    match extract(guest, raw, stop) {
        Ok(p) if p.title == "Test" && p.excerpt == "Ready" => Ok(()),
        Err(Error::Stopped) => Err(super::STOPPED.into()),
        _ => Err(INCOMPATIBLE.into()),
    }
}
#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn named_nonroot_guest_only() {
        for (distro, user) in [
            ("--exec", "test"),
            ("a", "root"),
            ("a", "0"),
            ("test", "a b"),
            ("a", "--help"),
            ("", "test"),
        ] {
            assert!(validate(&Guest {
                distro: distro.into(),
                user: user.into()
            })
            .is_err());
        }
        assert!(validate(&Guest {
            distro: "SwarmOS-L2".into(),
            user: "swarm".into()
        })
        .is_ok());
    }
    #[test]
    fn reject_forged_truncated_or_injected_guest_output() {
        let digest = hash("x");
        let fixture = serde_json::json!({"title":"Text","excerpt":"Sample","digest":digest});
        let raw = serde_json::to_vec(&fixture).unwrap();
        assert!(parse(&raw, &digest).is_ok());
        assert!(parse(&raw, &hash("y")).is_err());
        assert!(parse(&raw[..raw.len() - 1], &digest).is_err());
        for (key, value) in [
            ("title", "test\u{202e}x"),
            ("excerpt", ""),
            ("excerpt", "a\nb"),
            ("link", "x"),
            ("excerpt", &"a".repeat(3001)),
        ] {
            let mut changed = fixture.clone();
            changed[key] = value.into();
            assert!(parse(&serde_json::to_vec(&changed).unwrap(), &digest).is_err());
        }
    }
}
