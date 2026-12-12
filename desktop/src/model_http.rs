// SPDX-License-Identifier: MIT
//! Single-use model HTTP transfers. The caller has already checked source,
//! audience and payload. Stop abandons our request, including stalled body
//! reads, and never delivers a late value to a subsequent turn. It cannot
//! retract a request or prevent independent remote work or charges.
use crate::proof::Result;
use reqwest::{Client, Request};
use std::{
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc, Arc,
    },
    time::Duration,
};
use zeroize::Zeroizing;

pub(crate) struct Reply {
    pub status: u16,
    pub data: Zeroizing<Vec<u8>>,
}
pub(crate) struct Limits {
    pub bytes: usize,
    pub failed: &'static str,
    pub oversize: &'static str,
    pub stopped: &'static str,
}
async fn receive(
    client: Client,
    request: Request,
    spec: Limits,
    cancelled: Arc<AtomicBool>,
) -> Result<Reply> {
    if cancelled.load(Ordering::SeqCst) {
        return Err(spec.stopped.into());
    }
    let mut response = client.execute(request).await.map_err(|_| spec.failed)?;
    let status = response.status().as_u16();
    let mut data = Zeroizing::new(Vec::new());
    // Never ingest raw HTTP error pages, including credential echoes.
    if status == 200 {
        if response
            .content_length()
            .is_some_and(|n| n > spec.bytes as u64)
        {
            return Err(spec.oversize.into());
        }
        while let Some(chunk) = response.chunk().await.map_err(|_| spec.failed)? {
            if cancelled.load(Ordering::SeqCst) {
                return Err(spec.stopped.into());
            }
            if chunk.len() > spec.bytes - data.len() {
                return Err(spec.oversize.into());
            }
            data.extend_from_slice(&chunk);
        }
    }
    Ok(Reply { status, data })
}

/// Called only on an existing blocking worker. The network future runs on
/// the shared asynchronous runtime and gets its own bounded return channel.
pub(crate) fn transfer(
    client: Client,
    request: Request,
    spec: Limits,
    stop: &AtomicBool,
) -> Result<Reply> {
    let stopped = spec.stopped;
    let failed = spec.failed;
    if stop.load(Ordering::SeqCst) {
        return Err(stopped.into());
    }
    let (tx, rx) = mpsc::sync_channel(1);
    let cancelled = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&cancelled);
    let task = tauri::async_runtime::spawn(async move {
        let result = receive(client, request, spec, flag).await;
        let _ = tx.send(result);
    });
    loop {
        let result = rx.recv_timeout(Duration::from_millis(25));
        if stop.load(Ordering::SeqCst) {
            cancelled.store(true, Ordering::SeqCst);
            task.abort();
            return Err(stopped.into());
        }
        match result {
            Ok(value) => return value,
            Err(mpsc::RecvTimeoutError::Timeout) => {}
            Err(_) => return Err(failed.into()),
        }
    }
}
