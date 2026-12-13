//! What the Rustcord page's window switches do, by putting a window
//! procedure in front of Phoenix's main window's:
//!
//! - "Disable minimum window size": the window shrinks as far as Windows lets
//!   any window.
//! - "Register Ctrl+Q": Ctrl+Q closes Discord as Alt+F4 does.
//! - "Enable the system's title bar": Windows draws its own frame and title
//!   bar around Discord's.
//!
//! Each reads its switch on every message, so it applies as it is switched.

use core::sync::atomic::{AtomicIsize, Ordering::Relaxed};

use rustcord_shared::log;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, WPARAM};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_CONTROL, VK_MENU, VK_SHIFT};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

use crate::toggles;

/// Phoenix's own window procedure for its main window.
static ORIGINAL: AtomicIsize = AtomicIsize::new(0);
/// The main window, once found.
static WINDOW: AtomicIsize = AtomicIsize::new(0);

/// Waits for Phoenix's main window on a thread of its own, then puts
/// Rustcord's procedure in front of it.
pub fn start() {
    let _ = std::thread::Builder::new()
        .name("rustcord-window".into())
        .spawn(|| {
            for _ in 0..600 {
                std::thread::sleep(std::time::Duration::from_millis(500));
                let window = crate::backdrop::find_target();
                if !window.is_null() {
                    // Give Phoenix a moment to finish setting the window up.
                    std::thread::sleep(std::time::Duration::from_millis(500));
                    attach(window);
                    return;
                }
            }
        });
}

fn attach(window: HWND) {
    // SAFETY: a window of this process; the old procedure is kept and called.
    let old =
        unsafe { wm::SetWindowLongPtrW(window, wm::GWLP_WNDPROC, procedure as *const () as isize) };
    if old == 0 {
        log::append_loader("event=window.attach_failed");
        return;
    }
    ORIGINAL.store(old, Relaxed);
    WINDOW.store(window as isize, Relaxed);
    log::append_loader("event=window.attached");
    if toggles::get("rc.nativeTitleBar") {
        refresh_frame();
    }
}

/// Lays the window's frame out again, after the title bar switch changes.
pub fn refresh_frame() {
    let window = WINDOW.load(Relaxed) as HWND;
    if window.is_null() {
        return;
    }
    // SAFETY: plain placement of a window of this process.
    unsafe {
        wm::SetWindowPos(
            window,
            core::ptr::null_mut(),
            0,
            0,
            0,
            0,
            wm::SWP_FRAMECHANGED
                | wm::SWP_NOMOVE
                | wm::SWP_NOSIZE
                | wm::SWP_NOZORDER
                | wm::SWP_NOACTIVATE,
        );
    }
}

fn down(key: u16) -> bool {
    // SAFETY: a plain query.
    unsafe { GetKeyState(i32::from(key)) < 0 }
}

unsafe extern "system" fn procedure(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    let original = ORIGINAL.load(Relaxed);
    // SAFETY: `original` is the procedure `SetWindowLongPtrW` returned.
    let pass = || unsafe {
        let original: wm::WNDPROC = core::mem::transmute::<isize, wm::WNDPROC>(original);
        wm::CallWindowProcW(original, window, message, wparam, lparam)
    };
    match message {
        wm::WM_GETMINMAXINFO => {
            let result = pass();
            if toggles::get("rc.disableMinSize") && lparam != 0 {
                // SAFETY: Windows hands a MINMAXINFO with this message.
                unsafe {
                    let info = &mut *(lparam as *mut wm::MINMAXINFO);
                    info.ptMinTrackSize.x = 1;
                    info.ptMinTrackSize.y = 1;
                }
            }
            result
        }
        wm::WM_KEYDOWN
            if wparam == usize::from(b'Q')
                && down(VK_CONTROL)
                && !down(VK_SHIFT)
                && !down(VK_MENU)
                && toggles::get("rc.winCtrlQ") =>
        {
            // SAFETY: posts to this very window.
            unsafe { wm::PostMessageW(window, wm::WM_SYSCOMMAND, wm::SC_CLOSE as usize, 0) };
            0
        }
        // Phoenix draws into the whole window and so has no frame; Windows'
        // own layout gives it back.
        wm::WM_NCCALCSIZE if toggles::get("rc.nativeTitleBar") => {
            // SAFETY: Windows' default handling of this very message.
            unsafe { wm::DefWindowProcW(window, message, wparam, lparam) }
        }
        // Windows' frame answers for itself; inside it, Phoenix decides.
        wm::WM_NCHITTEST if toggles::get("rc.nativeTitleBar") => {
            // SAFETY: Windows' default handling of this very message.
            let hit = unsafe { wm::DefWindowProcW(window, message, wparam, lparam) };
            if hit == wm::HTCLIENT as LRESULT {
                pass()
            } else {
                hit
            }
        }
        _ => pass(),
    }
}
