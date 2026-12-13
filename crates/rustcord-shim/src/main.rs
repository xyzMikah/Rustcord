//! Stands in for `%LOCALAPPDATA%\Discord\Discord.exe`, the launcher that
//! shortcuts, the startup entry and `discord://` links run.
//!
//! It runs Discord's own launcher (renamed beside it) with the same arguments
//! and injects the Rustcord loader into it; the loader carries itself into the
//! Phoenix process that launcher starts. If anything Rustcord-side fails,
//! Discord still starts.

#![cfg_attr(windows, windows_subsystem = "windows")]

#[cfg(windows)]
fn main() -> std::process::ExitCode {
    windows::run()
}

#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
mod windows {
    use std::os::windows::ffi::OsStrExt;
    use std::path::Path;
    use std::process::ExitCode;

    use rustcord_launcher::watch::WATCH_ARG;
    use rustcord_shared::{log, paths};
    use windows_sys::Win32::Foundation::{CloseHandle, GetLastError};
    use windows_sys::Win32::System::Environment::GetCommandLineW;
    use windows_sys::Win32::System::Threading::{
        CREATE_SUSPENDED, CreateProcessW, GetExitCodeProcess, INFINITE, PROCESS_INFORMATION,
        ResumeThread, STARTUPINFOW, WaitForSingleObject,
    };

    pub fn run() -> ExitCode {
        // How `rustcord install` recognises this program.
        std::hint::black_box(rustcord_launcher::SHIM_MARKER);
        // Read by Discord's updater, which replaces a launcher it finds too old.
        std::hint::black_box(rustcord_launcher::LAUNCHER_CAPABILITY);

        if std::env::args_os().nth(1).is_some_and(|a| a == WATCH_ARG) {
            rustcord_launcher::watch::run();
            return ExitCode::SUCCESS;
        }

        let Some(root) = std::env::current_exe()
            .ok()
            .and_then(|exe| exe.parent().map(Path::to_owned))
        else {
            return ExitCode::FAILURE;
        };
        // Scan a new Phoenix build before it starts; cached builds are instant.
        match rustcord_launcher::find_in(&root) {
            Ok(install) => {
                if let Err(e) = rustcord_launcher::anchors::ensure(&install, false) {
                    log::append_launch(&format!("event=shim.scan_error error={e}"));
                }
            }
            Err(e) => log::append_launch(&format!("event=shim.no_phoenix error={e}")),
        }

        // Never the old Electron app: undo Discord's fallback to it.
        rustcord_launcher::fallback::keep_phoenix(&root);

        match start(&root.join(paths::ORIGINAL_LAUNCHER)) {
            Ok(code) => ExitCode::from(u8::try_from(code).unwrap_or(1)),
            Err(code) => {
                log::append_launch(&format!("event=shim.fail windows_error={code}"));
                ExitCode::FAILURE
            }
        }
    }

    /// Our own command line without the program name, leading space kept.
    fn arguments() -> Vec<u16> {
        // SAFETY: a NUL-terminated string owned by the process.
        let line = unsafe {
            let start = GetCommandLineW();
            let mut len = 0;
            while *start.add(len) != 0 {
                len += 1;
            }
            core::slice::from_raw_parts(start, len)
        };
        let quote = u16::from(b'"');
        // The program name is quoted, or runs to the first space or tab.
        let end = if line.first() == Some(&quote) {
            line[1..]
                .iter()
                .position(|&c| c == quote)
                .map_or(line.len(), |n| n + 2)
        } else {
            line.iter()
                .position(|&c| c == u16::from(b' ') || c == u16::from(b'\t'))
                .unwrap_or(line.len())
        };
        line[end..].to_vec()
    }

    /// Runs Discord's launcher with the loader and returns its exit code.
    fn start(original: &Path) -> Result<u32, u32> {
        let exe: Vec<u16> = original.as_os_str().encode_wide().chain(Some(0)).collect();
        let mut line: Vec<u16> = vec![u16::from(b'"')];
        line.extend(original.as_os_str().encode_wide());
        line.push(u16::from(b'"'));
        line.extend(arguments());
        line.push(0);

        // SAFETY: zero is a valid value for both structures.
        let mut startup: STARTUPINFOW = unsafe { core::mem::zeroed() };
        startup.cb = size_of::<STARTUPINFOW>() as u32;
        // SAFETY: as above.
        let mut info: PROCESS_INFORMATION = unsafe { core::mem::zeroed() };
        // SAFETY: NUL-terminated strings and valid out pointers.
        let created = unsafe {
            CreateProcessW(
                exe.as_ptr(),
                line.as_mut_ptr(),
                core::ptr::null(),
                core::ptr::null(),
                0,
                CREATE_SUSPENDED,
                core::ptr::null(),
                core::ptr::null(),
                &startup,
                &mut info,
            )
        };
        if created == 0 {
            // SAFETY: no preconditions.
            return Err(unsafe { GetLastError() });
        }

        let loader = paths::installed_dir().join(paths::LOADER_DLL);
        if loader.is_file() {
            // SAFETY: the handle of the process created above.
            if let Err(e) = unsafe { rustcord_hook::load_library(info.hProcess, &loader) } {
                log::append_launch(&format!("event=shim.inject_error error={e:?}"));
            }
        }

        let mut code = 0;
        // SAFETY: handles from CreateProcessW, closed once.
        unsafe {
            ResumeThread(info.hThread);
            WaitForSingleObject(info.hProcess, INFINITE);
            GetExitCodeProcess(info.hProcess, &mut code);
            CloseHandle(info.hThread);
            CloseHandle(info.hProcess);
        }
        Ok(code)
    }
}
