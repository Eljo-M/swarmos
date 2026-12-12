// SPDX-License-Identifier: MIT
//! Exclusive interactive Windows work within one OS session. Cooperative
//! arbitration across desktop processes, never a lock on the user's input.
use crate::proof::Result;
use std::{
    marker::PhantomData,
    rc::Rc,
    sync::atomic::{AtomicBool, Ordering},
};
use windows_sys::Win32::{
    Foundation::{
        CloseHandle, GetLastError, SetLastError, ERROR_ALREADY_EXISTS, ERROR_SUCCESS, HANDLE,
    },
    System::Threading::{CreateMutexW, ReleaseMutex},
};

const NAME: &str = r"Local\SwarmOS.NativeForeground.v1";
const DENIED: &str = "Windows could not reserve this interactive session. No action started.";
const BUSY: &str =
    "Another SwarmOS window has an interactive task. Finish it and review this action again.";

/// Keep this guard on the blocking operation's thread through the last
/// verification, including any joined work. Never pass it across an await.
#[must_use]
pub(crate) struct Lease {
    handle: HANDLE,
    _same_thread: PhantomData<Rc<()>>,
}
impl Drop for Lease {
    fn drop(&mut self) {
        // This type cannot be sent to another thread. Only its constructor
        // can acquire initial ownership. No inherited or duplicated handle.
        unsafe {
            ReleaseMutex(self.handle);
            CloseHandle(self.handle);
        }
    }
}

fn check(stop: &AtomicBool) -> Result<()> {
    if stop.load(Ordering::SeqCst) {
        Err("Interactive operation cancelled.".into())
    } else {
        Ok(())
    }
}

pub(crate) fn acquire(stop: &AtomicBool) -> Result<Lease> {
    reserve(NAME, stop)
}
fn reserve(name: &str, stop: &AtomicBool) -> Result<Lease> {
    check(stop)?;
    let wide: Vec<_> = name.encode_utf16().chain([0]).collect();
    // Only the atomic creator wins. A second call never waits, opens an
    // existing mutex as an owner, or recursively enters the same thread.
    // Null SECURITY_ATTRIBUTES selects the token default DACL and disables
    // handle inheritance. Never request the Global namespace.
    let (handle, error) = unsafe {
        SetLastError(ERROR_SUCCESS);
        let handle = CreateMutexW(std::ptr::null(), 1, wide.as_ptr());
        (handle, GetLastError())
    };
    if handle.is_null() {
        return Err(DENIED.into());
    }
    if error == ERROR_ALREADY_EXISTS {
        unsafe {
            CloseHandle(handle);
        }
        return Err(BUSY.into());
    }
    let lease = Lease {
        handle,
        _same_thread: PhantomData,
    };
    check(stop)?;
    Ok(lease)
}

/// Limit picker ownership to the modal dialog itself. Slow disk scans and
/// background validation start only after the guard leaves this scope.
pub(crate) fn pick<T>(stop: &AtomicBool, choose: impl FnOnce() -> Option<T>) -> Result<Option<T>> {
    let _focus = acquire(stop)?;
    let selected = choose();
    check(stop)?;
    Ok(selected)
}

#[cfg(test)]
mod tests;
