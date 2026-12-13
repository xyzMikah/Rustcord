//! Checks before reading Phoenix's memory.

use core::ffi::c_void;

/// Whether `len` bytes at `ptr` are committed and readable.
pub fn readable(ptr: usize, len: usize) -> bool {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
    };
    if ptr == 0 || len == 0 {
        return false;
    }
    let end = ptr.saturating_add(len);
    let mut at = ptr;
    while at < end {
        let mut info = unsafe { core::mem::zeroed::<MEMORY_BASIC_INFORMATION>() };
        // SAFETY: a valid out pointer and its size.
        let asked = unsafe {
            VirtualQuery(
                at as *const c_void,
                &mut info,
                core::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if asked == 0
            || info.State != MEM_COMMIT
            || info.Protect & (PAGE_NOACCESS | PAGE_GUARD) != 0
        {
            return false;
        }
        let next = info.BaseAddress as usize + info.RegionSize;
        if next <= at {
            return false;
        }
        at = next;
    }
    true
}
