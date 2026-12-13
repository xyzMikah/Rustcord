//! A theme's background image, behind Discord.
//!
//! Phoenix draws its own window; Rustcord cannot paint into it under the
//! app. But with a theme's glass on, the window is see-through where the
//! theme's backgrounds are, to whatever is behind it. So the image gets a
//! window of its own, kept right under Phoenix's main window: same place,
//! same size, next in the z-order, hidden while Phoenix is minimised. The
//! glass's blur frosts it as the theme's `backdrop-filter` would.
//!
//! The window never activates and lies wholly under Phoenix's, so it never
//! takes focus or a click. It runs on a thread of its own with its own
//! message loop; Phoenix's UI thread never waits on it.

use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::{AtomicIsize, Ordering::Relaxed};

use rustcord_shared::log;
use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::{
    BeginPaint, BitBlt, CreateCompatibleBitmap, CreateCompatibleDC, DeleteDC, DeleteObject,
    EndPaint, HBITMAP, HDC, PAINTSTRUCT, SRCCOPY, SelectObject,
};
use windows_sys::Win32::UI::WindowsAndMessaging as wm;

/// The image wanted, `None` for no backdrop.
static WANT: Mutex<Option<PathBuf>> = Mutex::new(None);
/// The backdrop window, once its thread made it.
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// The image changed: load it again.
const WM_RELOAD: u32 = wm::WM_APP + 1;
/// How often it checks where Phoenix's window is, besides following its
/// moves as they happen.
const FOLLOW_MS: u32 = 50;

/// Shows `image` behind Phoenix, or with `None` takes the backdrop away.
pub fn set(image: Option<PathBuf>) {
    let Ok(mut want) = WANT.lock() else { return };
    if *want == image {
        return;
    }
    *want = image;
    drop(want);
    let window = WINDOW.load(Relaxed);
    if window != 0 {
        // SAFETY: a window of ours; the message only asks it to reload.
        unsafe { wm::PostMessageW(window as HWND, WM_RELOAD, 0, 0) };
        return;
    }
    let started = std::thread::Builder::new()
        .name("rustcord-backdrop".into())
        .spawn(run);
    if started.is_err() {
        log::append_loader("event=backdrop.fail reason=thread");
    }
}

// --- GDI+, its flat C interface ----------------------------------------------

#[repr(C)]
struct StartupInput {
    version: u32,
    debug_callback: usize,
    suppress_background_thread: i32,
    suppress_external_codecs: i32,
}

#[link(name = "gdiplus")]
unsafe extern "system" {
    fn GdiplusStartup(token: *mut usize, input: *const StartupInput, output: *mut c_void) -> i32;
    fn GdipCreateBitmapFromFile(file: *const u16, bitmap: *mut *mut c_void) -> i32;
    fn GdipDisposeImage(image: *mut c_void) -> i32;
    fn GdipGetImageWidth(image: *mut c_void, width: *mut u32) -> i32;
    fn GdipGetImageHeight(image: *mut c_void, height: *mut u32) -> i32;
    fn GdipCreateFromHDC(hdc: HDC, graphics: *mut *mut c_void) -> i32;
    fn GdipDeleteGraphics(graphics: *mut c_void) -> i32;
    fn GdipSetInterpolationMode(graphics: *mut c_void, mode: i32) -> i32;
    #[allow(clippy::too_many_arguments, reason = "GDI+'s own signature")]
    fn GdipDrawImageRectRectI(
        graphics: *mut c_void,
        image: *mut c_void,
        dx: i32,
        dy: i32,
        dw: i32,
        dh: i32,
        sx: i32,
        sy: i32,
        sw: i32,
        sh: i32,
        unit: i32,
        attributes: *const c_void,
        callback: *const c_void,
        data: *const c_void,
    ) -> i32;
}

#[link(name = "dwmapi")]
unsafe extern "system" {
    fn DwmGetWindowAttribute(hwnd: HWND, attribute: u32, value: *mut c_void, size: u32) -> i32;
}

/// The thread's own state: the image and its drawing at the window's size.
struct Drawn {
    image: *mut c_void,
    size: (i32, i32),
    bitmap: HBITMAP,
    dc: HDC,
}

static mut DRAWN: Drawn = Drawn {
    image: core::ptr::null_mut(),
    size: (0, 0),
    bitmap: core::ptr::null_mut(),
    dc: core::ptr::null_mut(),
};

/// Phoenix's main window, as last found.
static TARGET: AtomicIsize = AtomicIsize::new(0);

fn run() {
    // SAFETY: plain Win32 and GDI+ calls on this thread's own window; the
    // statics `DRAWN` and `TARGET` are only touched from this thread
    // (`TARGET` is atomic regardless).
    unsafe {
        let mut token = 0;
        let input = StartupInput {
            version: 1,
            debug_callback: 0,
            suppress_background_thread: 0,
            suppress_external_codecs: 0,
        };
        if GdiplusStartup(&mut token, &input, core::ptr::null_mut()) != 0 {
            log::append_loader("event=backdrop.fail reason=gdiplus");
            return;
        }
        let class: Vec<u16> = "RustcordBackdrop\0".encode_utf16().collect();
        let module = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(core::ptr::null());
        let wc = wm::WNDCLASSW {
            style: 0,
            lpfnWndProc: Some(procedure),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: module,
            hIcon: core::ptr::null_mut(),
            hCursor: core::ptr::null_mut(),
            hbrBackground: core::ptr::null_mut(),
            lpszMenuName: core::ptr::null(),
            lpszClassName: class.as_ptr(),
        };
        wm::RegisterClassW(&wc);
        let window = wm::CreateWindowExW(
            wm::WS_EX_TOOLWINDOW | wm::WS_EX_NOACTIVATE,
            class.as_ptr(),
            class.as_ptr(),
            wm::WS_POPUP,
            0,
            0,
            0,
            0,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            module,
            core::ptr::null(),
        );
        if window.is_null() {
            log::append_loader("event=backdrop.fail reason=window");
            return;
        }
        WINDOW.store(window as isize, Relaxed);
        reload(window);
        wm::SetTimer(window, 1, FOLLOW_MS, None);
        // Follow Phoenix's window as it moves, not only on the timer.
        let pid = windows_sys::Win32::System::Threading::GetCurrentProcessId();
        windows_sys::Win32::UI::Accessibility::SetWinEventHook(
            wm::EVENT_OBJECT_LOCATIONCHANGE,
            wm::EVENT_OBJECT_LOCATIONCHANGE,
            core::ptr::null_mut(),
            Some(moved),
            pid,
            0,
            wm::WINEVENT_OUTOFCONTEXT,
        );
        log::append_loader("event=backdrop.ok");
        let mut msg = core::mem::zeroed::<wm::MSG>();
        while wm::GetMessageW(&mut msg, core::ptr::null_mut(), 0, 0) > 0 {
            wm::TranslateMessage(&msg);
            wm::DispatchMessageW(&msg);
        }
    }
}

unsafe extern "system" fn moved(
    _hook: *mut c_void,
    _event: u32,
    hwnd: HWND,
    object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    // `OBJID_WINDOW`: the window itself moved, not something in it.
    if object == 0 && hwnd as isize == TARGET.load(Relaxed) {
        follow();
    }
}

unsafe extern "system" fn procedure(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    // SAFETY: this thread's own window and drawing.
    unsafe {
        match msg {
            wm::WM_TIMER => {
                follow();
                0
            }
            WM_RELOAD => {
                reload(hwnd);
                follow();
                0
            }
            wm::WM_ERASEBKGND => 1,
            wm::WM_MOUSEACTIVATE => wm::MA_NOACTIVATE as LRESULT,
            wm::WM_PAINT => {
                paint(hwnd);
                0
            }
            _ => wm::DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

/// Loads the image wanted, dropping the one before.
unsafe fn reload(window: HWND) {
    // SAFETY: this thread's own state and GDI+ objects.
    unsafe {
        let drawn = &mut *core::ptr::addr_of_mut!(DRAWN);
        if !drawn.image.is_null() {
            GdipDisposeImage(drawn.image);
            drawn.image = core::ptr::null_mut();
        }
        drawn.size = (0, 0);
        let want = WANT.lock().ok().and_then(|w| w.clone());
        if let Some(path) = want {
            let wide: Vec<u16> = path
                .to_string_lossy()
                .encode_utf16()
                .chain(Some(0))
                .collect();
            let mut image = core::ptr::null_mut();
            let status = GdipCreateBitmapFromFile(wide.as_ptr(), &mut image);
            if status == 0 {
                drawn.image = image;
            }
            log::append_loader(&format!(
                "event=backdrop.image file={} status={status}",
                path.file_name().and_then(|n| n.to_str()).unwrap_or("?")
            ));
        }
        if drawn.image.is_null() {
            wm::ShowWindow(window, wm::SW_HIDE);
        }
        windows_sys::Win32::Graphics::Gdi::InvalidateRect(window, core::ptr::null(), 0);
    }
}

/// Phoenix's largest visible window of its own: the main one.
pub(crate) fn find_target() -> HWND {
    unsafe extern "system" fn each(hwnd: HWND, out: LPARAM) -> i32 {
        // SAFETY: plain queries; `out` is the `(HWND, area)` `find_target` passed.
        unsafe {
            let mut pid = 0;
            wm::GetWindowThreadProcessId(hwnd, &mut pid);
            if pid != windows_sys::Win32::System::Threading::GetCurrentProcessId()
                || wm::IsWindowVisible(hwnd) == 0
            {
                return 1;
            }
            let mut name = [0u16; 32];
            let n = wm::GetClassNameW(hwnd, name.as_mut_ptr(), name.len() as i32);
            if String::from_utf16_lossy(&name[..n.max(0) as usize]) != "Zed::Window" {
                return 1;
            }
            let mut r = core::mem::zeroed::<RECT>();
            wm::GetWindowRect(hwnd, &mut r);
            let area = i64::from(r.right - r.left) * i64::from(r.bottom - r.top);
            let best = &mut *(out as *mut (HWND, i64));
            if area > best.1 {
                *best = (hwnd, area);
            }
        }
        1
    }
    let mut best: (HWND, i64) = (core::ptr::null_mut(), 0);
    // SAFETY: the callback only writes the tuple it is given.
    unsafe { wm::EnumWindows(Some(each), core::ptr::from_mut(&mut best) as LPARAM) };
    best.0
}

/// Puts the backdrop right under Phoenix's main window, or hides it.
fn follow() {
    let window = WINDOW.load(Relaxed) as HWND;
    if window.is_null() {
        return;
    }
    // SAFETY: plain window queries and placement of our own window.
    unsafe {
        let mut target = TARGET.load(Relaxed) as HWND;
        if target.is_null() || wm::IsWindow(target) == 0 || wm::IsWindowVisible(target) == 0 {
            target = find_target();
            TARGET.store(target as isize, Relaxed);
        }
        let drawn = &*core::ptr::addr_of!(DRAWN);
        if target.is_null() || drawn.image.is_null() || wm::IsIconic(target) != 0 {
            wm::ShowWindow(window, wm::SW_HIDE);
            return;
        }
        // The window as drawn, without the invisible resize borders.
        let mut r = core::mem::zeroed::<RECT>();
        const DWMWA_EXTENDED_FRAME_BOUNDS: u32 = 9;
        if DwmGetWindowAttribute(
            target,
            DWMWA_EXTENDED_FRAME_BOUNDS,
            core::ptr::from_mut(&mut r).cast(),
            size_of::<RECT>() as u32,
        ) != 0
        {
            wm::GetWindowRect(target, &mut r);
        }
        let mut now = core::mem::zeroed::<RECT>();
        wm::GetWindowRect(window, &mut now);
        let placed = now.left == r.left
            && now.top == r.top
            && now.right == r.right
            && now.bottom == r.bottom;
        let under = wm::GetWindow(target, wm::GW_HWNDNEXT) == window;
        let shown = wm::IsWindowVisible(window) != 0;
        if placed && under && shown {
            return;
        }
        wm::SetWindowPos(
            window,
            target,
            r.left,
            r.top,
            r.right - r.left,
            r.bottom - r.top,
            wm::SWP_NOACTIVATE | wm::SWP_SHOWWINDOW | wm::SWP_NOOWNERZORDER,
        );
    }
}

/// The image filling the window, cropped to keep its shape (`cover`),
/// drawn once per size and copied after.
unsafe fn paint(window: HWND) {
    // SAFETY: this thread's own window, its DC and GDI objects.
    unsafe {
        let mut ps = core::mem::zeroed::<PAINTSTRUCT>();
        let hdc = BeginPaint(window, &mut ps);
        let mut client = core::mem::zeroed::<RECT>();
        wm::GetClientRect(window, &mut client);
        let (w, h) = (client.right, client.bottom);
        let drawn = &mut *core::ptr::addr_of_mut!(DRAWN);
        if !drawn.image.is_null() && w > 0 && h > 0 {
            if drawn.size != (w, h) {
                if !drawn.dc.is_null() {
                    DeleteDC(drawn.dc);
                }
                if !drawn.bitmap.is_null() {
                    DeleteObject(drawn.bitmap);
                }
                drawn.dc = CreateCompatibleDC(hdc);
                drawn.bitmap = CreateCompatibleBitmap(hdc, w, h);
                SelectObject(drawn.dc, drawn.bitmap);
                let (mut iw, mut ih) = (0u32, 0u32);
                GdipGetImageWidth(drawn.image, &mut iw);
                GdipGetImageHeight(drawn.image, &mut ih);
                let (iw, ih) = (iw.max(1) as f64, ih.max(1) as f64);
                // `cover`: the largest centred crop of the window's shape.
                let scale = (f64::from(w) / iw).max(f64::from(h) / ih);
                let (sw, sh) = (f64::from(w) / scale, f64::from(h) / scale);
                let (sx, sy) = ((iw - sw) / 2.0, (ih - sh) / 2.0);
                let mut graphics = core::ptr::null_mut();
                if GdipCreateFromHDC(drawn.dc, &mut graphics) == 0 {
                    // HighQualityBicubic.
                    GdipSetInterpolationMode(graphics, 7);
                    GdipDrawImageRectRectI(
                        graphics,
                        drawn.image,
                        0,
                        0,
                        w,
                        h,
                        sx as i32,
                        sy as i32,
                        sw as i32,
                        sh as i32,
                        2,
                        core::ptr::null(),
                        core::ptr::null(),
                        core::ptr::null(),
                    );
                    GdipDeleteGraphics(graphics);
                }
                drawn.size = (w, h);
            }
            BitBlt(hdc, 0, 0, w, h, drawn.dc, 0, 0, SRCCOPY);
        }
        EndPaint(window, &ps);
    }
}
