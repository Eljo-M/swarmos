// SPDX-License-Identifier: MIT
//! One direct HTTP/1 connection per bundled-worker request. Authenticate the
//! connected server-side socket, not a prior snapshot of the listening port.
//! Never used for a user-configured local endpoint or a remote service.
use crate::proof::Result;
use http_body_util::{BodyExt, Full};
use hyper::{body::Bytes, client::conn::http1, header, Request};
use hyper_util::rt::TokioIo;
use serde_json::Value;
use std::{
    net::{Ipv4Addr, SocketAddr},
    os::windows::io::{AsRawHandle, OwnedHandle},
    sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    },
    time::{Duration, Instant},
};
use tokio::{net::TcpStream, time::timeout};
use windows_sys::Win32::{
    Foundation::{ERROR_INSUFFICIENT_BUFFER, WAIT_TIMEOUT},
    NetworkManagement::IpHelper::{GetTcpTable2, MIB_TCPROW2, MIB_TCPTABLE2, MIB_TCP_STATE_ESTAB},
    System::Threading::{GetProcessId, WaitForSingleObject},
};
use zeroize::Zeroizing;

#[cfg(test)]
mod tests;

const OWNER:&str="Cannot confirm that the connected local endpoint belongs to this model worker. No request was sent.";
const FAILED: &str = "The bundled model worker did not respond.";
const STOPPED: &str = "Local model request cancelled.";
const LARGE: &str = "Model reply too large.";
const LIMIT: usize = 524288;

#[derive(Clone)]
pub(crate) struct Endpoint {
    process: Arc<OwnedHandle>,
    pid: u32,
    port: u16,
    key: Arc<Zeroizing<String>>,
}

fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        return Err(STOPPED.into());
    }
    Ok(())
}
fn matches_server(rows: &[MIB_TCPROW2], server: u16, client: u16, pid: u32) -> bool {
    let addr = u32::from_ne_bytes(Ipv4Addr::LOCALHOST.octets());
    let mut matched = rows.iter().filter(|r| {
        r.dwState == MIB_TCP_STATE_ESTAB as u32
            && r.dwLocalAddr == addr
            && r.dwRemoteAddr == addr
            && u16::from_be(r.dwLocalPort as u16) == server
            && u16::from_be(r.dwRemotePort as u16) == client
    });
    matched.next().is_some_and(|r| r.dwOwningPid == pid) && matched.next().is_none()
}
fn owner(server: u16, client: u16, pid: u32) -> Result<()> {
    // IP Helper has no exact-row lookup returning the owner. Filter locally,
    // never log the table or retain unrelated rows. Bound allocation and
    // tolerate a growing table between the size and fill calls.
    let mut size = 0u32;
    for _ in 0..4 {
        if size > 8 * 1024 * 1024 {
            return Err(OWNER.into());
        }
        let mut buffer = Zeroizing::new(vec![0u32; (size as usize).div_ceil(4)]);
        let raw = if size == 0 {
            std::ptr::null_mut()
        } else {
            buffer.as_mut_ptr().cast::<MIB_TCPTABLE2>()
        };
        // SAFETY: the first call queries capacity. Subsequent buffers have
        // u32 alignment and at least size bytes. Returned counts are untrusted.
        let status = unsafe { GetTcpTable2(raw, &mut size, 0) };
        if status == ERROR_INSUFFICIENT_BUFFER {
            continue;
        }
        let header = std::mem::offset_of!(MIB_TCPTABLE2, table);
        let used = size as usize;
        if status != 0 || raw.is_null() || used < header || used > buffer.len() * 4 {
            return Err(OWNER.into());
        }
        let count = buffer[0] as usize;
        if count == 0 || count > (used - header) / std::mem::size_of::<MIB_TCPROW2>() {
            return Err(OWNER.into());
        }
        // SAFETY: offset and row layout come from the Windows SDK binding.
        // All fields are integers. No row outlives the zeroized buffer.
        let rows = unsafe {
            std::slice::from_raw_parts(raw.cast::<u8>().add(header).cast::<MIB_TCPROW2>(), count)
        };
        if matches_server(rows, server, client, pid) {
            return Ok(());
        }
        break;
    }
    Err(OWNER.into())
}

impl Endpoint {
    pub(super) fn new(process: OwnedHandle, port: u16, key: &str) -> Result<Self> {
        if port < 1024
            || key.len() != 64
            || !key
                .bytes()
                .all(|b| b.is_ascii_digit() || matches!(b, b'a'..=b'f'))
        {
            return Err(OWNER.into());
        }
        let pid = unsafe { GetProcessId(process.as_raw_handle()) };
        let ep = Self {
            process: Arc::new(process),
            pid,
            port,
            key: Arc::new(Zeroizing::new(key.into())),
        };
        ep.alive()?;
        Ok(ep)
    }
    fn alive(&self) -> Result<()> {
        // A PID lookup alone cannot disambiguate process-ID reuse.
        if self.pid == 0
            || unsafe { WaitForSingleObject(self.process.as_raw_handle(), 0) } != WAIT_TIMEOUT
        {
            return Err(OWNER.into());
        }
        Ok(())
    }
    pub(crate) fn contains_key(&self, text: &str) -> bool {
        text.contains(self.key.as_str())
    }
    fn authenticate(&self, stream: &TcpStream) -> Result<()> {
        self.alive()?;
        let peer = stream.peer_addr().map_err(|_| OWNER)?;
        let addr = stream.local_addr().map_err(|_| OWNER)?;
        if peer != SocketAddr::from((Ipv4Addr::LOCALHOST, self.port))
            || addr.ip() != Ipv4Addr::LOCALHOST
            || addr.port() == 0
            || addr.port() == self.port
        {
            return Err(OWNER.into());
        }
        owner(self.port, addr.port(), self.pid)?;
        self.alive()
    }
    // A private current-thread runtime owns the socket driver. Dropping it
    // closes pending sends and reads on cancellation or deadline. No detached
    // HTTP task can run in a future turn.
    fn call(
        &self,
        body: Option<&Value>,
        budget: Duration,
        stop: &AtomicBool,
    ) -> Result<Option<Zeroizing<Vec<u8>>>> {
        check(stop)?;
        self.alive()?;
        let work = || {
            let runtime = tokio::runtime::Builder::new_current_thread()
                .enable_io()
                .enable_time()
                .build()
                .map_err(|_| FAILED)?;
            runtime.block_on(async {
                let mut task = std::pin::pin!(self.send(body, stop));
                let start = Instant::now();
                loop {
                    check(stop)?;
                    let Some(left) = budget.checked_sub(start.elapsed()) else {
                        return Err(FAILED.into());
                    };
                    if let Ok(result) =
                        timeout(left.min(Duration::from_millis(20)), task.as_mut()).await
                    {
                        check(stop)?;
                        return result;
                    }
                }
            })
        };
        if tokio::runtime::Handle::try_current().is_ok() {
            std::thread::scope(|scope| {
                std::thread::Builder::new()
                    .spawn_scoped(scope, work)
                    .map_err(|_| FAILED)?
                    .join()
                    .map_err(|_| FAILED)?
            })
        } else {
            work()
        }
    }
    async fn send(
        &self,
        body: Option<&Value>,
        stop: &AtomicBool,
    ) -> Result<Option<Zeroizing<Vec<u8>>>> {
        check(stop)?;
        let address = SocketAddr::from((Ipv4Addr::LOCALHOST, self.port));
        let stream = match timeout(Duration::from_millis(750), TcpStream::connect(address)).await {
            Ok(Ok(stream)) => stream,
            _ if body.is_none() => return Ok(None),
            _ => return Err(FAILED.into()),
        };
        check(stop)?;
        self.authenticate(&stream)?;
        // Hyper must use this exact stream. No redirect, proxy, second
        // connection, pool, HTTP/2 preface or retry.
        let (mut sender, driver) = http1::Builder::new()
            .max_buf_size(65536)
            .handshake(TokioIo::new(stream))
            .await
            .map_err(|_| FAILED)?;
        let mut auth = header::HeaderValue::from_str(&format!("Bearer {}", self.key.as_str()))
            .map_err(|_| FAILED)?;
        auth.set_sensitive(true);
        let builder = Request::builder()
            .header(header::HOST, address.to_string())
            .header(header::CONNECTION, "close")
            .header(header::AUTHORIZATION, auth);
        let req = match body {
            Some(value) => builder
                .method("POST")
                .uri("/v1/chat/completions")
                .header(header::CONTENT_TYPE, "application/json")
                .body(Full::new(Bytes::from(
                    serde_json::to_vec(value).map_err(|_| FAILED)?,
                ))),
            None => builder
                .method("GET")
                .uri("/health")
                .body(Full::new(Bytes::new())),
        }
        .map_err(|_| FAILED)?;
        self.alive()?;
        check(stop)?;
        let _driver = tokio::spawn(driver);
        let res = sender.send_request(req).await.map_err(|_| FAILED)?;
        if res.status() != hyper::StatusCode::OK {
            if body.is_none() {
                return Ok(None);
            }
            return Err(format!(
                "Local model returned HTTP {}.",
                res.status().as_u16()
            ));
        }
        let mut data = Zeroizing::new(Vec::new());
        if body.is_none() {
            return Ok(Some(data));
        }
        if res
            .headers()
            .get(header::CONTENT_LENGTH)
            .and_then(|n| n.to_str().ok())
            .and_then(|n| n.parse::<u64>().ok())
            .is_some_and(|len| len > LIMIT as u64)
        {
            return Err(LARGE.into());
        }
        let mut incoming = res.into_body();
        while let Some(frame) = incoming.frame().await {
            check(stop)?;
            let frame = frame.map_err(|_| FAILED)?;
            if let Some(chunk) = frame.data_ref() {
                if chunk.len() > LIMIT - data.len() {
                    return Err(LARGE.into());
                }
                data.extend_from_slice(chunk);
            }
        }
        Ok(Some(data))
    }
    pub(crate) fn ready(&self, stop: &AtomicBool) -> Result<bool> {
        self.call(None, Duration::from_secs(2), stop)
            .map(|v| v.is_some())
    }
    pub(crate) fn complete(
        &self,
        body: &Value,
        budget: Duration,
        stop: &AtomicBool,
    ) -> Result<Value> {
        let data = self.call(Some(body), budget, stop)?.ok_or(FAILED)?;
        serde_json::from_slice(&data).map_err(|_| "Invalid local model reply.".into())
    }
}
