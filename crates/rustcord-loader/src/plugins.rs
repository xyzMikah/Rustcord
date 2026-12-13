//! Rustcord's plugins: what the Plugins page lists and what their settings
//! popups hold, after Vencord's `definePlugin` and `definePluginSettings`.
//!
//! State lives in the settings file as `plugins.<Name>.<key>` flags. A choice
//! between two options is one flag: off is the first option, on the second.
//!
//! PinDMs (after Vencord's `src/plugins/pinDms`, GPL-3.0-or-later) is the
//! first. Its page entry and settings work; pinning in the DM list itself
//! needs Phoenix's DM list and DM context menu, which are not hooked yet.

use std::sync::atomic::{AtomicU8, Ordering::Relaxed};
use std::sync::{Mutex, OnceLock};

use crate::redraw;

pub struct Plugin {
    pub name: &'static str,
    pub description: &'static str,
    /// `plugins.<Name>.enabled`.
    pub enabled: &'static str,
    /// Vencord restarts for plugins that patch Discord's code; so does
    /// Rustcord for plugins that hook Phoenix's.
    pub restart: bool,
    pub settings: &'static [Setting],
    /// Who made it, shown on its card and in its popup.
    pub authors: &'static [crate::pages::Author],
    /// A user plugin, from the user's own folder, rather than one Rustcord
    /// ships.
    pub user: bool,
    /// The card's description: two lines at most, with an ellipsis, computed
    /// once. Phoenix's text cannot clamp, so it is cut here.
    short: OnceLock<&'static str>,
}

impl Plugin {
    /// The description a card shows: its first two lines with an ellipsis.
    pub fn short(&'static self) -> &'static str {
        self.short.get_or_init(|| clamp_two_lines(self.description))
    }
}

/// Number of characters that fit two lines of a half-width card at 14 pixels.
const SHORT_BUDGET: usize = 84;

fn clamp_two_lines(text: &'static str) -> &'static str {
    if text.chars().count() <= SHORT_BUDGET {
        return text;
    }
    let cut = text
        .char_indices()
        .nth(SHORT_BUDGET)
        .map_or(text.len(), |(at, _)| at);
    let head = text[..cut]
        .rsplit_once(' ')
        .map_or(&text[..cut], |(head, _)| head);
    Box::leak(format!("{}\u{2026}", head.trim_end()).into_boxed_str())
}

pub enum Setting {
    /// `OptionType.SELECT` with two options.
    Choice {
        key: &'static str,
        title: &'static str,
        description: &'static str,
        options: [&'static str; 2],
    },
    /// `OptionType.BOOLEAN`.
    Switch {
        key: &'static str,
        title: &'static str,
        description: &'static str,
    },
}

pub static PLUGINS: [Plugin; 1] = [Plugin {
    name: "PinDMs",
    description: "Allows you to pin private channels to the top of your DM list. To pin/unpin or re-order pins, right click DMs",
    enabled: "plugins.PinDMs.enabled",
    restart: false,
    settings: &[
        Setting::Choice {
            key: "plugins.PinDMs.pinOrder",
            title: "Pin Order",
            description: "Which order should pinned DMs be displayed in?",
            options: [
                "Most recent message",
                "Custom (right click channels to reorder)",
            ],
        },
        Setting::Switch {
            key: "plugins.PinDMs.canCollapseDmSection",
            title: "Can Collapse DM Section",
            description: "Allow uncategorised DMs section to be collapsable",
        },
    ],
    authors: &[crate::pages::MK],
    user: false,
    short: OnceLock::new(),
}];

/// Vencord's plugin filter.
static FILTER: AtomicU8 = AtomicU8::new(0);
pub const FILTERS: [&str; 5] = [
    "Show All",
    "Show Enabled",
    "Show Disabled",
    "Show User Plugins",
    "Show Built-in",
];

pub fn filter() -> usize {
    usize::from(FILTER.load(Relaxed)) % FILTERS.len()
}

pub fn filter_label() -> &'static str {
    FILTERS[filter()]
}

pub fn set_filter(n: usize) {
    FILTER.store((n % FILTERS.len()) as u8, Relaxed);
    redraw::all_windows();
}

/// Whether a plugin passes the filter and the search.
pub fn shown(plugin: &Plugin, enabled: bool) -> bool {
    let by_filter = match filter() {
        1 => enabled,
        2 => !enabled,
        3 => plugin.user,
        4 => !plugin.user,
        _ => true,
    };
    by_filter && matches(plugin)
}

// --- Search -------------------------------------------------------------------

/// What is typed in the search field.
static QUERY: Mutex<String> = Mutex::new(String::new());
/// The query as drawn: leaked once per change, as the text element wants a
/// string that outlives the frame.
static DRAWN: Mutex<(String, &'static str)> = Mutex::new((String::new(), ""));
const LONGEST: usize = 64;

/// The search as typed, for the field.
pub fn query() -> &'static str {
    let query = QUERY.lock().map(|q| q.clone()).unwrap_or_default();
    let Ok(mut drawn) = DRAWN.lock() else {
        return "";
    };
    if drawn.0 != query {
        let leaked: &'static str = Box::leak(query.clone().into_boxed_str());
        *drawn = (query, leaked);
    }
    drawn.1
}

/// Whether the plugin's name or description holds every word searched for,
/// in any case.
fn matches(plugin: &Plugin) -> bool {
    let query = QUERY.lock().map(|q| q.to_lowercase()).unwrap_or_default();
    let haystack = format!("{} {}", plugin.name, plugin.description).to_lowercase();
    query.split_whitespace().all(|word| haystack.contains(word))
}

/// A key while the search field takes typing, from the UI thread's keyboard
/// hook. Returns whether it was used (and so kept from Discord).
#[cfg(windows)]
pub fn typed(key: usize, flags: isize, up: bool) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
        GetKeyState, GetKeyboardState, ToUnicode, VK_BACK, VK_CONTROL, VK_LWIN, VK_MENU, VK_RETURN,
        VK_RWIN, VK_SHIFT, VK_TAB,
    };
    let vk = key as u16;
    // Modifiers and the Windows keys go on to Discord and Windows untouched.
    if [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN, VK_TAB].contains(&vk) {
        return false;
    }
    if up {
        return true;
    }
    // SAFETY: plain state queries.
    let ctrl = unsafe { GetKeyState(i32::from(VK_CONTROL)) } < 0;
    let Ok(mut query) = QUERY.lock() else {
        return true;
    };
    match vk {
        VK_RETURN => {
            drop(query);
            crate::modal::set_menu(crate::modal::Menu::None);
            return true;
        }
        VK_BACK if ctrl => query.clear(),
        VK_BACK => {
            query.pop();
        }
        _ if ctrl => return false,
        _ => {
            let mut state = [0u8; 256];
            let mut out = [0u16; 8];
            let scan = ((flags >> 16) & 0xFF) as u32;
            // SAFETY: buffers of the sizes given. Flag 4 leaves the keyboard
            // state (dead keys) as it was.
            let n = unsafe {
                GetKeyboardState(state.as_mut_ptr());
                ToUnicode(
                    u32::from(vk),
                    scan,
                    state.as_ptr(),
                    out.as_mut_ptr(),
                    out.len() as i32,
                    4,
                )
            };
            if n > 0 {
                let typed = String::from_utf16_lossy(&out[..n as usize]);
                for c in typed.chars().filter(|c| !c.is_control()) {
                    if query.chars().count() < LONGEST {
                        query.push(c);
                    }
                }
            }
        }
    }
    drop(query);
    redraw::all_windows();
    true
}
