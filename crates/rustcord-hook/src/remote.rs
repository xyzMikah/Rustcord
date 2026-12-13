//! Loading a DLL into another x64 process with a remote `LoadLibraryW` thread.

use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE, WAIT_OBJECT_0};
use windows_sys::Win32::System::Diagnostics::Debug::WriteProcessMemory;
use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows_sys::Win32::System::Memory::{
    MEM_COMMIT, MEM_RELEASE, MEM_RESERVE, PAGE_READWRITE, VirtualAllocEx, VirtualFreeEx,
};
use windows_sys::Win32::System::Threading::{
    CreateRemoteThread, GetExitCodeThread, INFINITE, LPTHREAD_START_ROUTINE, WaitForSingleObject,
};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InjectError {
    /// A Win32 call failed with this code.
    Windows(u32),
    /// `LoadLibraryW` returned null in the target.
    Rejected,
}

fn last() -> InjectError {
    // SAFETY: no preconditions.
    InjectError::Windows(unsafe { GetLastError() })
}

/// Loads `dll` into `process` and waits for its `DllMain` to return.
///
/// # Safety
/// `process` must be a live process handle with rights to allocate, write and
/// create threads.
pub unsafe fn load_library(process: HANDLE, dll: &Path) -> Result<(), InjectError> {
    let units: Vec<u16> = dll.as_os_str().encode_wide().chain(Some(0)).collect();
    let bytes = units.len() * size_of::<u16>();

    // SAFETY: the caller's handle; the allocation is freed below.
    let remote = unsafe {
        VirtualAllocEx(
            process,
            ptr::null(),
            bytes,
            MEM_COMMIT | MEM_RESERVE,
            PAGE_READWRITE,
        )
    };
    if remote.is_null() {
        return Err(last());
    }
    // SAFETY: `remote` holds `bytes` bytes.
    let result = unsafe { run(process, remote, &units, bytes) };
    // SAFETY: allocated above, and the loading thread has finished.
    unsafe { VirtualFreeEx(process, remote, 0, MEM_RELEASE) };
    result
}

/// # Safety
/// `remote` must be `bytes` writable bytes in `process`.
unsafe fn run(
    process: HANDLE,
    remote: *mut core::ffi::c_void,
    units: &[u16],
    bytes: usize,
) -> Result<(), InjectError> {
    // SAFETY: `LoadLibraryW` has the thread routine's ABI and kernel32 is at
    // the same address in every process.
    unsafe {
        if WriteProcessMemory(
            process,
            remote,
            units.as_ptr().cast(),
            bytes,
            ptr::null_mut(),
        ) == 0
        {
            return Err(last());
        }
        let name: Vec<u16> = "kernel32.dll\0".encode_utf16().collect();
        let kernel32 = GetModuleHandleW(name.as_ptr());
        if kernel32.is_null() {
            return Err(last());
        }
        let Some(load) = GetProcAddress(kernel32, c"LoadLibraryW".as_ptr().cast()) else {
            return Err(last());
        };
        let start: LPTHREAD_START_ROUTINE = core::mem::transmute(load);
        let thread = CreateRemoteThread(
            process,
            ptr::null(),
            0,
            start,
            remote.cast_const(),
            0,
            ptr::null_mut(),
        );
        if thread.is_null() {
            return Err(last());
        }
        let mut code = 0;
        let ran = WaitForSingleObject(thread, INFINITE) == WAIT_OBJECT_0
            && GetExitCodeThread(thread, &mut code) != 0;
        let error = last();
        CloseHandle(thread);
        match (ran, code) {
            (false, _) => Err(error),
            (true, 0) => Err(InjectError::Rejected),
            (true, _) => Ok(()),
        }
    }
}
