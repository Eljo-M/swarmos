// SPDX-License-Identifier: MIT
//! Test-only object names, independent of the production desktop lease.
//! Only noninteractive copies of the Rust test executable run.
use super::*;
use crate::windows::{job::Job, worker::Worker};
use std::{
    io::{BufRead, BufReader, Write},
    process::{Command, Stdio},
    sync::mpsc,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use windows_sys::Win32::{
    Foundation::{GetHandleInformation, HANDLE_FLAG_INHERIT},
    System::Threading::CreateEventW,
};

const FIXTURE: &str = "SWARM_FOCUS_TEST_KEY";
fn key() -> String {
    format!(
        "{}-{}",
        std::process::id(),
        SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    )
}
fn test_name(key: &str) -> String {
    assert!(
        !key.is_empty() && key.len() <= 60 && key.bytes().all(|b| b.is_ascii_digit() || b == b'-')
    );
    format!(r"Local\SwarmOS.TestForeground.v1.{key}")
}

#[test]
fn focus_child() {
    let Ok(key) = std::env::var(FIXTURE) else {
        return;
    };
    let lease = reserve(&test_name(&key), &AtomicBool::new(false));
    let marker = match &lease {
        Ok(_) => "OWNED",
        Err(message) if message == BUSY => "DENIED",
        Err(_) => "FAILED",
    };
    println!("test-lease-{marker}");
    std::io::stdout().flush().unwrap();
    if lease.is_ok() {
        // Upper bound even if a test parent disappears unexpectedly.
        thread::sleep(Duration::from_secs(10));
    }
}

fn contestant(key: &str) -> (Worker, mpsc::Receiver<String>) {
    let mut cmd = Command::new(std::env::current_exe().unwrap());
    cmd.args([
        "--exact",
        "windows::focus::tests::focus_child",
        "--nocapture",
    ])
    .env(FIXTURE, key)
    .stdin(Stdio::null())
    .stdout(Stdio::piped())
    .stderr(Stdio::null());
    let mut child = Worker::start_suspended(&mut cmd, Job::split(2).unwrap()).unwrap();
    let output = child.take_stdout().unwrap();
    let (tx, rx) = mpsc::sync_channel(1);
    thread::spawn(move || {
        for line in BufReader::new(output)
            .lines()
            .take(16)
            .map_while(std::result::Result::ok)
        {
            if let Some((_, result)) = line.split_once("test-lease-") {
                let _ = tx.send(result.to_owned());
                return;
            }
        }
    });
    (child, rx)
}

#[test]
fn simultaneous_processes_have_one_owner_and_shutdown_releases_it() {
    let key = key();
    let stop = AtomicBool::new(false);
    let (mut a, ar) = contestant(&key);
    let (mut b, br) = contestant(&key);
    a.resume(&stop).unwrap();
    b.resume(&stop).unwrap();
    let one = ar.recv_timeout(Duration::from_secs(5)).unwrap();
    let two = br.recv_timeout(Duration::from_secs(5)).unwrap();
    assert!(matches!(
        (one.as_str(), two.as_str()),
        ("OWNED", "DENIED") | ("DENIED", "OWNED")
    ));
    let name = test_name(&key);
    assert_eq!(reserve(&name, &stop).err().as_deref(), Some(BUSY));
    // Abruptly end the owner, without running its Rust destructor.
    a.shutdown();
    b.shutdown();
    assert!(a.try_wait().unwrap().is_some() && b.try_wait().unwrap().is_some());
    let _fresh = reserve(&name, &stop).unwrap();
}

#[test]
fn owner_is_noninheritable_nonrecursive_and_session_local() {
    assert!(NAME.starts_with("Local\\"));
    let name = test_name(&key());
    let stop = AtomicBool::new(false);
    let held = reserve(&name, &stop).unwrap();
    let mut flags = 0;
    assert_ne!(unsafe { GetHandleInformation(held.handle, &mut flags) }, 0);
    assert_eq!(flags & HANDLE_FLAG_INHERIT, 0);
    assert_eq!(reserve(&name, &stop).err().as_deref(), Some(BUSY));
    thread::scope(|scope| {
        scope
            .spawn(|| assert_eq!(reserve(&name, &stop).err().as_deref(), Some(BUSY)))
            .join()
            .unwrap();
    });
    drop(held);
    stop.store(true, Ordering::SeqCst);
    assert!(reserve(&name, &stop).is_err());
    stop.store(false, Ordering::SeqCst);
    let _fresh = reserve(&name, &stop).unwrap();
}

#[test]
fn conflicting_kernel_object_is_not_a_fallback_grant() {
    let name = test_name(&key());
    let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
    let event = unsafe { CreateEventW(std::ptr::null(), 1, 0, wide.as_ptr()) };
    assert!(!event.is_null());
    let blocked = reserve(&name, &AtomicBool::new(false));
    unsafe {
        CloseHandle(event);
    }
    assert_eq!(blocked.err().as_deref(), Some(DENIED));
}
