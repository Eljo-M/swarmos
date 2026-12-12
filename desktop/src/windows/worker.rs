// SPDX-License-Identifier: MIT
//! Suspended Windows startup for the pinned companion, approved local MCP
//! tools and built-in inference. Never assign an existing user application.
use super::job::Job;
use crate::proof::Result;
use std::{
    fs::File,
    io::{self, Write},
    os::windows::{
        io::AsRawHandle,
        process::{ChildExt, CommandExt},
    },
    process::{Child, ChildStderr, ChildStdin, ChildStdout, Command, ExitStatus, Stdio},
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
    _pin: Option<File>,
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
        cmd.stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        let mut worker = Self::start_suspended(cmd, Job::split(workers)?)?;
        worker._pin = Some(pin);
        let stdin = worker.take_stdin()?;
        let stdout = worker.take_stdout()?;
        Ok((worker, stdin, stdout))
    }

    // Callers outside the companion retain their own validated executable
    // handles. They also choose all three standard handles explicitly.
    pub(crate) fn start_suspended(cmd: &mut Command, job: Job) -> Result<Self> {
        let mut child = cmd
            .creation_flags(CREATE_NO_WINDOW | CREATE_SUSPENDED)
            .spawn()
            .map_err(|_| "Could not start the suspended Windows worker.")?;
        job.bind(&mut child)?;
        Ok(Self {
            job: Some(job),
            child,
            _pin: None,
            started: false,
        })
    }

    pub(crate) fn take_stdin(&mut self) -> Result<ChildStdin> {
        self.child
            .stdin
            .take()
            .ok_or_else(|| "Missing Windows worker input.".into())
    }
    pub(crate) fn take_stdout(&mut self) -> Result<ChildStdout> {
        self.child
            .stdout
            .take()
            .ok_or_else(|| "Missing Windows worker output.".into())
    }
    pub(crate) fn take_stderr(&mut self) -> Result<ChildStderr> {
        self.child
            .stderr
            .take()
            .ok_or_else(|| "Missing Windows worker diagnostic pipe.".into())
    }
    #[cfg(test)]
    pub(crate) fn id(&self) -> u32 {
        self.child.id()
    }

    /// Duplicate the already held child handle for local IPC verification.
    /// Never reopen by a numeric PID that may have been recycled.
    pub(crate) fn process_handle(&self) -> Result<std::os::windows::io::OwnedHandle> {
        use std::os::windows::io::AsHandle;
        self.child.as_handle().try_clone_to_owned()
            .map_err(|_| "Cannot retain the model worker identity.".into())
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
    pub(crate) fn shutdown(&mut self) {
        // Stop all assigned processes first. Kill-on-close also applies if
        // the supervisor crashes before it reaches this shutdown path.
        let Some(job) = self.job.take() else { return };
        job.terminate_tree();
        drop(job);
        if unsafe { WaitForSingleObject(self.child.as_raw_handle(), 100) } != 0 {
            // A failed recheck may have found that kill-on-close itself
            // changed. Target the held child handle only, never a recycled PID.
            let _ = self.child.kill();
            unsafe {
                WaitForSingleObject(self.child.as_raw_handle(), 750);
            }
        }
    }
}

impl Drop for Worker {
    fn drop(&mut self) {
        self.shutdown();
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
