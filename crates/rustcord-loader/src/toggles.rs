//! The state behind every Rustcord switch (the pages', each plugin's own and
//! its settings'), their click handler, and when to ask for a restart.
//!
//! A handler is an `Rc<dyn Fn(&ClickEvent, &mut Window, &mut App)>`. Rustcord
//! hands Discord static `Rc` boxes whose strong count starts so high that it
//! never reaches zero, so nothing is ever freed through Discord's allocator.
//!
//! Restart, as Vencord does it:
//! - A page switch with `restartRequired` opens the "Restart Required" popup.
//!   It comes once: after Later or X it stays away for the session.
//! - A plugin that needs a restart shows the Plugins page's banner for as
//!   long as some plugin differs from how Discord started.

use std::sync::atomic::{AtomicU8, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use rustcord_shared::{config, log};

use crate::modal::{self, Modal};
use crate::pages::{Block, TABS};
use crate::plugins::{PLUGINS, Setting};
use crate::{anim, redraw};

/// An `Rc` allocation: the counts, then the value the handler reads.
#[repr(C)]
pub struct RcBox {
    strong: AtomicUsize,
    weak: AtomicUsize,
    /// Which switch, in `all()` order.
    index: AtomicUsize,
}

/// A `dyn Fn` vtable: drop, size, align, then `call_once`, `call_mut`, `call`.
#[repr(C)]
pub struct Vtable {
    drop: unsafe extern "C" fn(*mut u8),
    size: usize,
    align: usize,
    calls: [unsafe extern "C" fn(*const AtomicUsize); 3],
}

const MAX: usize = 48;

static BOXES: [RcBox; MAX] = {
    let mut boxes = [const {
        RcBox {
            strong: AtomicUsize::new(1 << 62),
            weak: AtomicUsize::new(1),
            index: AtomicUsize::new(0),
        }
    }; MAX];
    let mut n = 0;
    while n < MAX {
        boxes[n].index = AtomicUsize::new(n);
        n += 1;
    }
    boxes
};

pub static VTABLE: Vtable = Vtable {
    drop: drop_nothing,
    size: size_of::<usize>(),
    align: align_of::<usize>(),
    calls: [clicked, clicked, clicked],
};

#[derive(Clone, Copy, PartialEq, Eq)]
enum Restart {
    No,
    /// A page switch: the popup.
    Popup,
    /// A plugin: the Plugins page's banner.
    Plugins,
}

/// Where a switch lives, for what clicks it takes while a popup is open.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Home {
    Page,
    /// In plugin `n`'s settings popup.
    PluginSettings(usize),
    /// In the Notification Settings popup.
    NotifySettings,
}

/// The Notification Settings popup's switches: key, title, description.
pub const NOTIFY_SWITCHES: [(&str, &str, &str); 2] = [
    (
        "rc.notify.show",
        "Show notifications",
        "Show Rustcord's notifications, such as updates, in Windows' notification area",
    ),
    (
        "rc.notify.log",
        "Keep a notification log",
        "Keep Rustcord's notifications in the Notification Log",
    ),
];

#[derive(Clone, Copy)]
struct Def {
    id: &'static str,
    restart: Restart,
    home: Home,
}

/// Every switch: the pages' in page order, then each plugin's own switch and
/// its settings' switches and choices.
fn all() -> impl Iterator<Item = Def> {
    let pages = TABS.iter().flat_map(|t| t.blocks).flat_map(|b| {
        let ids: Vec<Def> = match b {
            Block::Switch(s) => vec![Def {
                id: s.id,
                restart: if s.restart {
                    Restart::Popup
                } else {
                    Restart::No
                },
                home: Home::Page,
            }],
            _ => Vec::new(),
        };
        ids
    });
    let plugins = PLUGINS.iter().enumerate().flat_map(|(n, p)| {
        let own = Def {
            id: p.enabled,
            restart: if p.restart {
                Restart::Plugins
            } else {
                Restart::No
            },
            home: Home::Page,
        };
        let settings = p.settings.iter().filter_map(move |s| match s {
            Setting::Choice { key, .. } | Setting::Switch { key, .. } => Some(Def {
                id: key,
                restart: Restart::No,
                home: Home::PluginSettings(n),
            }),
            Setting::Button { .. } => None,
        });
        core::iter::once(own).chain(settings)
    });
    let notify = NOTIFY_SWITCHES.iter().map(|(id, ..)| Def {
        id,
        restart: Restart::No,
        home: Home::NotifySettings,
    });
    let plugins = plugins.chain(notify);
    // Last, as the themes folder can change while Discord runs.
    let themes = crate::pages::theme_cards().iter().map(|c| Def {
        id: c.id,
        restart: Restart::No,
        home: Home::Page,
    });
    pages.chain(plugins).chain(themes)
}

static FLAGS: OnceLock<Mutex<config::Flags>> = OnceLock::new();
/// The switches as Discord started with them.
static STARTED: OnceLock<config::Flags> = OnceLock::new();
/// When each switch last changed, in `anim::now()` time; 0 for never.
static CHANGED: [AtomicU64; MAX] = [const { AtomicU64::new(0) }; MAX];
/// Where each knob was when it last changed, as `f32` bits: a click while it
/// is still moving turns it round from there rather than from the far end.
static FROM: [AtomicU32; MAX] = [const { AtomicU32::new(0) }; MAX];

/// The restart popup: not yet asked for, asked, put away.
const UNASKED: u8 = 0;
const ASKED: u8 = 1;
const DISMISSED: u8 = 2;
static POPUP: AtomicU8 = AtomicU8::new(UNASKED);

pub fn load() {
    let flags = config::read(&config::path());
    let _ = STARTED.set(flags.clone());
    let _ = FLAGS.set(Mutex::new(flags));
}

/// Rustcord's two own themes.
const MAIN_THEMES: (&str, &str) = ("themes.rustcord-red", "themes.rustcord-blue");

fn value(flags: &config::Flags, id: &str) -> bool {
    flags.get(id).copied().unwrap_or(DEFAULT_ON.contains(&id))
}

/// The switches on before they are ever set: Rustcord's own theme, so a
/// fresh install looks like Rustcord, and updates and notifications, as
/// Vencord's are; and CleanURLs, so links are always cleaned.
const DEFAULT_ON: [&str; 8] = [
    "themes.rustcord-red",
    "plugins.CleanURLs.enabled",
    "plugins.MessageLogger.logDeletes",
    "plugins.MessageLogger.logEdits",
    "rc.autoUpdate",
    "rc.updateNotify",
    "rc.notify.show",
    "rc.notify.log",
];

/// Replaces every switch, as Import Settings does.
pub fn replace_all(flags: config::Flags) {
    if let Some(Ok(mut now)) = FLAGS.get().map(Mutex::lock) {
        *now = flags;
    }
    redraw::all_windows();
}

/// A switch's saved value.
pub fn get(id: &str) -> bool {
    FLAGS
        .get()
        .and_then(|f| f.lock().ok())
        .is_some_and(|f| value(&f, id))
}

/// Sets a value outright, as a choice's option does.
pub fn set(id: &str, on: bool) {
    let Some(Ok(mut flags)) = FLAGS.get().map(Mutex::lock) else {
        return;
    };
    flags.insert(id.to_owned(), on);
    save(&flags);
    drop(flags);
    redraw::all_windows();
}

/// Saves from a thread of its own, in click order: a click never waits on
/// the disk.
fn save_later(flags: config::Flags) {
    use std::sync::mpsc::{Sender, channel};
    static QUEUE: Mutex<Option<Sender<config::Flags>>> = Mutex::new(None);
    let Ok(mut queue) = QUEUE.lock() else {
        return save(&flags);
    };
    let sender = queue.get_or_insert_with(|| {
        let (sender, saves) = channel::<config::Flags>();
        let _ = std::thread::Builder::new()
            .name("rustcord-save".into())
            .spawn(move || {
                for flags in saves {
                    save(&flags);
                }
            });
        sender
    });
    if let Err(unsent) = sender.send(flags) {
        save(&unsent.0);
    }
}

fn save(flags: &config::Flags) {
    if let Err(e) = config::write(&config::path(), flags) {
        log::append_loader(&format!("event=settings.save_failed error={e}"));
    }
}

/// A switch as it is drawn now.
pub struct State {
    /// Where the knob is: 0 off, 1 on, settling between and never past.
    pub position: f32,
    /// The `Rc` to give its button.
    pub handler: *const RcBox,
}

pub fn state(id: &str) -> Option<State> {
    let index = all().position(|d| d.id == id)?;
    Some(State {
        position: position(index, get(id)),
        handler: BOXES.get(index)?,
    })
}

/// Where switch `index`'s knob is now, heading for `checked`.
fn position(index: usize, checked: bool) -> f32 {
    let to = if checked { 1.0 } else { 0.0 };
    let (Some(at), Some(from)) = (CHANGED.get(index), FROM.get(index)) else {
        return to;
    };
    let since = at.load(Relaxed);
    if since == 0 {
        return to;
    }
    let from = f32::from_bits(from.load(Relaxed));
    let moved = anim::settle(since, anim::MOTION_MS);
    if moved >= 1.0 {
        return to;
    }
    from + (to - from) * moved
}

/// Whether some switch of this kind differs from how Discord started.
fn differs(kind: Restart) -> bool {
    let (Some(started), Some(Ok(flags))) = (STARTED.get(), FLAGS.get().map(Mutex::lock)) else {
        return false;
    };
    all()
        .filter(|d| d.restart == kind)
        .any(|d| value(&flags, d.id) != value(started, d.id))
}

/// The Plugins page's "Restart required!" banner.
pub fn plugins_need_restart() -> bool {
    differs(Restart::Plugins)
}

/// Later, or the popup's X.
pub fn dismiss() {
    POPUP.store(DISMISSED, Relaxed);
    modal::close();
}

unsafe extern "C" fn drop_nothing(_: *mut u8) {}

/// `data` is the box's value; the event, window and app follow and are unused.
unsafe extern "C" fn clicked(data: *const AtomicUsize) {
    // SAFETY: `data` points at the `index` of one of `BOXES`.
    let index = unsafe { (*data).load(Relaxed) };
    let Some(def) = all().nth(index) else {
        return;
    };
    // A switch in the open popup: the click was inside it, so it stays.
    if matches!((modal::current(), def.home), (Some(Modal::Plugin(open)), Home::PluginSettings(n)) if open == n)
        || matches!(
            (modal::current(), def.home),
            (Some(Modal::NotifySettings), Home::NotifySettings)
        )
    {
        modal::panel_clicked();
    }
    // The page under a popup takes no clicks.
    let allowed = match (modal::current(), def.home) {
        (None, Home::Page) => modal::page_clickable() && !modal::list_in_the_way(),
        (Some(Modal::Plugin(open)), Home::PluginSettings(n)) => {
            open == n && !modal::list_in_the_way()
        }
        (Some(Modal::NotifySettings), Home::NotifySettings) => true,
        _ => false,
    };
    if !allowed {
        crate::log_later(format!("event=switch.ignored id={}", def.id));
        return;
    }
    let Some(Ok(mut flags)) = FLAGS.get().map(Mutex::lock) else {
        return;
    };
    let was = value(&flags, def.id);
    let checked = !was;
    flags.insert(def.id.to_owned(), checked);
    // Rustcord Red and Rustcord Blue: one at a time.
    if checked {
        for (a, b) in [MAIN_THEMES, (MAIN_THEMES.1, MAIN_THEMES.0)] {
            if def.id == a {
                flags.insert(b.to_owned(), false);
            }
        }
    }
    save_later(flags.clone());
    drop(flags);
    if let (Some(at), Some(from)) = (CHANGED.get(index), FROM.get(index)) {
        from.store(position(index, was).to_bits(), Relaxed);
        at.store(anim::now(), Relaxed);
    }
    anim::run(anim::MOTION_MS + 20);
    #[cfg(windows)]
    match def.id {
        id if id.starts_with(crate::themes::PREFIX) => crate::themes::refresh_later(),
        "rc.quickCss" | "rc.transparent" => crate::themes::refresh_later(),
        "rc.disableAnalytics" => {
            let _ = std::thread::Builder::new().spawn(move || crate::analytics::set(checked));
        }
        "rc.nativeTitleBar" => crate::window::refresh_frame(),
        _ => {}
    }
    if def.restart == Restart::Popup
        && differs(Restart::Popup)
        && POPUP
            .compare_exchange(UNASKED, ASKED, Relaxed, Relaxed)
            .is_ok()
    {
        modal::open(Modal::Restart);
    }
}
