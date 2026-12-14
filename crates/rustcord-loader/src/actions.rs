//! What Rustcord's buttons do.
//!
//! Every button is drawn by Rustcord (`ui`), with Discord's button lying
//! unseen under it for the click. A click handler is an
//! `Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>`, handed to Discord as a
//! static `Rc` box whose count never reaches zero (see `toggles`). Slow work
//! runs on its own thread, off Phoenix's UI thread.

use core::ffi::c_void;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use rustcord_shared::{log, paths};

use crate::modal::{self, Modal};
use crate::{anim, plugins, toggles};

/// The project's page.
const SOURCE: &str = "https://github.com/xyzMikah/Rustcord";
const SPONSORS: &str = "https://github.com/sponsors/xyzMikah";
/// GitHub's mark, white on clear, for "View Source Code".
pub const GITHUB_MARK: &str = "https://github.githubassets.com/favicons/favicon-dark.png";

/// What a new QuickCSS file says.
const QUICK_CSS: &str = "/* Rustcord QuickCSS.\n\
   Discord Phoenix has no CSS engine: only colour variables and corner radius\n\
   in :root can apply. Selectors such as .sidebar are ignored. */\n\
:root {\n}\n";

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    Relaunch,
    OpenFolder,
    OpenThemes,
    EditQuickCss,
    ViewSource,
    Donate,
    /// Later, or the restart popup's X.
    DismissRestart,
    /// A plugin card's cog or info icon: its settings popup.
    PluginSettings(usize),
    /// A plugin popup's X.
    ClosePopup,
    /// Unfolds or folds a choice's options in the open popup.
    Unfold,
    /// Reads the themes folder again and applies what is switched on.
    ReloadThemes,
    /// Picks an option of a choice: its flag and the option (false first).
    Choose(&'static str, bool),
    /// The Plugins page's "Show All" dropdown: unfolds or folds its options.
    UnfoldFilter,
    /// One of the plugin filter's options, by its place in `FILTERS`.
    SetFilter(usize),
    /// The plugin search field: starts or stops typing into it.
    FocusSearch,
    /// Anywhere on a popup's panel: keeps the scrim from closing it.
    Panel,
    NotificationLog,
    NotifySettings,
    ClearLog,
    /// MessageLogger: forgets every deleted and edited message.
    ClearMessageLogs,
    CheckUpdates,
    Import,
    Export,
    /// The ReadAll plugin's button in the server list.
    ReadAll,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Icon {
    /// A built-in Mana icon by name.
    Mana(&'static str),
    /// A picture from the web, round.
    Picture(&'static str),
}

/// Which clicks a button takes: those on the page, or those in a popup.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Scope {
    Page,
    Popup,
}

pub struct Action {
    pub id: &'static str,
    pub label: &'static str,
    pub icon: Option<Icon>,
    pub kind: Kind,
    pub scope: Scope,
}

const fn page(id: &'static str, label: &'static str, icon: Option<Icon>, kind: Kind) -> Action {
    Action {
        id,
        label,
        icon,
        kind,
        scope: Scope::Page,
    }
}

const fn popup(id: &'static str, label: &'static str, kind: Kind) -> Action {
    Action {
        id,
        label,
        icon: None,
        kind,
        scope: Scope::Popup,
    }
}

use Icon::{Mana, Picture};

/// Every button, so a click can name its action by position.
pub static ACTIONS: [Action; 32] = [
    page(
        "rc-qa-log",
        "Notification Log",
        Some(Mana("Transcript")),
        Kind::NotificationLog,
    ),
    page(
        "rc-qa-quickcss",
        "Edit QuickCSS",
        Some(Mana("PaintbrushThick")),
        Kind::EditQuickCss,
    ),
    page(
        "rc-qa-relaunch",
        "Relaunch Discord",
        Some(Mana("Retry")),
        Kind::Relaunch,
    ),
    page(
        "rc-qa-folder",
        "Open Settings Folder",
        Some(Mana("Folder")),
        Kind::OpenFolder,
    ),
    page(
        "rc-qa-source",
        "View Source Code",
        Some(Picture(GITHUB_MARK)),
        Kind::ViewSource,
    ),
    page(
        "rc-notify-settings",
        "Notification Settings",
        None,
        Kind::NotifySettings,
    ),
    page(
        "rc-notify-log",
        "View Notification Log",
        None,
        Kind::NotificationLog,
    ),
    page("rc-donate", "Donate", Some(Mana("Heart")), Kind::Donate),
    page(
        "rc-themes-folder",
        "Open Themes Folder",
        Some(Mana("Folder")),
        Kind::OpenThemes,
    ),
    page(
        "rc-themes-reload",
        "Reload Themes",
        Some(Mana("Refresh")),
        Kind::ReloadThemes,
    ),
    page(
        "rc-themes-quickcss",
        "Edit QuickCSS",
        Some(Mana("PaintbrushThick")),
        Kind::EditQuickCss,
    ),
    page(
        "rc-update-repo",
        "xyzMikah/Rustcord",
        None,
        Kind::ViewSource,
    ),
    page(
        "rc-update-check",
        "Check for Updates",
        None,
        Kind::CheckUpdates,
    ),
    page("rc-backup-import", "Import Settings", None, Kind::Import),
    page("rc-backup-export", "Export Settings", None, Kind::Export),
    // The restart popup.
    popup("rc-restart-now", "Restart now", Kind::Relaunch),
    popup("rc-restart-later", "Later!", Kind::DismissRestart),
    popup("rc-restart-close", "", Kind::DismissRestart),
    // The Plugins page.
    page("rc-plugins-restart", "Restart", None, Kind::Relaunch),
    page("rc-plugins-search", "", None, Kind::FocusSearch),
    page("rc-plugins-filter", "", None, Kind::UnfoldFilter),
    page("rc-plugin-0", "", None, Kind::PluginSettings(0)),
    page("rc-plugin-1", "", None, Kind::PluginSettings(1)),
    page("rc-plugin-2", "", None, Kind::PluginSettings(2)),
    page("rc-plugin-3", "", None, Kind::PluginSettings(3)),
    page("rc-read-all", "Read All", None, Kind::ReadAll),
    // A plugin's settings popup.
    popup("rc-popup-close", "", Kind::ClosePopup),
    popup("rc-popup-unfold", "", Kind::Unfold),
    popup("rc-popup-panel", "", Kind::Panel),
    // The notification popups.
    popup("rc-log-clear", "Clear Log", Kind::ClearLog),
    // MessageLogger's settings.
    popup("rc-ml-clear-all", "Clear All History", Kind::ClearMessageLogs),
    page("rc-update-restart", "Restart Discord", None, Kind::Relaunch),
];

/// The options of PinDMs' Pin Order, by position; looked up by `choose`.
pub static CHOICES: [Action; 7] = [
    popup(
        "rc-choose-pinorder-0",
        "",
        Kind::Choose("plugins.PinDMs.pinOrder", false),
    ),
    popup(
        "rc-choose-pinorder-1",
        "",
        Kind::Choose("plugins.PinDMs.pinOrder", true),
    ),
    page("rc-filter-0", "", None, Kind::SetFilter(0)),
    page("rc-filter-1", "", None, Kind::SetFilter(1)),
    page("rc-filter-2", "", None, Kind::SetFilter(2)),
    page("rc-filter-3", "", None, Kind::SetFilter(3)),
    page("rc-filter-4", "", None, Kind::SetFilter(4)),
];

/// The plugin filter's option `n`.
pub fn filter_option(n: usize) -> Option<&'static Action> {
    CHOICES.iter().find(|a| a.kind == Kind::SetFilter(n))
}

fn every() -> impl Iterator<Item = &'static Action> {
    ACTIONS.iter().chain(CHOICES.iter())
}

pub fn find(id: &str) -> Option<&'static Action> {
    every().find(|a| a.id == id)
}

/// The action that picks option `option` of the choice `key`.
pub fn choose(key: &str, option: bool) -> Option<&'static Action> {
    CHOICES
        .iter()
        .find(|a| matches!(a.kind, Kind::Choose(k, o) if k == key && o == option))
}

const COUNT: usize = ACTIONS.len() + CHOICES.len();

/// An `Rc` allocation: the counts, then which action.
#[repr(C)]
struct RcBox {
    strong: AtomicUsize,
    weak: AtomicUsize,
    index: AtomicUsize,
}

static BOXES: [RcBox; COUNT] = {
    let mut boxes = [const {
        RcBox {
            strong: AtomicUsize::new(1 << 62),
            weak: AtomicUsize::new(1),
            index: AtomicUsize::new(0),
        }
    }; COUNT];
    let mut n = 0;
    while n < COUNT {
        boxes[n].index = AtomicUsize::new(n);
        n += 1;
    }
    boxes
};

/// When each button was last clicked, for its springy press.
static PRESSED: [AtomicU64; COUNT] = [const { AtomicU64::new(0) }; COUNT];

/// A `dyn Fn` vtable: drop, size, align, then `call_once`, `call_mut`, `call`.
#[repr(C)]
pub struct Vtable {
    drop: unsafe extern "C" fn(*mut u8),
    size: usize,
    align: usize,
    calls: [unsafe extern "C" fn(*const AtomicUsize, *const c_void, *mut c_void, *mut c_void); 3],
}

pub static VTABLE: Vtable = Vtable {
    drop: drop_nothing,
    size: size_of::<usize>(),
    align: align_of::<usize>(),
    calls: [clicked, clicked, clicked],
};

fn position(action: &Action) -> Option<usize> {
    every().position(|a| a.id == action.id)
}

/// The `Rc` to give the button for `action`.
pub fn handler(action: &Action) -> Option<*const c_void> {
    Some(core::ptr::from_ref(BOXES.get(position(action)?)?).cast())
}

/// How far the button is still pushed in by its last click: 1 at the click,
/// springing back to 0.
pub fn pressed(action: &Action) -> f32 {
    position(action)
        .and_then(|n| PRESSED.get(n))
        .map_or(0.0, |at| anim::press(at.load(Relaxed)))
}

unsafe extern "C" fn drop_nothing(_: *mut u8) {}

/// `data` is the box's value; the event, window and app follow.
unsafe extern "C" fn clicked(
    data: *const AtomicUsize,
    _event: *const c_void,
    _window: *mut c_void,
    app: *mut c_void,
) {
    // SAFETY: `data` points at the `index` of one of `BOXES`.
    let index = unsafe { (*data).load(Relaxed) };
    let Some(action) = every().nth(index) else {
        return;
    };
    // The page under a popup takes no clicks, and a popup's buttons only
    // while it is open.
    let allowed = match action.scope {
        Scope::Page => modal::page_clickable(),
        Scope::Popup => modal::current().is_some(),
    };
    if !allowed {
        crate::log_later(format!(
            "event=button.ignored id={} reason=popup",
            action.id
        ));
        return;
    }
    // Any of the open popup's own buttons: the click was inside it.
    if action.scope == Scope::Popup {
        modal::panel_clicked();
    }
    match action.kind {
        Kind::Panel => return modal::panel_clicked(),
        Kind::Unfold
        | Kind::Choose(..)
        | Kind::UnfoldFilter
        | Kind::SetFilter(_)
        | Kind::FocusSearch => {
            modal::list_clicked();
        }
        // Options float over the other controls: those wait until they fold
        // away, which the click around them does.
        _ if modal::list_in_the_way() => {
            crate::log_later(format!(
                "event=button.ignored id={} reason=menu_open",
                action.id
            ));
            return;
        }
        _ => {}
    }
    crate::log_later(format!("event=button.click id={}", action.id));
    if let Some(at) = PRESSED.get(index) {
        at.store(anim::now(), Relaxed);
    }
    anim::run(anim::PRESS_MS + 20);
    match action.kind {
        Kind::DismissRestart => toggles::dismiss(),
        Kind::PluginSettings(n) => modal::open(Modal::Plugin(n)),
        Kind::NotificationLog => modal::open(Modal::NotificationLog),
        Kind::NotifySettings => modal::open(Modal::NotifySettings),
        Kind::ClearLog => crate::notify::clear(),
        Kind::ClearMessageLogs => plugins::inbuilt::message_logger::clear_all(),
        Kind::CheckUpdates => crate::updater::check_now(),
        // SAFETY: the click handler's own `&mut App`, on the UI thread.
        Kind::ReadAll => unsafe { plugins::inbuilt::read_all::run(app) },
        Kind::Import => crate::backup::import(),
        Kind::Export => crate::backup::export(),
        Kind::ClosePopup => modal::close(),
        Kind::Unfold => modal::set_choosing(!modal::choosing()),
        Kind::Choose(key, option) => {
            toggles::set(key, option);
            modal::set_choosing(false);
        }
        Kind::UnfoldFilter => modal::toggle_menu(modal::Menu::Filter),
        Kind::SetFilter(n) => {
            plugins::set_filter(n);
            modal::set_menu(modal::Menu::None);
        }
        Kind::FocusSearch => modal::toggle_menu(modal::Menu::Search),
        #[cfg(windows)]
        Kind::ReloadThemes => crate::themes::refresh_later(),
        Kind::Panel => {}
        #[cfg(windows)]
        kind => {
            std::thread::spawn(move || run(kind));
        }
        #[cfg(not(windows))]
        _ => {}
    }
}

#[cfg(windows)]
fn run(kind: Kind) {
    use std::os::windows::process::CommandExt;
    use std::process::Command;

    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let result = match kind {
        Kind::DismissRestart
        | Kind::PluginSettings(_)
        | Kind::ClosePopup
        | Kind::Unfold
        | Kind::Choose(..)
        | Kind::UnfoldFilter
        | Kind::SetFilter(_)
        | Kind::FocusSearch
        | Kind::ReloadThemes
        | Kind::Panel
        | Kind::NotificationLog
        | Kind::NotifySettings
        | Kind::ClearLog
        | Kind::ClearMessageLogs
        | Kind::CheckUpdates
        | Kind::Import
        | Kind::Export
        | Kind::ReadAll => return,
        Kind::EditQuickCss => edit_quick_css(),
        Kind::OpenThemes => {
            let themes = paths::data_dir().join("themes");
            std::fs::create_dir_all(&themes)
                .and_then(|()| Command::new("explorer").arg(&themes).spawn().map(drop))
        }
        Kind::Donate => Command::new("explorer").arg(SPONSORS).spawn().map(drop),
        Kind::OpenFolder => Command::new("explorer")
            .arg(paths::data_dir())
            .spawn()
            .map(drop),
        Kind::ViewSource => Command::new("explorer").arg(SOURCE).spawn().map(drop),
        Kind::Relaunch => {
            let Some(discord) = paths::discord_dir() else {
                return;
            };
            // Phoenix allows one instance, so the next one waits for this one.
            let launcher = discord
                .join("Discord.exe")
                .display()
                .to_string()
                .replace('\'', "''");
            let script = format!(
                "Wait-Process -Id {} -ErrorAction SilentlyContinue; Start-Process -FilePath '{launcher}'",
                std::process::id()
            );
            Command::new("powershell")
                .args(["-NoProfile", "-NonInteractive", "-Command", &script])
                .creation_flags(CREATE_NO_WINDOW)
                .spawn()
                .map(|_| std::process::exit(0))
        }
    };
    if let Err(e) = result {
        log::append_loader(&format!("event=button.failed error={e}"));
    }
}

/// Opens `quickCss.css` in Notepad, creating it first: `.css` may have no
/// program associated with it.
#[cfg(windows)]
fn edit_quick_css() -> std::io::Result<()> {
    use std::io::Write;

    let dir = paths::data_dir();
    std::fs::create_dir_all(&dir)?;
    let file = dir.join("quickCss.css");
    match std::fs::File::create_new(&file) {
        Ok(mut new) => new.write_all(QUICK_CSS.as_bytes())?,
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e),
    }
    std::process::Command::new("notepad")
        .arg(file)
        .spawn()
        .map(drop)
}
