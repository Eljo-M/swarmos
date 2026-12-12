// SPDX-License-Identifier: MIT
//! Synthetic loopback peers only. No installed models or external API calls.
use super::*;
use serde_json::json;
use std::{
    io::{ErrorKind, Read, Write},
    net::{TcpListener, TcpStream as Peer},
    os::windows::{
        io::{AsHandle, FromRawHandle},
        process::CommandExt,
    },
    process::{Command, Stdio},
    thread,
};
use windows_sys::Win32::System::Threading::{
    OpenProcess, CREATE_NO_WINDOW, PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SYNCHRONIZE,
};
const TIME: Duration = Duration::from_secs(5);
const TEST_KEY: &str = "0123456789abcdef0123456789abcdef0123456789abcdef0123456789abcdef";

fn current() -> OwnedHandle {
    // Open only this test process. Production uses the held child handle.
    let handle = unsafe {
        OpenProcess(
            PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_SYNCHRONIZE,
            0,
            std::process::id(),
        )
    };
    assert!(!handle.is_null());
    unsafe { OwnedHandle::from_raw_handle(handle) }
}
fn fixture() -> (TcpListener, Endpoint) {
    let listener = TcpListener::bind((Ipv4Addr::LOCALHOST, 0)).unwrap();
    listener.set_nonblocking(true).unwrap();
    let ep = Endpoint::new(current(), listener.local_addr().unwrap().port(), TEST_KEY).unwrap();
    (listener, ep)
}
fn accept(listener: &TcpListener) -> Peer {
    let start = Instant::now();
    loop {
        match listener.accept() {
            Ok((s, _)) => {
                s.set_nonblocking(false).unwrap();
                s.set_read_timeout(Some(TIME)).unwrap();
                s.set_write_timeout(Some(TIME)).unwrap();
                return s;
            }
            Err(e) if e.kind() == ErrorKind::WouldBlock && start.elapsed() < TIME => {
                thread::sleep(Duration::from_millis(3))
            }
            Err(e) => panic!("fixture did not get a connection: {e}"),
        }
    }
}
fn request(s: &mut Peer, method: &str) {
    let mut headers = Vec::new();
    while !headers.ends_with(b"\r\n\r\n") {
        assert!(headers.len() < 4096);
        let mut b = [0u8; 1];
        s.read_exact(&mut b).unwrap();
        headers.push(b[0]);
    }
    let headers = String::from_utf8(headers).unwrap();
    assert!(headers.starts_with(method));
    let headers = headers.to_ascii_lowercase();
    assert!(headers.contains(&format!("\r\nauthorization: bearer {TEST_KEY}\r\n")));
    assert!(headers.contains("\r\nconnection: close\r\n"));
    if method.starts_with("POST") {
        assert!(headers.contains("\r\ncontent-length: 2\r\n"));
        let mut body = [0; 2];
        s.read_exact(&mut body).unwrap();
        assert_eq!(body, *b"{}");
    }
}
fn no_data(s: &mut Peer) {
    let mut byte = [0; 1];
    match s.read(&mut byte) {
        Ok(0) => (),
        Err(e)
            if matches!(
                e.kind(),
                ErrorKind::ConnectionReset | ErrorKind::ConnectionAborted
            ) =>
        {
            ()
        }
        _ => panic!("socket was not closed without further data"),
    }
}

#[test]
fn only_one_exact_established_reverse_tuple() {
    let addr = u32::from_ne_bytes([127, 0, 0, 1]);
    let row = MIB_TCPROW2 {
        dwLocalAddr: addr,
        dwRemoteAddr: addr,
        dwLocalPort: 8085u16.to_be() as u32,
        dwRemotePort: 50001u16.to_be() as u32,
        dwState: MIB_TCP_STATE_ESTAB as u32,
        dwOwningPid: 37,
        ..Default::default()
    };
    let check = |rows: &[MIB_TCPROW2]| matches_server(rows, 8085, 50001, 37);
    assert!(check(&[row]));
    assert!(!check(&[row, row]));
    for invalid in [
        MIB_TCPROW2 {
            dwOwningPid: 0,
            ..row
        },
        MIB_TCPROW2 {
            dwOwningPid: 83,
            ..row
        },
        MIB_TCPROW2 { dwState: 0, ..row },
        MIB_TCPROW2 {
            dwLocalAddr: 0,
            ..row
        },
        MIB_TCPROW2 {
            dwRemoteAddr: 0,
            ..row
        },
        MIB_TCPROW2 {
            dwLocalPort: row.dwRemotePort,
            dwRemotePort: row.dwLocalPort,
            ..row
        },
        MIB_TCPROW2 {
            dwRemotePort: 50002u16.to_be() as u32,
            ..row
        },
    ] {
        assert!(!check(&[invalid]));
    }
    assert!(Endpoint::new(current(), 80, TEST_KEY).is_err());
    assert!(Endpoint::new(current(), 8080, "x").is_err());
}

#[test]
fn health_and_completions_use_fresh_authenticated_sockets() {
    let (listener, ep) = fixture();
    let stop = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(|| {
            for status in ["503 Loading", "200 OK"] {
                let mut s = accept(&listener);
                request(&mut s, "GET /health HTTP/1.1");
                write!(s, "HTTP/1.1 {status}\r\nContent-Length: 0\r\n\r\n").unwrap();
            }
            for _ in 0..2 {
                let mut s = accept(&listener);
                request(&mut s, "POST /v1/chat/completions HTTP/1.1");
                s.write_all(
                    b"HTTP/1.1 200 OK\r\nTransfer-Encoding: chunked\r\n\r\n2\r\n{}\r\n0\r\n\r\n",
                )
                .unwrap();
            }
        });
        assert!(!ep.ready(&stop).unwrap());
        assert!(ep.ready(&stop).unwrap());
        let other = scope.spawn(|| ep.complete(&json!({}), TIME, &stop));
        let rt = tokio::runtime::Builder::new_current_thread()
            .build()
            .unwrap();
        let value = rt
            .block_on(async { ep.complete(&json!({}), TIME, &stop) })
            .unwrap();
        assert_eq!(value, json!({}));
        assert_eq!(other.join().unwrap().unwrap(), value);
        assert!(ep.contains_key(TEST_KEY));
    });
}

#[test]
fn idle_child() {
    if std::env::var_os("SWARM_OWNER_TEST_IDLE").is_some() {
        // Hidden second process representing the expected, still-starting
        // worker. End at EOF when the test parent drops the pipe.
        let _ = std::io::stdin().read(&mut [0]);
    }
}

#[test]
fn different_owner_gets_zero_bytes_and_stale_handle_blocks_reuse() {
    let (listener, local) = fixture();
    let stop = AtomicBool::new(false);
    let mut worker = Command::new(std::env::current_exe().unwrap())
        .args([
            "--exact",
            "planner::loopback::tests::idle_child",
            "--test-threads=1",
        ])
        .env("SWARM_OWNER_TEST_IDLE", "1")
        .creation_flags(CREATE_NO_WINDOW)
        .stdin(Stdio::piped())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()
        .unwrap();
    let endpoint = Endpoint::new(
        worker.as_handle().try_clone_to_owned().unwrap(),
        local.port,
        TEST_KEY,
    )
    .unwrap();
    assert_eq!(endpoint.ready(&stop).unwrap_err(), OWNER);
    no_data(&mut accept(&listener));
    assert_eq!(
        endpoint.complete(&json!({}), TIME, &stop).unwrap_err(),
        OWNER
    );
    no_data(&mut accept(&listener));
    assert!(worker.try_wait().unwrap().is_none());
    drop(worker.stdin.take());
    assert!(worker.wait().unwrap().success());
    // The same port is still live. No connect is attempted after owner exit.
    assert_eq!(endpoint.ready(&stop).unwrap_err(), OWNER);
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}
#[test]
fn stop_before_and_during_request_closes_peer_without_waiting_for_response() {
    let (listener, ep) = fixture();
    let stop = AtomicBool::new(true);
    assert_eq!(ep.ready(&stop).unwrap_err(), STOPPED);
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
    stop.store(false, Ordering::SeqCst);
    thread::scope(|scope| {
        let waiter = scope.spawn(|| ep.complete(&json!({}), TIME, &stop));
        let mut s = accept(&listener);
        request(&mut s, "POST /v1/chat/completions HTTP/1.1");
        let started = Instant::now();
        stop.store(true, Ordering::SeqCst);
        assert_eq!(waiter.join().unwrap().unwrap_err(), STOPPED);
        no_data(&mut s);
        assert!(started.elapsed() < Duration::from_millis(1500));
    });
}

#[test]
fn no_redirects_retries_oversize_or_unbounded_waits() {
    let (listener, ep) = fixture();
    let stop = AtomicBool::new(false);
    thread::scope(|scope| {
        scope.spawn(||{
            for reply in [
                format!("HTTP/1.1 302 Found\r\nLocation: http://127.0.0.1:{}/other\r\nContent-Length: 0\r\n\r\n",ep.port),
                format!("HTTP/1.1 200 OK\r\nContent-Length: {}\r\n\r\n",LIMIT+1)
            ]{
                let mut s=accept(&listener);
                request(&mut s,"POST /v1/chat/completions HTTP/1.1");
                s.write_all(reply.as_bytes()).unwrap();
                no_data(&mut s);
            }
            let mut s=accept(&listener);
            request(&mut s,"POST /v1/chat/completions HTTP/1.1");
            no_data(&mut s);
        });
        assert_eq!(
            ep.complete(&json!({}), TIME, &stop).unwrap_err(),
            "Local model returned HTTP 302."
        );
        assert_eq!(ep.complete(&json!({}), TIME, &stop).unwrap_err(), LARGE);
        assert_eq!(
            ep.complete(&json!({}), Duration::from_millis(500), &stop)
                .unwrap_err(),
            FAILED
        );
    });
    assert_eq!(listener.accept().unwrap_err().kind(), ErrorKind::WouldBlock);
}
