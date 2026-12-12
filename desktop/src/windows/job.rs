// SPDX-License-Identifier: MIT
//! Keep the Windows helper bounded and close it with its owner. Resource
//! controls alone do not isolate an application from other local processes.
use crate::proof::Result;
use std::{os::windows::io::AsRawHandle, process::Child};
use windows_sys::Win32::{
    Foundation::{CloseHandle, HANDLE},
    System::{JobObjects::*, Threading::WaitForSingleObject},
};

const FLAGS: u32 = JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE | JOB_OBJECT_LIMIT_JOB_MEMORY;
const MEMORY: usize = 512 * 1024 * 1024;
const CPU_FLAGS: u32 = JOB_OBJECT_CPU_RATE_CONTROL_ENABLE | JOB_OBJECT_CPU_RATE_CONTROL_HARD_CAP;

pub(crate) struct Job {
    handle: HANDLE,
    rate: u32,
    memory: usize,
}
impl Drop for Job {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.handle);
        }
    }
}
impl Job {
    fn set<T>(&self, kind: JOBOBJECTINFOCLASS, value: &T) -> Result<()> {
        if unsafe {
            SetInformationJobObject(
                self.handle,
                kind,
                (value as *const T).cast(),
                std::mem::size_of_val(value) as u32,
            )
        } == 0
        {
            let limit = if kind == JobObjectCpuRateControlInformation {
                "CPU hard cap"
            } else {
                "memory and lifetime limits"
            };
            let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            return Err(format!(
                "Windows refused the worker {limit} (error {code})."
            ));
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
        // Windows expresses a child job's rate relative to a capped parent.
        let cpus = std::thread::available_parallelism().map_or(1, |n| n.get() as u32);
        let rate = (10_000 / cpus).clamp(2500, 6000) / workers as u32;
        Self::bounded(rate, MEMORY)
    }

    pub(crate) fn probe() -> Result<Self> {
        Self::bounded(5000, 1024 * 1024 * 1024)
    }

    /// Host commit only. Model weights can be mapped, and the runtime also
    /// needs scratch, KV cache, staging and driver allocations.
    pub(crate) fn model(bytes: u64, dual: bool, gpu: bool, percent: u8) -> Result<Self> {
        if bytes == 0 || !(10..=90).contains(&percent) || percent % 5 != 0 {
            return Err("Invalid local model resource budget.".into());
        }
        const MIB: u64 = 1024 * 1024;
        let weights = bytes.div_ceil(MIB);
        let overhead = 2048 + if dual { 1024 } else { 0 } + if gpu { 1024 } else { 0 };
        let memory = weights
            .checked_add((weights / 2).max(overhead))
            .and_then(|mib| mib.checked_mul(MIB))
            .and_then(|cap| usize::try_from(cap).ok())
            .ok_or("Unsupported local model size.")?;
        Self::bounded(u32::from(percent) * 100, memory)
    }

    fn bounded(rate: u32, memory: usize) -> Result<Self> {
        let raw = unsafe { CreateJobObjectW(std::ptr::null(), std::ptr::null()) };
        if raw.is_null() {
            return Err("Could not create a Windows job.".into());
        }
        let job = Job {
            handle: raw,
            rate,
            memory,
        };
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        limits.BasicLimitInformation.LimitFlags = FLAGS;
        limits.JobMemoryLimit = memory;
        job.set(JobObjectExtendedLimitInformation, &limits)?;
        let cpu = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
            ControlFlags: CPU_FLAGS,
            Anonymous: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0 { CpuRate: rate },
        };
        job.set(JobObjectCpuRateControlInformation, &cpu)?;
        Ok(job)
    }
    pub(crate) fn bind(&self, child: &mut Child) -> Result<()> {
        // Do not break away from an inherited job or retry without limits.
        let result = if unsafe { AssignProcessToJobObject(self.handle, child.as_raw_handle()) } == 0
        {
            let code = std::io::Error::last_os_error().raw_os_error().unwrap_or(0);
            Err(format!("Windows denied worker job assignment (error {code}). Check parent job restrictions."))
        } else {
            self.verify(child)
        };
        if result.is_err() {
            let _ = child.kill();
            unsafe {
                WaitForSingleObject(child.as_raw_handle(), 1000);
            }
        }
        result
    }
    pub(super) fn verify(&self, child: &Child) -> Result<()> {
        let mut member = 0;
        if unsafe { IsProcessInJob(child.as_raw_handle(), self.handle, &mut member) } == 0
            || member == 0
        {
            return Err("Windows could not confirm membership in the worker job.".into());
        }
        self.verify_limits()
    }

    fn verify_limits(&self) -> Result<()> {
        let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
        let mut cpu = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION::default();
        let mut length = 0;
        let size = std::mem::size_of_val(&limits) as u32;
        // Each query targets this exact job, even under nested job policies.
        if unsafe {
            QueryInformationJobObject(
                self.handle,
                JobObjectExtendedLimitInformation,
                std::ptr::from_mut(&mut limits).cast(),
                size,
                &mut length,
            )
        } == 0
            || length != size
            || limits.BasicLimitInformation.LimitFlags != FLAGS
            || limits.JobMemoryLimit != self.memory
        {
            return Err("Windows did not confirm the worker memory cap and kill-on-close.".into());
        }
        let size = std::mem::size_of_val(&cpu) as u32;
        if unsafe {
            QueryInformationJobObject(
                self.handle,
                JobObjectCpuRateControlInformation,
                std::ptr::from_mut(&mut cpu).cast(),
                size,
                &mut length,
            )
        } == 0
            || length != size
            || cpu.ControlFlags != CPU_FLAGS
            || unsafe { cpu.Anonymous.CpuRate } != self.rate
        {
            return Err("Windows did not confirm the worker CPU hard cap.".into());
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn model_and_probe_budgets_are_separate_from_tools() {
        let tool = Job::new().unwrap();
        let probe = Job::probe().unwrap();
        let small = Job::model(491400032, false, false, 60).unwrap();
        let dual = Job::model(491400032, true, false, 10).unwrap();
        let gpu = Job::model(2740937888, true, true, 90).unwrap();
        assert_eq!(tool.memory, 512 * 1024 * 1024);
        assert_eq!(probe.memory, 1024 * 1024 * 1024);
        assert_eq!((small.rate, dual.rate, gpu.rate), (6000, 1000, 9000));
        assert_eq!(small.memory, (469 + 2048) * 1024 * 1024);
        assert!(small.memory < dual.memory && dual.memory < gpu.memory);
        for job in [tool, probe, small, dual, gpu] {
            job.verify_limits().unwrap();
        }
        for invalid in [0, 9, 11, 91, 100, 255] {
            assert!(Job::model(491400032, false, false, invalid).is_err());
        }
        assert!(Job::model(0, false, false, 60).is_err());
        assert!(Job::model(u64::MAX, false, false, 60).is_err());
    }

    #[test]
    fn changed_memory_or_lifetime_policy_is_refused() {
        // Modify only empty, unnamed fixture jobs. No process is ever bound.
        for (flags, memory) in [(FLAGS, MEMORY / 2), (JOB_OBJECT_LIMIT_JOB_MEMORY, MEMORY)] {
            let job = Job::new().unwrap();
            let mut limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION::default();
            limits.BasicLimitInformation.LimitFlags = flags;
            limits.JobMemoryLimit = memory;
            job.set(JobObjectExtendedLimitInformation, &limits).unwrap();
            assert!(job.verify_limits().unwrap_err().contains("memory"));
        }
    }

    #[test]
    fn changed_cpu_budget_is_refused() {
        let job = Job::split(4).unwrap();
        assert!((625..=1500).contains(&job.rate));
        let cpu = JOBOBJECT_CPU_RATE_CONTROL_INFORMATION {
            ControlFlags: CPU_FLAGS,
            Anonymous: JOBOBJECT_CPU_RATE_CONTROL_INFORMATION_0 {
                CpuRate: job.rate + 1,
            },
        };
        job.set(JobObjectCpuRateControlInformation, &cpu).unwrap();
        assert!(job.verify_limits().unwrap_err().contains("CPU"));
    }
}
