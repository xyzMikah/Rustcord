//! SilentTyping, after Vencord's `src/plugins/silentTyping`
//! (GPL-3.0-or-later): hides that you are typing.
//!
//! Vencord swaps Discord's `startTyping` for one that does nothing. Here the
//! same is done to Phoenix's: `ops::typing`'s start, which the message box
//! calls on every change and whose result nobody reads. While the plugin is
//! on, the call returns before anything is sent.

use std::sync::OnceLock;

use rustcord_shared::anchors::Anchors;
use rustcord_shared::log;

use crate::health;
use crate::plugins::Plugin;
use crate::toggles;

pub static PLUGIN: Plugin = Plugin {
    name: "SilentTyping",
    description: "Hide that you are typing",
    enabled: "plugins.SilentTyping.enabled",
    restart: false,
    settings: &[],
    authors: &[
        crate::pages::VEN,
        crate::pages::RINI,
        crate::pages::IM_BANANA,
        crate::pages::MK,
    ],
    user: false,
    short: OnceLock::new(),
};

/// `ops::typing` start: `(client, flag, channel, ..)`; returns nothing used.
type StartFn = unsafe extern "C" fn(usize, usize, usize, usize, usize, usize) -> usize;

static ORIGINAL: OnceLock<StartFn> = OnceLock::new();

pub fn install(base: usize, a: &Anchors) {
    let Some(rva) = health::need(PLUGIN.name, "typing start", a.plugins.typing) else {
        return;
    };
    // SAFETY: the function's start, found in this exact file; Phoenix is
    // suspended.
    let original =
        unsafe { health::hook(PLUGIN.name, "typing start", base + rva, hook as *const () as usize) };
    if let Some(original) = original {
        // SAFETY: the trampoline runs the original with its ABI.
        let _ = ORIGINAL.set(unsafe { core::mem::transmute::<usize, StartFn>(original) });
        log::append_loader("event=silenttyping.ok");
    }
}

unsafe extern "C" fn hook(
    a1: usize,
    a2: usize,
    a3: usize,
    a4: usize,
    a5: usize,
    a6: usize,
) -> usize {
    if toggles::get(PLUGIN.enabled) {
        return 0;
    }
    let original = ORIGINAL.get().expect("set before the hook runs");
    // SAFETY: forwarded unchanged.
    unsafe { original(a1, a2, a3, a4, a5, a6) }
}
