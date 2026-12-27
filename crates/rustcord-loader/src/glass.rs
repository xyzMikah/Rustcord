//! A theme's glass: Phoenix's windows let the desktop show through where the
//! theme's backgrounds are see-through, blurred behind, as Vencord's window
//! transparency does for a theme like Endfield Glass.
//!
//! GPUI draws through DirectComposition with premultiplied alpha, so a
//! see-through colour is see-through to whatever is behind the window. The
//! blur is the window's accent policy, set the way GPUI's own "blurred"
//! window background sets it.

use std::ffi::c_void;
use std::sync::atomic::{AtomicU32, Ordering::Relaxed};

use windows_sys::Win32::Foundation::HWND;

use rustcord_shared::log;

/// What the windows were last given, `u32::MAX` before the first time:
/// `0` opaque, else the acrylic tint (`0xAABBGGRR`) with the top bit of the
/// state folded in.
static SET: AtomicU32 = AtomicU32::new(u32::MAX);

/// `ACCENT_DISABLED` and `ACCENT_ENABLE_ACRYLICBLURBEHIND`.
const OPAQUE: u32 = 0;
const ACRYLIC: u32 = 4;
/// `WCA_ACCENT_POLICY`.
const ACCENT_POLICY: u32 = 19;

#[repr(C)]
struct Accent {
    state: u32,
    flags: u32,
    /// `0xAABBGGRR`.
    gradient: u32,
    animation: u32,
}

#[repr(C)]
struct Attribute {
    attribute: u32,
    data: *mut c_void,
    size: usize,
}

type SetAttribute = unsafe extern "system" fn(HWND, *mut Attribute) -> i32;

/// The renderer's `je` to its white clear, and its six bytes as Phoenix
/// has them.
static CLEAR_AT: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);
static CLEAR_BYTES: std::sync::Mutex<[u8; 6]> = std::sync::Mutex::new([0; 6]);
/// A six-byte `nop`: the renderer clears to transparent instead.
const NOP6: [u8; 6] = [0x66, 0x0F, 0x1F, 0x44, 0x00, 0x00];

/// Notes where the renderer picks its white clear, if it is as expected:
/// `0F 84 rel32`.
pub fn install(base: usize, anchors: &rustcord_shared::anchors::Anchors) {
    let Some(rva) = anchors.window.clear_white else {
        crate::health::off("See-through themes", "not found in this Discord version: white clear");
        return;
    };
    let at = base + rva as usize;
    if !crate::mem::readable(at, 6) {
        return;
    }
    // SAFETY: readable, checked just now; code in the image.
    let bytes = unsafe { core::ptr::read_unaligned(at as *const [u8; 6]) };
    if bytes[..2] != [0x0F, 0x84] {
        log::append_loader("event=glass.clear_skip reason=bytes");
        return;
    }
    if let Ok(mut b) = CLEAR_BYTES.lock() {
        *b = bytes;
    }
    CLEAR_AT.store(at, Relaxed);
}

/// Has the renderer clear each frame to transparent (`true`) or, as
/// Phoenix does, to white. On the UI thread, which runs that code, so it is
/// never mid-way through it.
fn clear_transparent(on: bool) {
    let at = CLEAR_AT.load(Relaxed);
    let Ok(original) = CLEAR_BYTES.lock() else {
        return;
    };
    if at == 0 {
        return;
    }
    let bytes = if on { NOP6 } else { *original };
    use windows_sys::Win32::System::Memory::{PAGE_EXECUTE_READWRITE, VirtualProtect};
    // SAFETY: the six bytes of one instruction, checked at install; the
    // page's protection is restored after.
    unsafe {
        let mut old = 0;
        if VirtualProtect(at as *const c_void, 6, PAGE_EXECUTE_READWRITE, &mut old) == 0 {
            return;
        }
        core::ptr::copy_nonoverlapping(bytes.as_ptr(), at as *mut u8, 6);
        VirtualProtect(at as *const c_void, 6, old, &mut old);
        windows_sys::Win32::System::Diagnostics::Debug::FlushInstructionCache(
            windows_sys::Win32::System::Threading::GetCurrentProcess(),
            at as *const c_void,
            6,
        );
    }
    log::append_loader(&format!("event=glass.clear transparent={on}"));
}

/// Blurs behind every Phoenix window, tinted `tint` (`0xRRGGBBAA`), or
/// with `None` makes them opaque again. Cheap when nothing changed.
pub fn set(tint: Option<u32>) {
    let key = match tint {
        // The tint as `0xAABBGGRR`; never `0`, which means opaque here.
        Some(rgba) => rgba.swap_bytes() | 0x0100_0000,
        None => 0,
    };
    if SET.swap(key, Relaxed) == key {
        return;
    }
    clear_transparent(key != 0);
    let Some(apply) = set_attribute() else {
        log::append_loader("event=glass.skip reason=no_api");
        return;
    };
    let mut windows = Vec::new();
    // SAFETY: the callback only pushes handles into the Vec it is given.
    unsafe {
        windows_sys::Win32::UI::WindowsAndMessaging::EnumWindows(
            Some(each),
            core::ptr::from_mut(&mut windows) as isize,
        );
    }
    for &hwnd in &windows {
        let mut accent = Accent {
            state: if key == 0 { OPAQUE } else { ACRYLIC },
            flags: 0,
            gradient: key,
            animation: 0,
        };
        let mut attribute = Attribute {
            attribute: ACCENT_POLICY,
            data: core::ptr::from_mut(&mut accent).cast(),
            size: size_of::<Accent>(),
        };
        // SAFETY: a window of this process and a filled-in accent policy.
        let ok = unsafe { apply(hwnd, &mut attribute) };
        // SAFETY: a plain query.
        let style = unsafe {
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongPtrW(
                hwnd,
                windows_sys::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE,
            )
        };
        log::append_loader(&format!(
            "event=glass.set on={} ok={ok} exstyle={style:#x} no_redirection={}",
            key != 0,
            style & 0x0020_0000 != 0
        ));
    }
}

fn set_attribute() -> Option<SetAttribute> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    let user32: Vec<u16> = "user32.dll\0".encode_utf16().collect();
    // SAFETY: user32 is loaded in every GUI process; the export, present
    // since Windows 7, has this signature.
    unsafe {
        let module = GetModuleHandleW(user32.as_ptr());
        if module.is_null() {
            return None;
        }
        let f = GetProcAddress(module, c"SetWindowCompositionAttribute".as_ptr().cast())?;
        Some(core::mem::transmute::<
            unsafe extern "system" fn() -> isize,
            SetAttribute,
        >(f))
    }
}

/// Collects this process's visible GPUI windows.
unsafe extern "system" fn each(hwnd: HWND, out: isize) -> i32 {
    use windows_sys::Win32::System::Threading::GetCurrentProcessId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetClassNameW, GetWindowThreadProcessId, IsWindowVisible,
    };
    // SAFETY: plain queries on a handle EnumWindows gave us; `out` is the
    // Vec `set` passed.
    unsafe {
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, &mut pid);
        if pid != GetCurrentProcessId() || IsWindowVisible(hwnd) == 0 {
            return 1;
        }
        let mut name = [0u16; 32];
        let n = GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32);
        if String::from_utf16_lossy(&name[..n.max(0) as usize]) == "Zed::Window" {
            (*(out as *mut Vec<HWND>)).push(hwnd);
        }
    }
    1
}
