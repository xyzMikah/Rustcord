//! The library injected into Discord Phoenix.
//!
//! It records the attach, then applies the anchors the launcher cached for
//! this build (see `patch`). Phoenix is still suspended, so patches land before
//! any Discord code runs. It also follows child Phoenix processes (`spawn`),
//! which is how a start through Discord's own launcher reaches Phoenix.
//!
//! Everything runs inside `DllMain` under the Windows loader lock: file reads,
//! log appends and memory protection changes only. No `LoadLibrary`, no
//! registry access; the one thread `repair` creates runs after the lock is
//! released.

mod actions;
mod addons;
#[cfg(windows)]
mod analytics;
mod anim;
mod attach;
#[cfg(windows)]
mod backdrop;
mod backup;
#[cfg(windows)]
mod badges;
mod elements;
#[cfg(windows)]
mod glass;
mod health;
mod mem;
mod modal;
mod net;
mod notify;
mod pages;
mod patch;
mod plugins;
mod redraw;
#[cfg(windows)]
mod repair;
mod settings;
#[cfg(windows)]
mod spawn;
#[cfg(windows)]
mod themes;
mod toggles;
mod ui;
mod updater;
#[cfg(windows)]
mod video;
#[cfg(windows)]
mod window;

use core::ffi::{c_int, c_void};

/// # Safety
///
/// Called by the Windows loader with a valid module handle and reason code.
#[unsafe(no_mangle)]
pub unsafe extern "system" fn DllMain(
    module: *mut c_void,
    reason: u32,
    _reserved: *mut c_void,
) -> c_int {
    const DLL_PROCESS_ATTACH: u32 = 1;

    if reason == DLL_PROCESS_ATTACH {
        attach::record(module as usize);
        let _ = std::panic::catch_unwind(|| {
            // In Discord's launcher and in Phoenix alike: follow the
            // Phoenix processes this one starts.
            #[cfg(windows)]
            spawn::install(module as usize);
            if let Some((exe, build)) = attach::build() {
                patch::apply(&exe, &build);
                #[cfg(windows)]
                repair::schedule();
            }
        });
    }
    1
}

/// Logs `line` from a thread of its own: a click's log line never waits on
/// the disk while the UI thread handles the click. Not for `DllMain`.
pub(crate) fn log_later(line: String) {
    use std::sync::Mutex;
    use std::sync::mpsc::{Sender, channel};
    static QUEUE: Mutex<Option<Sender<String>>> = Mutex::new(None);
    let Ok(mut queue) = QUEUE.lock() else {
        return;
    };
    let sender = queue.get_or_insert_with(|| {
        let (sender, lines) = channel::<String>();
        let _ = std::thread::Builder::new()
            .name("rustcord-log".into())
            .spawn(move || {
                for line in lines {
                    rustcord_shared::log::append_loader(&line);
                }
            });
        sender
    });
    let _ = sender.send(line);
}
