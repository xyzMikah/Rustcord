//! The one popup that can be open over a Rustcord page: Vencord's restart
//! prompt, or a plugin's settings. While one is open, clicks on the page
//! under it do nothing; a click on the dimmed page or Escape closes it.

use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};

use crate::{anim, redraw, toggles};

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Modal {
    /// "Restart Required": X, Later!, Restart now.
    Restart,
    /// The settings of `plugins::PLUGINS[n]`.
    Plugin(usize),
    /// Rustcord's notifications, newest first.
    NotificationLog,
    /// The Notification Settings switches.
    NotifySettings,
}

const LOG: u8 = 254;
const NOTIFY_SETTINGS: u8 = 253;

/// 0 none, 1 restart, `2 + n` plugin `n`.
static OPEN: AtomicU8 = AtomicU8::new(0);
/// The popup last open, drawn while it fades out.
static LAST: AtomicU8 = AtomicU8::new(0);
static OPENED_AT: AtomicU64 = AtomicU64::new(0);
static CLOSED_AT: AtomicU64 = AtomicU64::new(0);
/// The menu open, if any (`Menu`): a choice's options in the popup, the
/// plugin filter's options, or the plugin search taking keys.
static MENU: AtomicU8 = AtomicU8::new(0);

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(u8)]
pub enum Menu {
    None = 0,
    /// The open popup's choice, unfolded.
    Choice = 1,
    /// The Plugins page's "Show All" options.
    Filter = 2,
    /// The Plugins page's search field, typing.
    Search = 3,
}
/// When the panel itself was last clicked, and the dimmed page around it.
static PANEL_AT: AtomicU64 = AtomicU64::new(0);
/// When the open choice's box or one of its options was last clicked, and
/// when its list last folded away.
static LIST_AT: AtomicU64 = AtomicU64::new(0);
static FOLDED_AT: AtomicU64 = AtomicU64::new(0);

/// Discord hands one click to every one of Rustcord's buttons under the
/// pointer, in no promised order. Clicks on the panel and on the scrim under
/// it that land this close together are the same click.
const SAME_CLICK_MS: u64 = 40;

fn decode(code: u8) -> Option<Modal> {
    match code {
        0 => None,
        1 => Some(Modal::Restart),
        LOG => Some(Modal::NotificationLog),
        NOTIFY_SETTINGS => Some(Modal::NotifySettings),
        n => Some(Modal::Plugin(usize::from(n - 2))),
    }
}

pub fn current() -> Option<Modal> {
    decode(OPEN.load(Relaxed))
}

/// The popup to draw and how far it is shown, 0 to 1: the open one fading
/// and growing in, or the one just closed fading out.
pub fn shown() -> Option<(Modal, f32, bool)> {
    if let Some(open) = current() {
        let t = anim::ease_out(OPENED_AT.load(Relaxed), anim::POPUP_IN_MS);
        return Some((open, t, true));
    }
    let closed = CLOSED_AT.load(Relaxed);
    let gone = anim::ease_out(closed, anim::POPUP_OUT_MS);
    if closed == 0 || gone >= 1.0 {
        return None;
    }
    decode(LAST.load(Relaxed)).map(|last| (last, 1.0 - gone, false))
}

pub fn open(modal: Modal) {
    let code = match modal {
        Modal::Restart => 1,
        Modal::Plugin(n) => 2 + n as u8,
        Modal::NotificationLog => LOG,
        Modal::NotifySettings => NOTIFY_SETTINGS,
    };
    set_menu(Menu::None);
    OPENED_AT.store(anim::now(), Relaxed);
    LAST.store(code, Relaxed);
    OPEN.store(code, Relaxed);
    anim::run(anim::POPUP_IN_MS + 20);
}

/// Whether the page under the popups takes clicks now: not while one is open,
/// nor from the very click that closed one.
pub fn page_clickable() -> bool {
    current().is_none() && anim::now().saturating_sub(CLOSED_AT.load(Relaxed)) > SAME_CLICK_MS
}

pub fn close() {
    if OPEN.swap(0, Relaxed) == 0 {
        return;
    }
    CLOSED_AT.store(anim::now(), Relaxed);
    set_menu(Menu::None);
    anim::run(anim::POPUP_OUT_MS + 20);
}

/// Closes the open popup as its X does: the restart prompt stays away.
pub fn dismiss() {
    if menu() != Menu::None {
        return set_menu(Menu::None);
    }
    match current() {
        Some(Modal::Restart) => toggles::dismiss(),
        Some(Modal::Plugin(_) | Modal::NotificationLog | Modal::NotifySettings) => close(),
        None => {}
    }
}

/// A click somewhere on the panel. With a choice's options unfolded, a
/// click anywhere but the box or the options folds them away straight away.
pub fn panel_clicked() {
    PANEL_AT.store(anim::now(), Relaxed);
}

/// A click on the choice's box or one of its options.
pub fn list_clicked() {
    LIST_AT.store(anim::now(), Relaxed);
}

/// Whether other controls ignore a click now: while a menu's options float
/// over them, and from the click that folded them away. Typing in the search
/// field does not stand in the way; a click elsewhere just ends it.
pub fn list_in_the_way() -> bool {
    matches!(menu(), Menu::Choice | Menu::Filter)
        || anim::now().saturating_sub(FOLDED_AT.load(Relaxed)) <= SAME_CLICK_MS
}

pub fn menu() -> Menu {
    match MENU.load(Relaxed) {
        1 => Menu::Choice,
        2 => Menu::Filter,
        3 => Menu::Search,
        _ => Menu::None,
    }
}

pub fn choosing() -> bool {
    menu() == Menu::Choice
}

pub fn set_choosing(on: bool) {
    set_menu(if on { Menu::Choice } else { Menu::None });
}

/// Opens `menu`, or closes the one open with `Menu::None`.
pub fn set_menu(menu: Menu) {
    let was = MENU.swap(menu as u8, Relaxed);
    if was != Menu::None as u8 && menu == Menu::None {
        FOLDED_AT.store(anim::now(), Relaxed);
    }
    if was != menu as u8 {
        redraw::all_windows();
    }
}

/// Opens `menu`, or closes it when it is the one open.
pub fn toggle_menu(menu: Menu) {
    set_menu(if self::menu() == menu {
        Menu::None
    } else {
        menu
    });
}

/// Escape closes the open popup instead of reaching Discord, which would
/// close all of Settings. A keyboard hook on the UI thread sees the key
/// before GPUI does; it is set on the first render.
#[cfg(windows)]
pub fn hook_escape() {
    use std::sync::Once;
    use windows_sys::Win32::System::Threading::GetCurrentThreadId;
    use windows_sys::Win32::UI::WindowsAndMessaging::{SetWindowsHookExW, WH_KEYBOARD, WH_MOUSE};
    static HOOK: Once = Once::new();
    HOOK.call_once(|| {
        // SAFETY: a thread hook on the calling (UI) thread; the procedure is
        // a plain function that lives as long as the module.
        unsafe {
            SetWindowsHookExW(
                WH_KEYBOARD,
                Some(on_key),
                core::ptr::null_mut(),
                GetCurrentThreadId(),
            );
            SetWindowsHookExW(
                WH_MOUSE,
                Some(on_mouse),
                core::ptr::null_mut(),
                GetCurrentThreadId(),
            );
        }
    });
}

#[cfg(not(windows))]
pub fn hook_escape() {}

/// When the left button last went down in Phoenix's windows.
static DOWN_AT: AtomicU64 = AtomicU64::new(0);

/// Every click in Phoenix's windows, before GPUI sees it. With a popup or a
/// menu open, a click that none of its own buttons took closes it: the
/// buttons run as GPUI handles the release, so the check comes just after.
/// Drawing nothing, this costs nothing per frame, unlike a click-catching
/// button over the whole window.
#[cfg(windows)]
unsafe extern "system" fn on_mouse(code: i32, message: usize, info: isize) -> isize {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, HC_ACTION, WM_LBUTTONDOWN, WM_LBUTTONUP,
    };
    if code == HC_ACTION as i32 {
        match message as u32 {
            WM_LBUTTONDOWN => DOWN_AT.store(anim::now(), Relaxed),
            WM_LBUTTONUP if current().is_some() || menu() != Menu::None => after_click(),
            _ => {}
        }
    }
    // SAFETY: passes the event on unchanged.
    unsafe { CallNextHookEx(core::ptr::null_mut(), code, message, info) }
}

/// How long after the release its buttons have surely run.
const AFTER_CLICK_MS: u64 = 15;

fn after_click() {
    let down = DOWN_AT.load(Relaxed);
    // As things stood before this click's buttons ran.
    let had_menu = menu() != Menu::None;
    let _ = std::thread::Builder::new()
        .name("rustcord-outside".into())
        .spawn(move || {
            std::thread::sleep(std::time::Duration::from_millis(AFTER_CLICK_MS));
            if LIST_AT.load(Relaxed) >= down {
                // On a menu, its box or one of its options: theirs to handle.
                return;
            }
            if had_menu {
                // A menu folds first; the popup under it stays.
                set_menu(Menu::None);
            } else if current().is_some() && PANEL_AT.load(Relaxed) < down {
                rustcord_shared::log::append_loader("event=popup.dismissed reason=outside");
                dismiss();
            }
        });
}

/// The Escape press the hook swallowed, so its release is swallowed too.
#[cfg(windows)]
static SWALLOWED: AtomicBool = AtomicBool::new(false);

#[cfg(windows)]
unsafe extern "system" fn on_key(code: i32, key: usize, flags: isize) -> isize {
    /// `VK_ESCAPE`.
    const VK_ESCAPE: usize = 0x1B;
    use windows_sys::Win32::UI::WindowsAndMessaging::{CallNextHookEx, HC_ACTION};
    if code == HC_ACTION as i32 {
        // Bit 31: the key is going up.
        let up = flags & (1 << 31) != 0;
        if key == VK_ESCAPE {
            if !up && (current().is_some() || menu() != Menu::None) {
                SWALLOWED.store(true, Relaxed);
                dismiss();
                return 1;
            }
            if up && SWALLOWED.swap(false, Relaxed) {
                return 1;
            }
        } else if menu() == Menu::Search && crate::plugins::typed(key, flags, up) {
            return 1;
        }
    }
    // SAFETY: passes the event on unchanged.
    unsafe { CallNextHookEx(core::ptr::null_mut(), code, key, flags) }
}
