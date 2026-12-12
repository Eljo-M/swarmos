// SPDX-License-Identifier: MIT
//! The sole launch path for the pinned Windows companion. This helper does
//! not own the app the user is inspecting or a retained editor/document.
use super::job::Job;
use crate::proof::Result;
use std::{
    fs::File,
    io::{self, Write},
    os::windows::{
        io::AsRawHandle,
        process::{ChildExt, CommandExt},
    },
    process::{Child, ChildStdin, ChildStdout, Command, ExitStatus, Stdio},
    sync::{
        atomic::{AtomicBool, Ordering},
        mpsc,
    },
    thread,
    time::Duration,
};
use windows_sys::Win32::System::Threading::{
    ResumeThread, WaitForSingleObject, CREATE_NO_WINDOW, CREATE_SUSPENDED,
};

pub(crate) struct Worker {
    job: Option<Job>,
    child: Child,
    _pin: File,
    started: bool,
}

impl Worker {
    pub(crate) fn spawn(
        cmd: &mut Command,
        workers: usize,
    ) -> Result<(Self, ChildStdin, ChildStdout)> {
        let (path, pin) = super::pinned_companion()?;
        if cmd.get_program() != path.as_os_str() {
            return Err("Unexpected Windows companion path.".into());
        }
        Self::suspend(cmd, workers, pin)
    }

    fn suspend(
        cmd: &mut Command,
        workers: usize,
        pin: File,
    ) -> Result<(Self, ChildStdin, ChildStdout)> {
        let job = Job::split(workers)?;
        let mut child = cmd
            .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()
            .map_err(|_| "Could not start the suspended Windows companion.")?;
        job.bind(&mut child)?;
        let mut worker = Self {
            job: Some(job),
            child,
            _pin: pin,
            started: false,
        };
        let stdin = worker
            .child
            .stdin
            .take()
            .ok_or("Missing Windows worker input.")?;
        let stdout = worker
            .child
            .stdout
            .take()
            .ok_or("Missing Windows worker output.")?;
        Ok((worker, stdin, stdout))
    }

    pub(crate) fn resume(&mut self, stop: &AtomicBool) -> Result<()> {
        if self.started {
            return Err("This Windows worker has already started.".into());
        }
        self.job
            .as_ref()
            .ok_or("Windows worker job closed.")?
            .verify(&self.child)?;
        if stop.load(Ordering::SeqCst) {
            return Err("Windows action cancelled before launch.".into());
        }
        // Only this child's primary thread, resumed exactly once. Never
        // decrement an unexpected suspend count a second time.
        self.started = true;
        if unsafe { ResumeThread(self.child.main_thread_handle().as_raw_handle()) } != 1 {
            return Err("Windows refused a single verified worker start.".into());
        }
        Ok(())
    }

    pub(crate) fn try_wait(&mut self) -> io::Result<Option<ExitStatus>> {
        self.child.try_wait()
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        // Release the last, non-inheritable job handle first, including on
        // IPC errors or unwinding. Bound the wait even if a driver stalls.
        drop(self.job.take());
        if unsafe { WaitForSingleObject(self.child.as_raw_handle(), 100) } != 0 {
            // A failed recheck may have found that kill-on-close itself
            // changed. Target the held child handle only, never a recycled PID.
            let _ = self.child.kill();
            unsafe {
                WaitForSingleObject(self.child.as_raw_handle(), 900);
            }
        }
    }
}

/// A panel request may exceed the pipe buffer. Never stall cancellation on
/// a synchronous write or join while the companion is being watched.
pub(crate) struct Transfer(mpsc::Receiver<bool>);
impl Transfer {
    pub(crate) fn begin(mut writer: ChildStdin, payload: String) -> Result<Self> {
        let (send, recv) = mpsc::sync_channel(1);
        thread::Builder::new()
            .spawn(move || {
                let sent = writer.write_all(payload.as_bytes()).is_ok();
                drop(writer);
                let _ = send.send(sent);
            })
            .map_err(|_| "Could not start the Windows input channel.")?;
        Ok(Self(recv))
    }
    pub(crate) fn verify(self) -> Result<()> {
        if self.0.recv_timeout(Duration::from_millis(500)) != Ok(true) {
            return Err("Windows worker input was interrupted.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests;
