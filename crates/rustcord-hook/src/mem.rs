//! Raw memory: writing over code, and allocating executable memory near it.

use core::ffi::c_void;

use windows_sys::Win32::Foundation::GetLastError;
use windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache;
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READ, PAGE_EXECUTE_READWRITE, PAGE_PROTECTION_FLAGS,
    VirtualAlloc, VirtualProtect,
};
use windows_sys::Win32::System::Threading::GetCurrentProcess;

use crate::Error;

/// Allocation granularity on every x64 Windows.
const GRANULARITY: usize = 0x1_0000;
/// Stay a little inside ±2 GiB so `rel32` always reaches the whole block.
const REACH: usize = 0x7FF0_0000;

/// Overwrites code at `at`, restoring its protection and flushing the
/// instruction cache.
///
/// # Safety
/// `at..at + bytes.len()` must be mapped and nothing may execute it while the
/// write happens.
pub unsafe fn write_code(at: usize, bytes: &[u8]) -> Result<(), Error> {
    let mut old: PAGE_PROTECTION_FLAGS = 0;
    let ptr = at as *mut c_void;
    // SAFETY: the caller guarantees the range is mapped.
    unsafe {
        if VirtualProtect(ptr, bytes.len(), PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return Err(Error::Protect {
                at,
                code: GetLastError(),
            });
        }
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, bytes.len());
        let mut ignored: PAGE_PROTECTION_FLAGS = 0;
        VirtualProtect(ptr, bytes.len(), old, &mut ignored);
        FlushInstructionCache(GetCurrentProcess(), ptr, bytes.len());
    }
    Ok(())
}

/// Reads `len` bytes at `at`.
///
/// # Safety
/// The range must be mapped and readable.
pub unsafe fn read(at: usize, len: usize) -> Vec<u8> {
    // SAFETY: the caller guarantees the range is readable.
    unsafe { core::slice::from_raw_parts(at as *const u8, len).to_vec() }
}

/// Commits one read-write-execute block of `size` bytes within ±2 GiB of
/// `near`, searching outward one allocation granule at a time.
pub fn alloc_near(near: usize, size: usize) -> Result<usize, Error> {
    let base = near & !(GRANULARITY - 1);
    let lo = base.saturating_sub(REACH);
    let hi = base.saturating_add(REACH);
    let try_at = |addr: usize| {
        // SAFETY: asking for fresh memory at a hint has no preconditions.
        let p = unsafe {
            VirtualAlloc(
                addr as *const c_void,
                size,
                MEM_COMMIT | MEM_RESERVE,
                PAGE_EXECUTE_READWRITE,
            )
        };
        (!p.is_null()).then_some(p as usize)
    };
    let mut step = GRANULARITY;
    while base.checked_sub(step).is_some_and(|a| a >= lo) || base + step <= hi {
        if let Some(a) = base.checked_sub(step).filter(|&a| a >= lo && a != 0)
            && let Some(p) = try_at(a)
        {
            return Ok(p);
        }
        if base + step <= hi
            && let Some(p) = try_at(base + step)
        {
            return Ok(p);
        }
        step += GRANULARITY;
    }
    Err(Error::NoNearMemory(near))
}

/// Drops write access from a finished block.
pub fn seal(at: usize, size: usize) {
    let mut old: PAGE_PROTECTION_FLAGS = 0;
    // SAFETY: `at` came from `alloc_near` with this size.
    unsafe {
        VirtualProtect(at as *const c_void, size, PAGE_EXECUTE_READ, &mut old);
        FlushInstructionCache(GetCurrentProcess(), at as *const c_void, size);
    }
}
