//! MessageLogger, after Vencord's `src/plugins/messageLogger`
//! (GPL-3.0-or-later): keeps deleted messages in the chat and the old text
//! of edited ones.
//!
//! Vencord patches Discord's MessageStore so a delete marks the message
//! instead of removing it. Here the same is done to Phoenix's gateway
//! handlers in `state-core` (see notes/message-logger-research.md):
//!
//! - `MESSAGE_CREATE`: the message is kept in a cache (author, text).
//! - `MESSAGE_DELETE` / `_BULK`: a logged message is marked and the handler
//!   is not run, so the message stays. Ignored ones are deleted as usual.
//! - `MESSAGE_UPDATE`: the old text is kept before the handler runs.
//!
//! "Mine" means any of your signed-in accounts: Phoenix keeps a folder for
//! each, named by user id.
//!
//! Every handler is `(out, state, event, changes) -> out`; `event` holds the
//! gateway JSON as text. Ok is `-2` in `*out`.
//!
//! The addresses are for 2.0.101321 and are checked byte for byte first.

mod log;
mod menu;
mod own;
mod row;
mod views;

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};

use rustcord_hook::Detour;
use rustcord_shared::log as rlog;

use crate::plugins::{Plugin, Setting};
use crate::toggles;

pub use log::Edit;
use log::{Log, Rules};

pub static PLUGIN: Plugin = Plugin {
    name: "MessageLogger",
    description: "Keep deleted messages and the old text of edited messages",
    enabled: "plugins.MessageLogger.enabled",
    restart: false,
    settings: &[
        Setting::Switch {
            key: LOG_DELETES,
            title: "Log deletes",
            description: "Keep deleted messages in the chat",
        },
        Setting::Switch {
            key: LOG_EDITS,
            title: "Log edits",
            description: "Keep the old text of edited messages",
        },
        Setting::Button {
            action: "rc-ml-clear-all",
            title: "Clear All History",
            description: "Forget every logged deleted and edited message",
        },
    ],
    authors: &[
        crate::pages::RUSHII,
        crate::pages::VEN,
        crate::pages::AUTUMNVN,
        crate::pages::NICKYUX,
        crate::pages::KYUUHACHI,
        crate::pages::SADAN,
        crate::pages::F3TCH,
        crate::pages::MK,
    ],
    user: false,
    short: OnceLock::new(),
};

pub const LOG_DELETES: &str = "plugins.MessageLogger.logDeletes";
pub const LOG_EDITS: &str = "plugins.MessageLogger.logEdits";

const BUILD: &str = "2.0.101321";

/// Each handler's address and first bytes.
const STEAL: [u8; 12] = [
    0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53,
];
const CREATE: (usize, &[u8]) = (0xc740220, &STEAL);
const DELETE: (usize, &[u8]) = (0xc7463e0, &STEAL);
const UPDATE: (usize, &[u8]) = (0xc74a300, &STEAL);

/// Ok in a handler's `Result<(), Error>`.
const OK: u64 = 0xffff_ffff_ffff_fffe;

type Handler = unsafe extern "C" fn(usize, usize, usize, usize) -> usize;

static ORIG_CREATE: OnceLock<Handler> = OnceLock::new();
static ORIG_DELETE: OnceLock<Handler> = OnceLock::new();
static ORIG_UPDATE: OnceLock<Handler> = OnceLock::new();

static LOG: Mutex<Option<Log>> = Mutex::new(None);

/// The gateway event a handler gets: its name and its `d` object as JSON.
#[repr(C)]
#[derive(Clone, Copy)]
struct Event {
    name: *const u8,
    name_len: usize,
    json: *const u8,
    json_len: usize,
}

impl Event {
    /// # Safety
    /// `self` came from Phoenix's dispatcher.
    unsafe fn json(&self) -> &str {
        // SAFETY: Phoenix's own `&str`.
        unsafe {
            core::str::from_utf8(core::slice::from_raw_parts(self.json, self.json_len))
                .unwrap_or("")
        }
    }
}

pub fn install(base: usize, build: &str) {
    if build != BUILD {
        rlog::append_loader("event=messagelogger.skip reason=build");
        return;
    }
    type Hook<'a> = ((usize, &'a [u8]), &'a OnceLock<Handler>, usize);
    let hooks: [Hook<'_>; 3] = [
        (CREATE, &ORIG_CREATE, on_create as *const () as usize),
        (DELETE, &ORIG_DELETE, on_delete as *const () as usize),
        (UPDATE, &ORIG_UPDATE, on_update as *const () as usize),
    ];
    // Check every one before patching any, so it is all or nothing.
    for &((rva, head), ..) in &hooks {
        // SAFETY: inside the image's code section.
        let found = unsafe { core::slice::from_raw_parts((base + rva) as *const u8, head.len()) };
        if found != head {
            rlog::append_loader(&format!("event=messagelogger.skip reason=bytes at={rva:#x}"));
            return;
        }
    }
    for ((rva, _), original, hook) in hooks {
        // SAFETY: the function's start, checked above; Phoenix is suspended.
        match unsafe { Detour::install(base + rva, hook) } {
            Ok(detour) => {
                // SAFETY: the trampoline runs the original with its ABI.
                let _ = original.set(unsafe { core::mem::transmute::<usize, Handler>(detour.trampoline) });
                core::mem::forget(detour);
            }
            Err(e) => {
                rlog::append_loader(&format!("event=messagelogger.fail at={rva:#x} error={e}"));
                return;
            }
        }
    }
    rlog::append_loader("event=messagelogger.ok");
    row::install(base);
    views::install(base);
    menu::install(base);
    own::install(base);
}

fn on() -> bool {
    toggles::get(PLUGIN.enabled)
}

/// The signed-in accounts: Phoenix keeps a folder for each, named by user id.
fn accounts() -> Vec<u64> {
    let Some(local) = std::env::var_os("LOCALAPPDATA") else {
        return Vec::new();
    };
    let dir = std::path::Path::new(&local).join("Discord\\phoenix\\accounts");
    std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .filter_map(|e| e.file_name().to_str()?.parse().ok())
        .collect()
}

/// Your accounts, read once.
fn mine() -> Vec<u64> {
    static MINE: OnceLock<Vec<u64>> = OnceLock::new();
    MINE.get_or_init(|| {
        let ids = accounts();
        rlog::append_loader(&format!("event=messagelogger.accounts count={}", ids.len()));
        ids
    })
    .clone()
}

fn rules() -> Rules {
    Rules {
        me: mine(),
        // Everyone's messages, yours and bots' too, as Vencord by default.
        log_mine: true,
        log_bots: true,
    }
}

fn with_log<R>(f: impl FnOnce(&mut Log) -> R) -> Option<R> {
    let mut guard = LOG.lock().ok()?;
    Some(f(guard.get_or_insert_with(Log::default)))
}

/// Logs the first call of each hook once, to show which ones run.
fn first(n: usize, what: &str, json_len: usize) {
    use std::sync::atomic::{AtomicBool, Ordering};
    static SEEN: [AtomicBool; 4] = [const { AtomicBool::new(false) }; 4];
    if !SEEN[n].swap(true, Ordering::Relaxed) {
        rlog::append_loader(&format!("event=messagelogger.first hook={what} json_len={json_len}"));
    }
}

/// Runs plugin code that must not unwind into Phoenix.
fn guarded<R>(f: impl FnOnce() -> R) -> Option<R> {
    std::panic::catch_unwind(std::panic::AssertUnwindSafe(f)).ok()
}

/// Cleared deleted messages, which Phoenix still holds: (message, channel).
/// Sent to Phoenix's delete handler at the next message event, so they
/// truly go and the next message gets its name line back.
static PENDING: Mutex<Vec<(u64, u64)>> = Mutex::new(Vec::new());
/// Channel -> guild id, from delete events, for the replayed deletes.
static GUILDS: Mutex<Option<HashMap<u64, String>>> = Mutex::new(None);
/// The store the delete handler was last called with.
static DELETE_STATE: core::sync::atomic::AtomicUsize = core::sync::atomic::AtomicUsize::new(0);

fn queue_delete(ids: Vec<(u64, u64)>) {
    if let Ok(mut p) = PENDING.lock() {
        p.extend(ids);
    }
}

/// Sends the queued deletes through Phoenix's own delete handler, with the
/// store and change set of the event being handled now.
fn flush_deletes(state: usize, changes: usize) {
    use core::sync::atomic::Ordering::Relaxed;
    if state == 0 || state != DELETE_STATE.load(Relaxed) {
        return;
    }
    let pending = match PENDING.lock() {
        Ok(mut p) if !p.is_empty() => core::mem::take(&mut *p),
        _ => return,
    };
    let mut by_channel: HashMap<u64, Vec<u64>> = HashMap::new();
    for (id, channel) in pending {
        by_channel.entry(channel).or_default().push(id);
    }
    let original = *ORIG_DELETE.get().expect("set before the hook runs");
    for (channel, ids) in by_channel {
        let guild = GUILDS.lock().ok().and_then(|g| g.as_ref()?.get(&channel).cloned());
        let body = log::Deleted::new(ids.clone(), channel, guild).bulk_json(&ids);
        const BULK: &str = "MESSAGE_DELETE_BULK";
        let event = Event {
            name: BULK.as_ptr(),
            name_len: BULK.len(),
            json: body.as_ptr(),
            json_len: body.len(),
        };
        let mut slot = [0u64; 8];
        // SAFETY: Phoenix's delete handler with the store and change set of
        // the event being handled, and an event that lives for the call.
        unsafe { original(slot.as_mut_ptr() as usize, state, &event as *const Event as usize, changes) };
        rlog::append_loader(&format!("event=messagelogger.replayed count={}", ids.len()));
    }
}

unsafe extern "C" fn on_create(out: usize, state: usize, ev: usize, changes: usize) -> usize {
    flush_deletes(state, changes);
    if on() {
        guarded(|| {
            // SAFETY: Phoenix's event.
            let json = unsafe { (*(ev as *const Event)).json() };
            first(0, "create", json.len());
            if let Some((id, seen)) = log::parse_create(json) {
                with_log(|l| l.remember(id, seen));
            }
        });
    }
    let original = ORIG_CREATE.get().expect("set before the hook runs");
    // SAFETY: forwarded unchanged.
    unsafe { original(out, state, ev, changes) }
}

unsafe extern "C" fn on_delete(out: usize, state: usize, ev: usize, changes: usize) -> usize {
    let original = *ORIG_DELETE.get().expect("set before the hook runs");
    DELETE_STATE.store(state, core::sync::atomic::Ordering::Relaxed);
    flush_deletes(state, changes);
    if !on() || !toggles::get(LOG_DELETES) {
        // SAFETY: forwarded unchanged.
        return unsafe { original(out, state, ev, changes) };
    }
    // SAFETY: Phoenix's event.
    let event = unsafe { *(ev as *const Event) };
    // SAFETY: as above.
    let json = unsafe { event.json() };
    first(1, "delete", json.len());
    let plan = guarded(|| {
        let deleted = log::parse_delete(json)?;
        if let (Some(g), Ok(mut map)) = (&deleted.guild, GUILDS.lock()) {
            map.get_or_insert_with(HashMap::new).insert(deleted.channel, g.clone());
        }
        let rules = rules();
        let (keep, drop): (Vec<u64>, Vec<u64>) = with_log(|l| {
            let (keep, drop): (Vec<u64>, Vec<u64>) =
                deleted.ids.iter().partition(|&&id| rules.logs(l.seen(id)));
            for &id in &keep {
                l.mark_deleted(id, deleted.channel);
            }
            (keep, drop)
        })?;
        Some((deleted, keep, drop))
    })
    .flatten();
    let Some((deleted, keep, drop)) = plan else {
        // SAFETY: forwarded unchanged.
        return unsafe { original(out, state, ev, changes) };
    };
    rlog::append_loader(&format!(
        "event=messagelogger.delete kept={} deleted={}",
        keep.len(),
        drop.len()
    ));
    if keep.is_empty() {
        // SAFETY: forwarded unchanged.
        return unsafe { original(out, state, ev, changes) };
    }
    changed();
    if drop.is_empty() {
        // SAFETY: `out` is the handler's result slot.
        unsafe { *(out as *mut u64) = OK };
        return out;
    }
    // Some stay, some go: Phoenix deletes only the ignored ones. The handler
    // reads the event's first 0x20 bytes only.
    const BULK: &str = "MESSAGE_DELETE_BULK";
    let body = deleted.bulk_json(&drop);
    let copy = Event {
        name: BULK.as_ptr(),
        name_len: BULK.len(),
        json: body.as_ptr(),
        json_len: body.len(),
    };
    // SAFETY: the same handler with an event that lives for the call.
    unsafe { original(out, state, &copy as *const Event as usize, changes) }
}

unsafe extern "C" fn on_update(out: usize, state: usize, ev: usize, changes: usize) -> usize {
    flush_deletes(state, changes);
    if on() && toggles::get(LOG_EDITS) {
        guarded(|| {
            // SAFETY: Phoenix's event.
            let json = unsafe { (*(ev as *const Event)).json() };
            first(2, "update", json.len());
            if let Some((id, channel, text, at)) = log::parse_update(json) {
                let rules = rules();
                with_log(|l| {
                    let keep = rules.logs(l.seen(id));
                    l.edited(id, channel, &text, &at, keep);
                });
                changed();
            }
        });
    }
    let original = ORIG_UPDATE.get().expect("set before the hook runs");
    // SAFETY: forwarded unchanged.
    unsafe { original(out, state, ev, changes) }
}

// --- For the chat row and the right-click menu (next steps) ---------------------

/// Whether your own delete of `id` keeps the message: a message seen this
/// session (or saved) whose author the rules log.
fn keeps_own(id: u64) -> bool {
    if id == 0 || !on() || !toggles::get(LOG_DELETES) {
        return false;
    }
    let rules = rules();
    with_log(|l| l.seen(id).is_some_and(|seen| rules.logs(Some(seen)))).unwrap_or(false)
}

/// Whether every message of a delete event is logged, by the same rule the
/// store hook uses. The view listeners run before the store hook.
pub(super) fn keeps_all(ids: &[u64]) -> bool {
    let rules = rules();
    !ids.is_empty()
        && with_log(|l| ids.iter().all(|&id| rules.logs(l.seen(id)))).unwrap_or(false)
}



pub fn is_deleted(id: u64) -> bool {
    with_log(|l| l.is_deleted(id)).unwrap_or(false)
}

pub fn edits(id: u64) -> Vec<Edit> {
    with_log(|l| l.edits(id).to_vec()).unwrap_or_default()
}

/// Messages removed from view by "Remove Message" or a clear: their rows
/// are drawn empty. Phoenix still holds them until it reloads the channel.
static HIDDEN: Mutex<Vec<u64>> = Mutex::new(Vec::new());

pub fn hidden(id: u64) -> bool {
    HIDDEN.lock().is_ok_and(|h| h.contains(&id))
}

fn hide(ids: Vec<u64>) {
    if let Ok(mut h) = HIDDEN.lock() {
        h.extend(ids);
    }
}



/// Messages shown as if never deleted: "Toggle Deleted Highlight".
static REAL: Mutex<Vec<u64>> = Mutex::new(Vec::new());

pub fn shown_real(id: u64) -> bool {
    REAL.lock().is_ok_and(|r| r.contains(&id))
}

pub fn toggle_real(id: u64) {
    if let Ok(mut r) = REAL.lock() {
        match r.iter().position(|&x| x == id) {
            Some(at) => {
                r.remove(at);
            }
            None => r.push(id),
        }
    }
    crate::redraw::all_windows();
}

/// "Clear Message": this message leaves the log. A deleted one leaves the
/// chat too, as it is gone; an edited one keeps its current text.
pub fn clear_message(id: u64) {
    with_log(|l| {
        if let Some(channel) = l.deleted_channel(id) {
            hide(vec![id]);
            queue_delete(vec![(id, channel)]);
        }
        l.clear_message(id);
    });
    if let Ok(mut r) = REAL.lock() {
        r.retain(|&x| x != id);
    }
    changed();
}

/// "Clear Message History" and the settings' "Clear All History": every
/// deleted and edited message leaves the log; the deleted ones leave the chat.
pub fn clear_all() {
    with_log(|l| {
        let ids = l.deleted_ids(None);
        let gone: Vec<(u64, u64)> = ids.iter().filter_map(|&id| Some((id, l.deleted_channel(id)?))).collect();
        hide(ids);
        queue_delete(gone);
        l.clear_all();
    });
    if let Ok(mut r) = REAL.lock() {
        r.clear();
    }
    changed();
    rlog::append_loader("event=messagelogger.cleared_all");
}

/// After any change to the log: redraw. Logs live in memory only and are
/// gone when Discord closes.
fn changed() {
    crate::redraw::all_windows();
}
