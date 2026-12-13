//! Windows x64 injection: start Phoenix suspended, load the DLL, resume.

use std::mem::{size_of, zeroed};
use std::os::windows::ffi::OsStrExt;
use std::path::Path;
use std::ptr;

use windows_sys::Win32::Foundation::{CloseHandle, GetLastError, HANDLE};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, CreateProcessW, INFINITE, PROCESS_INFORMATION, ResumeThread, STARTUPINFOW,
    TerminateProcess, WaitForSingleObject,
};

use crate::error::{Error, Result};

use super::{LaunchOptions, LaunchReport};

struct OwnedHandle(HANDLE);

impl OwnedHandle {
    fn new(handle: HANDLE) -> Option<Self> {
        (!handle.is_null()).then_some(Self(handle))
    }

    fn raw(&self) -> HANDLE {
        self.0
    }
}

impl Drop for OwnedHandle {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}

/// Terminates the child if injection fails while it is still suspended.
struct SuspendedProcess {
    handle: OwnedHandle,
    resumed: bool,
}

impl SuspendedProcess {
    fn new(handle: OwnedHandle) -> Self {
        Self {
            handle,
            resumed: false,
        }
    }

    fn raw(&self) -> HANDLE {
        self.handle.raw()
    }

    fn resume(&mut self, thread: HANDLE) -> u32 {
        let previous = unsafe { ResumeThread(thread) };
        if previous != u32::MAX {
            self.resumed = true;
        }
        previous
    }
}

impl Drop for SuspendedProcess {
    fn drop(&mut self) {
        if !self.resumed {
            unsafe {
                TerminateProcess(self.handle.raw(), 1);
            }
        }
    }
}

pub fn launch(options: &LaunchOptions) -> Result<LaunchReport> {
    let loader = match &options.loader {
        Some(path) => path.clone(),
        None => super::default_loader_path()?,
    };
    if !loader.is_file() {
        return Err(Error::LoaderMissing(loader));
    }

    let exe_units = wide_path(&options.exe);
    let mut command_line = crate::command::command_line(options.exe.as_os_str(), &options.args);

    let mut startup: STARTUPINFOW = unsafe { zeroed() };
    startup.cb = size_of::<STARTUPINFOW>() as u32;
    let mut process_info: PROCESS_INFORMATION = unsafe { zeroed() };

    let created = unsafe {
        CreateProcessW(
            exe_units.as_ptr(),
            command_line.as_mut_ptr(),
            ptr::null(),
            ptr::null(),
            0,
            CREATE_SUSPENDED,
            ptr::null(),
            ptr::null(),
            &startup,
            &mut process_info,
        )
    };
    if created == 0 {
        return Err(Error::Start(last_error()));
    }

    let process_handle =
        OwnedHandle::new(process_info.hProcess).ok_or_else(|| Error::Start(last_error()))?;
    let mut process = SuspendedProcess::new(process_handle);
    // Kept alive until the child is resumed; dropping closes the thread handle.
    let thread_handle =
        OwnedHandle::new(process_info.hThread).ok_or_else(|| Error::Start(last_error()))?;

    // SAFETY: the handle of the process created above.
    unsafe { rustcord_hook::load_library(process.raw(), &loader) }.map_err(|e| match e {
        rustcord_hook::InjectError::Windows(code) => Error::Inject(code),
        rustcord_hook::InjectError::Rejected => Error::LoaderRejected,
    })?;

    if process.resume(thread_handle.raw()) == u32::MAX {
        return Err(Error::Start(last_error()));
    }
    if options.wait {
        unsafe {
            WaitForSingleObject(process.raw(), INFINITE);
        }
    }

    let launch_log = rustcord_shared::paths::launch_log();
    let build = options.build.as_deref().unwrap_or("unknown");
    let line = format!(
        "event=launch.ok pid={} build={build} exe={} loader={} waited={}",
        process_info.dwProcessId,
        options.exe.display(),
        loader.display(),
        options.wait,
    );
    let _ = rustcord_shared::log::append(&launch_log, &line);

    Ok(LaunchReport {
        pid: process_info.dwProcessId,
        exe: options.exe.clone(),
        loader,
        launch_log,
        waited: options.wait,
    })
}

fn wide_path(path: &Path) -> Vec<u16> {
    path.as_os_str().encode_wide().chain(Some(0)).collect()
}

fn last_error() -> u32 {
    unsafe { GetLastError() }
}
