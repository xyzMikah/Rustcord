//! Carries Rustcord into every Phoenix process this one starts.
//!
//! In Discord's launcher that is the normal start; in Phoenix it is a restart
//! (after an update, or "relaunch"). The host's `CreateProcessW` import is
//! redirected: a child that turns out to be a Phoenix `Discord.exe` is created
//! suspended, gets this DLL, and is resumed.

use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::sync::atomic::{AtomicUsize, Ordering};

use rustcord_shared::{log, version::PhoenixVersion};
use windows_sys::Win32::Foundation::HANDLE;
use windows_sys::Win32::Security::SECURITY_ATTRIBUTES;
use windows_sys::Win32::System::LibraryLoader::{GetModuleFileNameW, GetModuleHandleW};
use windows_sys::Win32::System::Threading::{
    CREATE_SUSPENDED, PROCESS_CREATION_FLAGS, PROCESS_INFORMATION, QueryFullProcessImageNameW,
    ResumeThread, STARTUPINFOW,
};

type CreateProcess = unsafe extern "system" fn(
    *const u16,
    *mut u16,
    *const SECURITY_ATTRIBUTES,
    *const SECURITY_ATTRIBUTES,
    i32,
    PROCESS_CREATION_FLAGS,
    *const core::ffi::c_void,
    *const u16,
    *const STARTUPINFOW,
    *mut PROCESS_INFORMATION,
) -> i32;

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);
static SELF: OnceLock<PathBuf> = OnceLock::new();

pub fn install(module: usize) {
    let mut buffer = [0u16; 1024];
    // SAFETY: `module` is this DLL's handle from `DllMain`.
    let len = unsafe { GetModuleFileNameW(module as _, buffer.as_mut_ptr(), buffer.len() as u32) };
    if len == 0 || len as usize == buffer.len() {
        return;
    }
    let _ = SELF.set(OsString::from_wide(&buffer[..len as usize]).into());
    // SAFETY: a null name asks for the process's own executable.
    let exe = unsafe { GetModuleHandleW(core::ptr::null()) } as usize;
    // SAFETY: `exe` is the mapped host image and `hook` has the import's ABI.
    // No host thread runs yet, so `ORIGINAL` is stored before the first call.
    let previous =
        unsafe { rustcord_hook::replace_import(exe, "CreateProcessW", hook as *const () as usize) };
    match previous {
        Some(address) => ORIGINAL.store(address, Ordering::Release),
        None => log::append_loader("event=spawn.skip reason=no_import"),
    }
}

/// Whether `image` is a Phoenix build's `Discord.exe`.
fn is_phoenix(image: &Path) -> bool {
    let named = image
        .file_name()
        .is_some_and(|n| n.eq_ignore_ascii_case("Discord.exe"));
    named
        && image
            .parent()
            .and_then(Path::file_name)
            .and_then(|n| PhoenixVersion::parse_dir_name(&n.to_string_lossy()))
            .is_some()
}

/// Whether a wide, NUL-terminated string mentions `discord.exe`.
///
/// # Safety
/// `text` must be null or NUL-terminated.
unsafe fn mentions_discord(text: *const u16) -> bool {
    if text.is_null() {
        return false;
    }
    let mut len = 0;
    // SAFETY: forwarded; the scan stops at the terminator.
    while unsafe { *text.add(len) } != 0 {
        len += 1;
    }
    // SAFETY: `len` units were just read.
    let units = unsafe { core::slice::from_raw_parts(text, len) };
    String::from_utf16_lossy(units)
        .to_ascii_lowercase()
        .contains("discord.exe")
}

fn image_of(process: HANDLE) -> Option<PathBuf> {
    let mut buffer = [0u16; 1024];
    let mut len = buffer.len() as u32;
    // SAFETY: a handle we were just given, and a buffer of `len` units.
    let ok = unsafe { QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut len) };
    (ok != 0).then(|| OsString::from_wide(&buffer[..len as usize]).into())
}

#[allow(clippy::too_many_arguments, reason = "CreateProcessW's signature")]
unsafe extern "system" fn hook(
    application: *const u16,
    command_line: *mut u16,
    process_attributes: *const SECURITY_ATTRIBUTES,
    thread_attributes: *const SECURITY_ATTRIBUTES,
    inherit: i32,
    flags: PROCESS_CREATION_FLAGS,
    environment: *const core::ffi::c_void,
    directory: *const u16,
    startup: *const STARTUPINFOW,
    information: *mut PROCESS_INFORMATION,
) -> i32 {
    // SAFETY: set in `install` before the host runs; it is CreateProcessW.
    let original: CreateProcess = unsafe { core::mem::transmute(ORIGINAL.load(Ordering::Acquire)) };
    // SAFETY: the caller passes CreateProcessW's strings.
    let candidate = unsafe { mentions_discord(application) || mentions_discord(command_line) };
    let used = if candidate {
        flags | CREATE_SUSPENDED
    } else {
        flags
    };
    // SAFETY: the caller's arguments, with at most one flag added.
    let created = unsafe {
        original(
            application,
            command_line,
            process_attributes,
            thread_attributes,
            inherit,
            used,
            environment,
            directory,
            startup,
            information,
        )
    };
    if created == 0 || !candidate {
        return created;
    }
    // SAFETY: CreateProcessW succeeded, so `information` is filled in.
    let info = unsafe { *information };
    if let (Some(image), Some(dll)) = (image_of(info.hProcess), SELF.get())
        && is_phoenix(&image)
    {
        // SAFETY: the new process's handle, with full access.
        match unsafe { rustcord_hook::load_library(info.hProcess, dll) } {
            Ok(()) => log::append_loader(&format!("event=spawn.ok pid={}", info.dwProcessId)),
            Err(e) => log::append_loader(&format!(
                "event=spawn.fail pid={} error={e:?}",
                info.dwProcessId
            )),
        }
    }
    if flags & CREATE_SUSPENDED == 0 {
        // SAFETY: the new process's main thread, suspended by us.
        unsafe { ResumeThread(info.hThread) };
    }
    created
}
