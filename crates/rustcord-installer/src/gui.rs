//! The installer's window, laid out as Vencord's and drawn by hand in
//! Rustcord Red's colours: a header with the logo and version, the official
//! download notice, the Discord install it patches, the buttons, what
//! happened last, and links. Shapes go through GDI+ for smooth, soft edges;
//! words through GDI for ClearType.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicUsize, Ordering::Relaxed};

use core::ffi::c_void;
use std::os::windows::ffi::OsStrExt;

use windows_sys::Win32::Foundation::{COLORREF, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Dwm::DwmSetWindowAttribute;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::{
    DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2, GetDpiForWindow, SetProcessDpiAwarenessContext,
};
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use crate::work::{self, Status};

// Rustcord Red: near-black with a red cast, and the switches' red.
const BACKGROUND: COLORREF = rgb(18, 15, 16);
const RAISED: COLORREF = rgb(32, 26, 28);
const RAISED_HOVER: COLORREF = rgb(44, 36, 39);
const EDGE: COLORREF = rgb(46, 38, 41);
const RED: COLORREF = rgb(165, 39, 47);
const RED_HOVER: COLORREF = rgb(186, 48, 57);
const ACCENT: COLORREF = rgb(232, 84, 93);
const NOTICE: COLORREF = rgb(38, 20, 23);
const NOTICE_EDGE: COLORREF = rgb(92, 38, 45);
const WORDS: COLORREF = rgb(236, 232, 233);
const MUTED: COLORREF = rgb(150, 140, 143);
const GOOD: COLORREF = rgb(110, 200, 140);
const DISABLED: COLORREF = rgb(96, 88, 90);
const BAR: COLORREF = rgb(24, 20, 21);

/// The client area at 96 DPI.
const WIDTH: i32 = 760;
const HEIGHT: i32 = 500;
/// The bottom bar: the owner, and links.
const BAR_TOP: i32 = 444;
const LEFT: i32 = 36;
const RIGHT: i32 = WIDTH - 36;

const WM_DONE: u32 = WM_APP + 1;
/// The owner's picture has arrived.
const WM_PICTURE: u32 = WM_APP + 2;
const WM_MOUSELEAVE: u32 = 0x02A3;

const REPO: &str = "https://github.com/xyzMikah/Rustcord";
const PROFILE: &str = "https://github.com/xyzMikah";
const PICTURE: &str = "https://github.com/xyzMikah.png?size=96";
const OWNER: &str = "Mk";
const HANDLE: &str = "xyzMikah on GitHub";
const ISSUES: &str = "https://github.com/xyzMikah/Rustcord/issues";

/// Everything that can be clicked.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Target {
    Install,
    Repair,
    Reinstall,
    Uninstall,
    Refresh,
    Profile,
    GitHub,
    Issues,
}

const BUTTON_TOP: i32 = 340;
const BUTTON_BOTTOM: i32 = 390;
const GAP: i32 = 12;
const BUTTON_WIDTH: i32 = (RIGHT - LEFT - 3 * GAP) / 4;
const fn button(n: i32) -> [i32; 4] {
    let left = LEFT + n * (BUTTON_WIDTH + GAP);
    [left, BUTTON_TOP, left + BUTTON_WIDTH, BUTTON_BOTTOM]
}
/// How many of `TARGETS` are the big buttons.
const BUTTONS: usize = 4;

const TARGETS: [(Target, [i32; 4]); 8] = [
    (Target::Install, button(0)),
    (Target::Repair, button(1)),
    (Target::Reinstall, button(2)),
    (Target::Uninstall, button(3)),
    (Target::Refresh, [RIGHT - 104, 238, RIGHT, 270]),
    (
        Target::Profile,
        [LEFT, BAR_TOP + 12, LEFT + 220, BAR_TOP + 48],
    ),
    (
        Target::GitHub,
        [RIGHT - 160, BAR_TOP + 18, RIGHT - 108, BAR_TOP + 42],
    ),
    (
        Target::Issues,
        [RIGHT - 88, BAR_TOP + 18, RIGHT, BAR_TOP + 42],
    ),
];

static HOVER: AtomicUsize = AtomicUsize::new(usize::MAX);
static BUSY: AtomicBool = AtomicBool::new(false);
static WINDOW: AtomicIsize = AtomicIsize::new(0);
/// What happened last, and whether it went well.
static MESSAGE: Mutex<Option<(String, bool)>> = Mutex::new(None);

const fn rgb(r: u8, g: u8, b: u8) -> COLORREF {
    r as u32 | (g as u32) << 8 | (b as u32) << 16
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain([0]).collect()
}

pub fn run() {
    // SAFETY: plain Win32 calls on this thread, with structs that live
    // through each call.
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let input = gdip::StartupInput {
            version: 1,
            debug_callback: core::ptr::null_mut(),
            no_background_thread: 0,
            no_external_codecs: 0,
        };
        let mut token = 0;
        gdip::GdiplusStartup(&mut token, &input, core::ptr::null_mut());
        let instance = GetModuleHandleW(core::ptr::null());
        // The RC logo, resource 1, linked in by build.rs.
        let icon = |side: i32| {
            LoadImageW(instance, 1 as _, IMAGE_ICON, side, side, LR_DEFAULTCOLOR) as HICON
        };
        let class = wide("RustcordInstaller");
        let title = wide("Rustcord Installer");
        let wc = WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: instance,
            hIcon: icon(GetSystemMetrics(SM_CXICON)),
            hCursor: LoadCursorW(core::ptr::null_mut(), IDC_ARROW),
            hbrBackground: core::ptr::null_mut(),
            lpszMenuName: core::ptr::null(),
            lpszClassName: class.as_ptr(),
            hIconSm: icon(GetSystemMetrics(SM_CXSMICON)),
        };
        RegisterClassExW(&wc);
        let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX;
        let hwnd = CreateWindowExW(
            0,
            class.as_ptr(),
            title.as_ptr(),
            style,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            WIDTH,
            HEIGHT,
            core::ptr::null_mut(),
            core::ptr::null_mut(),
            instance,
            core::ptr::null(),
        );
        if hwnd.is_null() {
            return;
        }
        WINDOW.store(hwnd as isize, Relaxed);
        // A dark title bar in the window's own colour.
        let dark: i32 = 1;
        DwmSetWindowAttribute(hwnd, 20, (&dark as *const i32).cast(), 4);
        let caption: COLORREF = BACKGROUND;
        DwmSetWindowAttribute(hwnd, 35, (&caption as *const COLORREF).cast(), 4);
        fit(hwnd);
        center(hwnd);
        fetch_picture();
        ShowWindow(hwnd, SW_SHOW);
        let mut msg: MSG = core::mem::zeroed();
        while GetMessageW(&mut msg, core::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}

/// This window's scale: 1.0 at 96 DPI.
fn scale(hwnd: HWND) -> f32 {
    // SAFETY: a window of ours.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    if dpi == 0 { 1.0 } else { dpi as f32 / 96.0 }
}

fn px(v: i32, s: f32) -> i32 {
    (v as f32 * s).round() as i32
}

/// Sizes the window so its client area is `WIDTH` by `HEIGHT` at its DPI.
unsafe fn fit(hwnd: HWND) {
    let s = scale(hwnd);
    let mut r = RECT {
        left: 0,
        top: 0,
        right: px(WIDTH, s),
        bottom: px(HEIGHT, s),
    };
    // SAFETY: forwarded.
    unsafe {
        let style = GetWindowLongW(hwnd, GWL_STYLE) as u32;
        AdjustWindowRectEx(&mut r, style, 0, 0);
        SetWindowPos(
            hwnd,
            core::ptr::null_mut(),
            0,
            0,
            r.right - r.left,
            r.bottom - r.top,
            SWP_NOMOVE | SWP_NOZORDER | SWP_NOACTIVATE,
        );
    }
}

unsafe fn center(hwnd: HWND) {
    // SAFETY: forwarded.
    unsafe {
        let mut r: RECT = core::mem::zeroed();
        GetWindowRect(hwnd, &mut r);
        let (w, h) = (r.right - r.left, r.bottom - r.top);
        let x = (GetSystemMetrics(SM_CXSCREEN) - w) / 2;
        let y = (GetSystemMetrics(SM_CYSCREEN) - h) / 2;
        SetWindowPos(
            hwnd,
            core::ptr::null_mut(),
            x,
            y,
            0,
            0,
            SWP_NOSIZE | SWP_NOZORDER,
        );
    }
}

/// Which target is at client point `(x, y)`, if any.
fn target_at(hwnd: HWND, x: i32, y: i32) -> Option<usize> {
    let s = scale(hwnd);
    TARGETS.iter().position(|(_, [l, t, r, b])| {
        x >= px(*l, s) && x < px(*r, s) && y >= px(*t, s) && y < px(*b, s)
    })
}

/// Whether target `n` can be clicked now.
fn enabled(n: usize, status: Status) -> bool {
    match TARGETS[n].0 {
        Target::Profile | Target::GitHub | Target::Issues => true,
        _ if BUSY.load(Relaxed) => false,
        Target::Refresh => true,
        Target::Install => status == Status::NotInstalled,
        Target::Repair | Target::Reinstall | Target::Uninstall => status == Status::Installed,
    }
}

fn point(lparam: LPARAM) -> (i32, i32) {
    (
        (lparam & 0xFFFF) as i16 as i32,
        ((lparam >> 16) & 0xFFFF) as i16 as i32,
    )
}

unsafe extern "system" fn proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    // SAFETY: Win32 calls on the window's own thread.
    unsafe {
        match msg {
            WM_PAINT => {
                paint(hwnd);
                0
            }
            WM_ERASEBKGND => 1,
            WM_MOUSEMOVE => {
                let (x, y) = point(lparam);
                let over = target_at(hwnd, x, y).unwrap_or(usize::MAX);
                if HOVER.swap(over, Relaxed) != over {
                    InvalidateRect(hwnd, core::ptr::null(), 0);
                }
                let mut track = TRACKMOUSEEVENT {
                    cbSize: size_of::<TRACKMOUSEEVENT>() as u32,
                    dwFlags: TME_LEAVE,
                    hwndTrack: hwnd,
                    dwHoverTime: 0,
                };
                TrackMouseEvent(&mut track);
                0
            }
            WM_MOUSELEAVE => {
                if HOVER.swap(usize::MAX, Relaxed) != usize::MAX {
                    InvalidateRect(hwnd, core::ptr::null(), 0);
                }
                0
            }
            WM_SETCURSOR => {
                let over = HOVER.load(Relaxed);
                let cursor = if over != usize::MAX && enabled(over, work::status()) {
                    IDC_HAND
                } else {
                    IDC_ARROW
                };
                SetCursor(LoadCursorW(core::ptr::null_mut(), cursor));
                1
            }
            WM_LBUTTONUP => {
                let (x, y) = point(lparam);
                if let Some(n) = target_at(hwnd, x, y)
                    && enabled(n, work::status())
                {
                    click(hwnd, TARGETS[n].0);
                }
                0
            }
            WM_PICTURE => {
                InvalidateRect(hwnd, core::ptr::null(), 0);
                0
            }
            WM_DONE => {
                BUSY.store(false, Relaxed);
                InvalidateRect(hwnd, core::ptr::null(), 0);
                0
            }
            WM_DPICHANGED => {
                let r = &*(lparam as *const RECT);
                SetWindowPos(
                    hwnd,
                    core::ptr::null_mut(),
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_NOZORDER | SWP_NOACTIVATE,
                );
                fit(hwnd);
                InvalidateRect(hwnd, core::ptr::null(), 0);
                0
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                0
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

fn open(url: &str) {
    let (verb, url) = (wide("open"), wide(url));
    // SAFETY: two NUL-terminated strings; the default browser opens it.
    unsafe {
        ShellExecuteW(
            core::ptr::null_mut(),
            verb.as_ptr(),
            url.as_ptr(),
            core::ptr::null(),
            core::ptr::null(),
            SW_SHOWNORMAL,
        );
    }
}

/// Does what a target does: links open, the rest run on a thread of their
/// own, then repaint.
fn click(hwnd: HWND, target: Target) {
    let busy = match target {
        Target::Profile => return open(PROFILE),
        Target::GitHub => return open(REPO),
        Target::Issues => return open(ISSUES),
        Target::Refresh => {
            if let Ok(mut m) = MESSAGE.lock() {
                *m = None;
            }
            // SAFETY: our window.
            unsafe { InvalidateRect(hwnd, core::ptr::null(), 0) };
            return;
        }
        Target::Install => "Closing Discord and installing Rustcord…",
        Target::Repair => "Closing Discord and repairing…",
        Target::Reinstall => "Closing Discord and reinstalling Rustcord…",
        Target::Uninstall => "Closing Discord and uninstalling…",
    };
    BUSY.store(true, Relaxed);
    if let Ok(mut m) = MESSAGE.lock() {
        *m = Some((busy.into(), true));
    }
    // SAFETY: our window.
    unsafe { InvalidateRect(hwnd, core::ptr::null(), 0) };
    std::thread::spawn(move || {
        let result = work::with_discord_closed(match target {
            Target::Repair => work::repair,
            Target::Uninstall => work::uninstall,
            _ => work::install,
        });
        if let Ok(mut m) = MESSAGE.lock() {
            *m = Some(match result {
                Ok(text) => (text, true),
                Err(text) => (text, false),
            });
        }
        let hwnd = WINDOW.load(Relaxed) as HWND;
        // SAFETY: posting to our window; harmless if it is gone.
        unsafe { PostMessageW(hwnd, WM_DONE, 0, 0) };
    });
}

/// A font of `size` pixels at 96 DPI.
unsafe fn font(size: i32, weight: i32, s: f32) -> HFONT {
    let face = wide("Segoe UI");
    // SAFETY: a NUL-terminated face name.
    unsafe {
        CreateFontW(
            -px(size, s),
            0,
            0,
            0,
            weight,
            0,
            0,
            0,
            DEFAULT_CHARSET as u32,
            OUT_DEFAULT_PRECIS as u32,
            CLIP_DEFAULT_PRECIS as u32,
            CLEARTYPE_QUALITY as u32,
            (DEFAULT_PITCH | FF_DONTCARE) as u32,
            face.as_ptr(),
        )
    }
}

/// Text in `rect` (96 DPI units), in `font` and `colour`; its width.
unsafe fn text(
    dc: HDC,
    s: f32,
    words: &str,
    rect: [i32; 4],
    font: HFONT,
    colour: COLORREF,
    format: u32,
) -> i32 {
    let mut w: Vec<u16> = words.encode_utf16().collect();
    let mut r = RECT {
        left: px(rect[0], s),
        top: px(rect[1], s),
        right: px(rect[2], s),
        bottom: px(rect[3], s),
    };
    // SAFETY: forwarded; the text and rects live through the calls.
    unsafe {
        let old = SelectObject(dc, font);
        SetTextColor(dc, colour);
        let mut measured = r;
        DrawTextW(
            dc,
            w.as_mut_ptr(),
            w.len() as i32,
            &mut measured,
            format | DT_CALCRECT,
        );
        DrawTextW(dc, w.as_mut_ptr(), w.len() as i32, &mut r, format);
        SelectObject(dc, old);
        ((measured.right - measured.left) as f32 / s).round() as i32
    }
}

/// A rounded box in `fill`, outlined in `edge` when given, anti-aliased.
unsafe fn round_box(
    dc: HDC,
    s: f32,
    rect: [i32; 4],
    radius: i32,
    fill: COLORREF,
    edge: Option<COLORREF>,
) {
    let argb = |c: COLORREF| 0xFF00_0000 | (c & 0xFF) << 16 | (c & 0xFF00) | (c >> 16 & 0xFF);
    let [l, t, r, b] = rect.map(|v| v as f32 * s);
    // Half a pixel in, so the outline's pixel lands inside the box.
    let (l, t, r, b) = (l + 0.5, t + 0.5, r - 0.5, b - 0.5);
    let d = (radius as f32 * s * 2.0).min(r - l).min(b - t);
    // SAFETY: GDI+ objects made and freed here, drawing into `dc`.
    unsafe {
        let mut g = core::ptr::null_mut();
        if gdip::GdipCreateFromHDC(dc, &mut g) != 0 {
            return;
        }
        gdip::GdipSetSmoothingMode(g, 4);
        gdip::GdipSetPixelOffsetMode(g, 4);
        let mut path = core::ptr::null_mut();
        gdip::GdipCreatePath(0, &mut path);
        gdip::GdipAddPathArc(path, l, t, d, d, 180.0, 90.0);
        gdip::GdipAddPathArc(path, r - d, t, d, d, 270.0, 90.0);
        gdip::GdipAddPathArc(path, r - d, b - d, d, d, 0.0, 90.0);
        gdip::GdipAddPathArc(path, l, b - d, d, d, 90.0, 90.0);
        gdip::GdipClosePathFigure(path);
        let mut brush = core::ptr::null_mut();
        gdip::GdipCreateSolidFill(argb(fill), &mut brush);
        gdip::GdipFillPath(g, brush, path);
        gdip::GdipDeleteBrush(brush);
        if let Some(edge) = edge {
            let mut pen = core::ptr::null_mut();
            gdip::GdipCreatePen1(argb(edge), s.max(1.0), 2, &mut pen);
            gdip::GdipDrawPath(g, pen, path);
            gdip::GdipDeletePen(pen);
        }
        gdip::GdipDeletePath(path);
        gdip::GdipDeleteGraphics(g);
    }
}

/// The RC logo, decoded once.
static LOGO: AtomicUsize = AtomicUsize::new(0);

/// The RC logo, smoothly scaled into `rect`.
unsafe fn logo(dc: HDC, s: f32, rect: [i32; 4]) {
    // SAFETY: GDI+ objects made and freed here; the logo is kept for good.
    unsafe {
        let mut image = LOGO.load(Relaxed) as *mut c_void;
        if image.is_null() {
            static PNG: &[u8] = include_bytes!("../../../assets/icons/rustcord-logo.png");
            let stream = gdip::SHCreateMemStream(PNG.as_ptr(), PNG.len() as u32);
            if stream.is_null() {
                return;
            }
            gdip::GdipCreateBitmapFromStream(stream, &mut image);
            // IStream::Release, the third slot of its table.
            let release: unsafe extern "system" fn(*mut c_void) -> u32 =
                core::mem::transmute(*(*(stream as *mut *mut usize)).add(2));
            release(stream);
            if image.is_null() {
                return;
            }
            LOGO.store(image as usize, Relaxed);
        }
        let mut g = core::ptr::null_mut();
        if gdip::GdipCreateFromHDC(dc, &mut g) != 0 {
            return;
        }
        gdip::GdipSetInterpolationMode(g, 7);
        gdip::GdipSetPixelOffsetMode(g, 4);
        let [l, t, r, b] = rect.map(|v| px(v, s));
        gdip::GdipDrawImageRectI(g, image, l, t, r - l, b - t);
        gdip::GdipDeleteGraphics(g);
    }
}

/// Where the owner's GitHub picture is kept once downloaded.
fn picture_file() -> std::path::PathBuf {
    rustcord_shared::paths::data_dir()
        .join("cache")
        .join("owner.png")
}

/// Downloads the owner's GitHub picture on a thread of its own, then has
/// the window repaint; a copy from an earlier run shows meanwhile.
fn fetch_picture() {
    std::thread::spawn(|| {
        let file = picture_file();
        if let Some(dir) = file.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let fresh = file.with_extension("new");
        if crate::work::fetch(PICTURE, &fresh).is_ok() && std::fs::rename(&fresh, &file).is_ok() {
            PICTURE_IMAGE.store(0, Relaxed);
            // SAFETY: posting to our window; harmless if it is gone.
            unsafe { PostMessageW(WINDOW.load(Relaxed) as HWND, WM_PICTURE, 0, 0) };
        }
    });
}

/// The owner's picture, decoded; 0 until loaded.
static PICTURE_IMAGE: AtomicUsize = AtomicUsize::new(0);

/// The owner's picture in a circle, or a plain circle until it arrives.
unsafe fn picture(dc: HDC, s: f32, rect: [i32; 4]) {
    // SAFETY: GDI+ objects made and freed here; the picture is kept.
    unsafe {
        let mut image = PICTURE_IMAGE.load(Relaxed) as *mut c_void;
        if image.is_null() {
            let file: Vec<u16> = picture_file()
                .as_os_str()
                .encode_wide()
                .chain([0])
                .collect();
            let mut loaded = core::ptr::null_mut();
            if gdip::GdipCreateBitmapFromFile(file.as_ptr(), &mut loaded) == 0 && !loaded.is_null()
            {
                image = loaded;
                PICTURE_IMAGE.store(image as usize, Relaxed);
            }
        }
        let mut g = core::ptr::null_mut();
        if gdip::GdipCreateFromHDC(dc, &mut g) != 0 {
            return;
        }
        gdip::GdipSetSmoothingMode(g, 4);
        gdip::GdipSetPixelOffsetMode(g, 4);
        gdip::GdipSetInterpolationMode(g, 7);
        let [l, t, r, b] = rect.map(|v| v as f32 * s);
        let mut circle = core::ptr::null_mut();
        gdip::GdipCreatePath(0, &mut circle);
        gdip::GdipAddPathEllipse(circle, l, t, r - l, b - t);
        let mut brush = core::ptr::null_mut();
        if image.is_null() {
            gdip::GdipCreateSolidFill(0xFF2C_2426, &mut brush);
        } else {
            // Painted through an image brush, so the circle's edge is smooth.
            gdip::GdipCreateTexture(image, 4, &mut brush);
            let (mut w, mut h) = (0u32, 0u32);
            gdip::GdipGetImageWidth(image, &mut w);
            gdip::GdipGetImageHeight(image, &mut h);
            gdip::GdipTranslateTextureTransform(brush, l, t, 1);
            gdip::GdipScaleTextureTransform(
                brush,
                (r - l) / w.max(1) as f32,
                (b - t) / h.max(1) as f32,
                0,
            );
        }
        gdip::GdipFillPath(g, brush, circle);
        gdip::GdipDeleteBrush(brush);
        gdip::GdipDeletePath(circle);
        gdip::GdipDeleteGraphics(g);
    }
}

/// The parts of GDI+'s flat API the window draws with.
mod gdip {
    use core::ffi::c_void;
    use windows_sys::Win32::Graphics::Gdi::HDC;

    pub type G = *mut c_void;

    #[repr(C)]
    pub struct StartupInput {
        pub version: u32,
        pub debug_callback: *mut c_void,
        pub no_background_thread: i32,
        pub no_external_codecs: i32,
    }

    #[link(name = "gdiplus")]
    unsafe extern "system" {
        pub fn GdiplusStartup(
            token: *mut usize,
            input: *const StartupInput,
            output: *mut c_void,
        ) -> i32;
        pub fn GdipCreateFromHDC(dc: HDC, g: *mut G) -> i32;
        pub fn GdipDeleteGraphics(g: G) -> i32;
        pub fn GdipSetSmoothingMode(g: G, mode: i32) -> i32;
        pub fn GdipSetPixelOffsetMode(g: G, mode: i32) -> i32;
        pub fn GdipSetInterpolationMode(g: G, mode: i32) -> i32;
        pub fn GdipCreatePath(fill: i32, path: *mut G) -> i32;
        pub fn GdipAddPathArc(
            path: G,
            x: f32,
            y: f32,
            w: f32,
            h: f32,
            start: f32,
            sweep: f32,
        ) -> i32;
        pub fn GdipClosePathFigure(path: G) -> i32;
        pub fn GdipDeletePath(path: G) -> i32;
        pub fn GdipCreateSolidFill(argb: u32, brush: *mut G) -> i32;
        pub fn GdipDeleteBrush(brush: G) -> i32;
        pub fn GdipFillPath(g: G, brush: G, path: G) -> i32;
        pub fn GdipCreatePen1(argb: u32, width: f32, unit: i32, pen: *mut G) -> i32;
        pub fn GdipDeletePen(pen: G) -> i32;
        pub fn GdipDrawPath(g: G, pen: G, path: G) -> i32;
        pub fn GdipCreateBitmapFromStream(stream: *mut c_void, image: *mut G) -> i32;
        pub fn GdipDrawImageRectI(g: G, image: G, x: i32, y: i32, w: i32, h: i32) -> i32;
        pub fn GdipCreateBitmapFromFile(file: *const u16, image: *mut G) -> i32;
        pub fn GdipAddPathEllipse(path: G, x: f32, y: f32, w: f32, h: f32) -> i32;
        pub fn GdipCreateTexture(image: G, wrap: i32, brush: *mut G) -> i32;
        pub fn GdipGetImageWidth(image: G, w: *mut u32) -> i32;
        pub fn GdipGetImageHeight(image: G, h: *mut u32) -> i32;
        pub fn GdipScaleTextureTransform(brush: G, sx: f32, sy: f32, order: i32) -> i32;
        pub fn GdipTranslateTextureTransform(brush: G, dx: f32, dy: f32, order: i32) -> i32;
    }

    #[link(name = "shlwapi")]
    unsafe extern "system" {
        pub fn SHCreateMemStream(data: *const u8, len: u32) -> *mut c_void;
    }
}

unsafe fn paint(hwnd: HWND) {
    let s = scale(hwnd);
    let status = work::status();
    let hover = HOVER.load(Relaxed);
    let hovered = |t: Target| hover < TARGETS.len() && TARGETS[hover].0 == t;
    // SAFETY: drawn into a bitmap of our own, then copied in one go so
    // nothing flickers.
    unsafe {
        let mut ps: PAINTSTRUCT = core::mem::zeroed();
        let screen = BeginPaint(hwnd, &mut ps);
        let mut client: RECT = core::mem::zeroed();
        GetClientRect(hwnd, &mut client);
        let dc = CreateCompatibleDC(screen);
        let bitmap = CreateCompatibleBitmap(screen, client.right, client.bottom);
        let old_bitmap = SelectObject(dc, bitmap);
        let background = CreateSolidBrush(BACKGROUND);
        FillRect(dc, &client, background);
        DeleteObject(background);
        SetBkMode(dc, TRANSPARENT as i32);

        let title = font(30, 700, s);
        let heading = font(20, 600, s);
        let body = font(14, 400, s);
        let strong = font(15, 600, s);
        let small = font(13, 400, s);
        let single = DT_SINGLELINE | DT_VCENTER | DT_NOPREFIX;

        // Header: the mark, the name, the version and whether it's on.
        logo(dc, s, [LEFT - 4, 24, LEFT + 64, 92]);
        text(
            dc,
            s,
            "Rustcord Installer",
            [LEFT + 78, 26, RIGHT, 66],
            title,
            ACCENT,
            single,
        );
        let mut x = LEFT + 80;
        let version = concat!("Installer v", env!("CARGO_PKG_VERSION"));
        x += text(dc, s, version, [x, 66, RIGHT, 88], small, MUTED, single) + 12;
        x += text(dc, s, "|", [x, 66, RIGHT, 88], small, EDGE, single) + 12;
        x += text(
            dc,
            s,
            "Installed:",
            [x, 66, RIGHT, 88],
            small,
            MUTED,
            single,
        ) + 6;
        let (installed, colour) = match status {
            Status::Installed => ("Yes", GOOD),
            _ => ("No", WORDS),
        };
        text(dc, s, installed, [x, 66, RIGHT, 88], strong, colour, single);

        // The official download notice.
        round_box(
            dc,
            s,
            [LEFT, 112, RIGHT, 208],
            14,
            NOTICE,
            Some(NOTICE_EDGE),
        );
        text(
            dc,
            s,
            "Official Download Notice",
            [LEFT + 18, 124, RIGHT - 18, 146],
            strong,
            ACCENT,
            single,
        );
        text(
            dc,
            s,
            "GitHub is the only official place to get Rustcord. If you got it anywhere else, delete it, \
             run a malware scan and change your Discord password.",
            [LEFT + 18, 150, RIGHT - 18, 200],
            body,
            WORDS,
            DT_WORDBREAK | DT_NOPREFIX,
        );

        // The Discord install, with Refresh.
        text(
            dc,
            s,
            "Select a Discord Install",
            [LEFT, 236, RIGHT - 120, 272],
            heading,
            WORDS,
            single,
        );
        let refresh = TARGETS[BUTTONS].1;
        let busy = BUSY.load(Relaxed);
        round_box(
            dc,
            s,
            refresh,
            10,
            if hovered(Target::Refresh) && !busy {
                RAISED_HOVER
            } else {
                RAISED
            },
            Some(EDGE),
        );
        text(
            dc,
            s,
            "Refresh",
            refresh,
            strong,
            if busy { DISABLED } else { WORDS },
            single | DT_CENTER,
        );
        let line = CreateSolidBrush(EDGE);
        FillRect(
            dc,
            &RECT {
                left: px(LEFT, s),
                top: px(284, s),
                right: px(RIGHT, s),
                bottom: px(285, s).max(px(284, s) + 1),
            },
            line,
        );
        DeleteObject(line);

        let (ring, dot) = if status == Status::NoDiscord {
            (EDGE, RAISED)
        } else {
            (ACCENT, RED)
        };
        round_box(dc, s, [LEFT, 300, LEFT + 18, 318], 9, dot, Some(ring));
        let mut x = LEFT + 28;
        x += text(
            dc,
            s,
            "Discord",
            [x, 296, RIGHT, 322],
            strong,
            WORDS,
            single,
        ) + 12;
        let (tag, colour) = match status {
            Status::Installed => ("Rustcord installed", GOOD),
            Status::NotInstalled => ("Not patched", MUTED),
            Status::NoDiscord => ("Not found: install Discord first", ACCENT),
        };
        x += text(dc, s, tag, [x, 296, RIGHT, 322], strong, colour, single) + 14;
        if let Some(place) = work::discord_dir() {
            text(
                dc,
                s,
                &place.display().to_string(),
                [x, 296, RIGHT, 322],
                body,
                MUTED,
                single | DT_PATH_ELLIPSIS,
            );
        }

        // The buttons: Install filled in red, Repair and Reinstall raised,
        // Uninstall in red words.
        for (n, (target, rect)) in TARGETS.iter().enumerate().take(BUTTONS) {
            let on = enabled(n, status);
            let over = on && hovered(*target);
            let (fill, edge, words) = match (target, on) {
                (_, false) => (RAISED, Some(EDGE), DISABLED),
                (Target::Install | Target::Reinstall, true) => {
                    (if over { RED_HOVER } else { RED }, None, WORDS)
                }
                (Target::Uninstall, true) => {
                    (if over { RAISED_HOVER } else { RAISED }, Some(EDGE), ACCENT)
                }
                (_, true) => (if over { RAISED_HOVER } else { RAISED }, Some(EDGE), WORDS),
            };
            round_box(dc, s, *rect, 12, fill, edge);
            let name = match target {
                Target::Install => "Install",
                Target::Repair => "Repair",
                Target::Reinstall => "Reinstall",
                _ => "Uninstall",
            };
            text(dc, s, name, *rect, strong, words, single | DT_CENTER);
        }

        // What happened last.
        let message = MESSAGE.lock().ok().and_then(|m| m.clone());
        let (said, colour) = match message {
            Some((said, true)) => (said, WORDS),
            Some((said, false)) => (said, ACCENT),
            None => (
                "Discord closes while Rustcord works on it, then opens again.".into(),
                MUTED,
            ),
        };
        text(
            dc,
            s,
            &said,
            [LEFT, 402, RIGHT, 428],
            body,
            colour,
            DT_WORDBREAK | DT_NOPREFIX,
        );

        // The bottom bar: the owner with their GitHub picture, then links.
        let bar = CreateSolidBrush(BAR);
        FillRect(
            dc,
            &RECT {
                left: 0,
                top: px(BAR_TOP, s),
                right: client.right,
                bottom: client.bottom,
            },
            bar,
        );
        DeleteObject(bar);
        let line = CreateSolidBrush(EDGE);
        FillRect(
            dc,
            &RECT {
                left: 0,
                top: px(BAR_TOP, s),
                right: client.right,
                bottom: px(BAR_TOP, s) + px(1, s).max(1),
            },
            line,
        );
        DeleteObject(line);
        picture(dc, s, [LEFT, BAR_TOP + 12, LEFT + 32, BAR_TOP + 44]);
        let owner = if hovered(Target::Profile) {
            ACCENT
        } else {
            WORDS
        };
        text(
            dc,
            s,
            OWNER,
            [LEFT + 44, BAR_TOP + 10, RIGHT, BAR_TOP + 29],
            strong,
            owner,
            single,
        );
        text(
            dc,
            s,
            HANDLE,
            [LEFT + 44, BAR_TOP + 28, RIGHT, BAR_TOP + 46],
            small,
            MUTED,
            single,
        );
        for (target, name) in [(Target::GitHub, "GitHub"), (Target::Issues, "Report a bug")] {
            let rect = TARGETS
                .iter()
                .find(|(t, _)| *t == target)
                .map(|(_, r)| *r)
                .unwrap_or_default();
            let colour = if hovered(target) { WORDS } else { ACCENT };
            text(dc, s, name, rect, small, colour, single | DT_RIGHT);
        }
        text(
            dc,
            s,
            "|",
            [RIGHT - 104, BAR_TOP + 18, RIGHT - 92, BAR_TOP + 42],
            small,
            EDGE,
            single | DT_CENTER,
        );

        for f in [title, heading, body, strong, small] {
            DeleteObject(f);
        }
        BitBlt(screen, 0, 0, client.right, client.bottom, dc, 0, 0, SRCCOPY);
        SelectObject(dc, old_bitmap);
        DeleteObject(bitmap);
        DeleteDC(dc);
        EndPaint(hwnd, &ps);
    }
}
