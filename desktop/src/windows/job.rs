// SPDX-License-Identifier: MIT
//! Keep the Windows helper bounded and close it with its owner. Resource
//! controls alone do not isolate an application from other local processes.
use crate::proof::Result;
use std::{os::windows::io::AsRawHandle, process::Child};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::JobObjects::*,
};

pub(crate) struct Job(HANDLE);
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
impl Job {
    fn set<T>(&self, kind: JOBOBJECTINFOCLASS, value: &T) -> Result<()> {
        if unsafe {
            SetInformationJobObject(
                self.0,
                kind,
                (value as *const T).cast(),
                std::mem::size_of_val(value) as u32,
            )
        } == 0
        {
            return Err("Windows refused the requested job limits.".into());
        }
        Ok(())
    }
    pub(crate) fn new() -> Result<Self> {
        Self::split(1)
    }
    /// Separate kill-on-close jobs, one combined CPU budget for a batch.
    pub(super) fn split(workers: usize) -> Result<Self> {
        if !(1..=4).contains(&workers) {
            return Err("Invalid Windows worker count.".into());
        }
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() {
            return Err("Could not create a Windows job.".into());
        }
        let job = Job(raw);
        let mut limits: JOBOBJECT_EXTENDED_LIMIT_INFORMATION = unsafe { std::mem::zeroed() };
        limits.BasicLimitInformation.LimitFlags =
            JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_JOB_MEMORY;
        limits.JobMemoryLimit = 512 * 1024 * 1024;
        job.set(JobObjectExtendedLimitInformation, &limits)?;
        // Keep capacity for the foreground application. One full core on
        // smaller systems where possible, bounded to 25–60% of host CPU.
        let cpus = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
        let rate = (10_000 / cpus).clamp(2500, 6000) / workers as u32;
        let cpu = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
            ControlFlags: JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP,
            Anonymous: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0 { CpuRate: rate },
        };
        job.set(JobObjectCpuRateControlInformation, &cpu)?;
        Ok(job)
    }
    pub(crate) fn bind(&self, child: &mut Child) -> Result<()> {
        if unsafe { AssignProcessToJobObject(self.0, child.as_raw_handle()) } == 0 {
            let _ = child.kill();
            let _ = child.wait();
            return Err("Could not bind Windows helper to its resource limits.".into());
        }
        Ok(())
    }
}
