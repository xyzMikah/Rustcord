//! SilentTyping, after Vencord's `src/plugins/silentTyping`
//! (GPL-3.0-or-later): hides that you are typing.
//!
//! Vencord swaps Discord's `startTyping` for one that does nothing. Here the
//! same is done to Phoenix's: `ops::typing`'s start, which the message box
//! calls on every change and whose result nobody reads. While the plugin is
//! on, the call returns before anything is sent.
//!
//! The address is for 2.0.101321 and is checked byte for byte first.

use std::sync::OnceLock;

use rustcord_hook::Detour;
use rustcord_shared::log;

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

const BUILD: &str = "2.0.101321";

/// `ops::typing` start: `(client, flag, channel, ..)`; returns nothing used.
const START: (usize, &[u8]) = (
    0xb844330,
    &[
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
        0xa8, 0x03, 0x00, 0x00,
    ],
);

type StartFn = unsafe extern "C" fn(usize, usize, usize, usize, usize, usize) -> usize;

static ORIGINAL: OnceLock<StartFn> = OnceLock::new();

pub fn install(base: usize, build: &str) {
    if build != BUILD {
        log::append_loader("event=silenttyping.skip reason=build");
        return;
    }
    let (rva, head) = START;
    // SAFETY: inside the image's code section.
    let found = unsafe { core::slice::from_raw_parts((base + rva) as *const u8, head.len()) };
    if found != head {
        log::append_loader("event=silenttyping.skip reason=bytes");
        return;
    }
    // SAFETY: the function's start, checked above; Phoenix is suspended.
    match unsafe { Detour::install(base + rva, hook as *const () as usize) } {
        Ok(detour) => {
            // SAFETY: the trampoline runs the original with its ABI.
            let _ =
                ORIGINAL.set(unsafe { core::mem::transmute::<usize, StartFn>(detour.trampoline) });
            core::mem::forget(detour);
            log::append_loader("event=silenttyping.ok");
        }
        Err(e) => log::append_loader(&format!("event=silenttyping.fail error={e}")),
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
