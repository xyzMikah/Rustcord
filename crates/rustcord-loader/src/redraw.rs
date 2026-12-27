//! Asks GPUI to redraw Phoenix's windows.
//!
//! A click on a Rustcord row changes only Rustcord's state, which GPUI does
//! not watch, so nothing would redraw. GPUI's window procedure redraws on
//! `WM_GPUI_FORCE_UPDATE_WINDOW` when `wParam` carries the window's own
//! validation value, read from its state at the cached offset.

use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};

static VALIDATION: AtomicUsize = AtomicUsize::new(0);
/// `WM_GPUI_FORCE_UPDATE_WINDOW`, whose number changes between builds.
static MESSAGE: AtomicU32 = AtomicU32::new(0);

pub fn init(validation_offset: u32, message: u32) {
    VALIDATION.store(validation_offset as usize, Ordering::Relaxed);
    MESSAGE.store(message, Ordering::Relaxed);
}

#[cfg(windows)]
pub fn all_windows() {
    use windows_sys::Win32::UI::WindowsAndMessaging::EnumWindows;
    if VALIDATION.load(Ordering::Relaxed) == 0 {
        return;
    }
    // SAFETY: the callback only reads window properties and posts messages.
    unsafe { EnumWindows(Some(each), 0) };
}

#[cfg(not(windows))]
pub fn all_windows() {}

#[cfg(windows)]
unsafe extern "system" fn each(hwnd: windows_sys::Win32::Foundation::HWND, _: isize) -> i32 {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWLP_USERDATA, GetClassNameW, GetWindowLongPtrW, GetWindowThreadProcessId, IsWindowVisible,
        PostMessageW,
    };
    /// "Zed::Window" as UTF-16, so the per-frame check allocates nothing.
    const CLASS: [u16; 11] = [
        0x5a, 0x65, 0x64, 0x3a, 0x3a, 0x57, 0x69, 0x6e, 0x64, 0x6f, 0x77,
    ];

    // SAFETY: plain Win32 queries on a handle EnumWindows gave us. The user
    // data of a `Zed::Window` points at GPUI's `Rc` of the window state; the
    // window procedure reads the validation value the same way.
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != GetCurrentProcessId() || IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut name = [0u16; 32];
        let n = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32);
        if n as usize != CLASS.len() || name[..CLASS.len()] != CLASS[..] {
            return 1;
        }
        let user = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *const usize;
        if user.is_null() {
            return 1;
        }
        let rc = *user;
        if rc == 0 || rc == usize::MAX {
            return 1;
        }
        let value = *((rc + VALIDATION.load(Ordering::Relaxed)) as *const usize);
        PostMessageW(hwnd, MESSAGE.load(Ordering::Relaxed), value, 0);
    }
    1
}
