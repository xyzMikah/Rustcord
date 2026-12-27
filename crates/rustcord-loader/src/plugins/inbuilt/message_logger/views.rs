//! Two more listeners that remove a deleted message: the store handler is
//! not the only one. Each compares the event name itself and returns its
//! "nothing to do" value for names it does not know, so a logged delete is
//! skipped by calling it with an empty name.
//!
//! - The router: `(out, name, name_len, json, json_len)`; nothing: `*out = -2`.
//! - The cache: `(out, ?, name, name_len, json, json_len)`, called from
//!   `client\state_access.rs`; nothing: five empty lists.
//!
//! Both take the gateway JSON as `(ptr, len)`.

use std::sync::OnceLock;

use rustcord_shared::anchors::Anchors;
use rustcord_shared::log as rlog;

use crate::health;

use super::log as mlog;

type RouterFn = unsafe extern "C" fn(usize, *const u8, usize, *const u8, usize, usize) -> usize;
type CacheFn =
    unsafe extern "C" fn(usize, usize, *const u8, usize, *const u8, usize, usize, usize) -> usize;

static ORIG_ROUTER: OnceLock<RouterFn> = OnceLock::new();
static ORIG_CACHE: OnceLock<CacheFn> = OnceLock::new();

pub fn install(base: usize, a: &Anchors) {
    const NAME: &str = "MessageLogger (open chats)";
    let (Some(router), Some(cache)) = (
        health::need(NAME, "message view router", a.plugins.router),
        health::need(NAME, "message view cache", a.plugins.cache),
    ) else {
        return;
    };
    // SAFETY: function starts, found in this exact file; Phoenix is
    // suspended. The trampolines run the originals with their ABIs.
    unsafe {
        let Some(next) = health::hook(NAME, "view router", base + router, on_router as *const () as usize)
        else {
            return;
        };
        let _ = ORIG_ROUTER.set(core::mem::transmute::<usize, RouterFn>(next));
        let Some(next) = health::hook(NAME, "view cache", base + cache, on_cache as *const () as usize)
        else {
            return;
        };
        let _ = ORIG_CACHE.set(core::mem::transmute::<usize, CacheFn>(next));
    }
    rlog::append_loader("event=messagelogger.views_ok");
}

/// Whether this event is a delete whose messages are all logged.
///
/// # Safety
/// The pointers are Phoenix's `&str`s for this call.
unsafe fn kept(_which: &str, name: *const u8, len: usize, json: *const u8, json_len: usize) -> bool {
    if !(len == 14 || len == 19) || name.is_null() || json.is_null() {
        return false;
    }
    // SAFETY: as above.
    let name = unsafe { core::slice::from_raw_parts(name, len) };
    if !name.starts_with(b"MESSAGE_DELETE") {
        return false;
    }
    if !super::on() || !crate::toggles::get(super::LOG_DELETES) {
        return false;
    }
    // SAFETY: as above.
    let json = unsafe { core::slice::from_raw_parts(json, json_len) };
    let Ok(json) = core::str::from_utf8(json) else {
        return false;
    };
    super::guarded(|| {
        let deleted = mlog::parse_delete(json)?;
        Some(super::keeps_all(&deleted.ids))
    })
    .flatten()
    .unwrap_or(false)
}

unsafe extern "C" fn on_router(
    out: usize,
    name: *const u8,
    len: usize,
    json: *const u8,
    json_len: usize,
    a6: usize,
) -> usize {
    let original = ORIG_ROUTER.get().expect("set before the hook runs");
    // SAFETY: Phoenix's arguments.
    let len = if unsafe { kept("router", name, len, json, json_len) } {
        0
    } else {
        len
    };
    // SAFETY: forwarded; an empty name matches nothing.
    unsafe { original(out, name, len, json, json_len, a6) }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn on_cache(
    out: usize,
    a2: usize,
    name: *const u8,
    len: usize,
    json: *const u8,
    json_len: usize,
    a7: usize,
    a8: usize,
) -> usize {
    let original = ORIG_CACHE.get().expect("set before the hook runs");
    // SAFETY: Phoenix's arguments.
    let len = if unsafe { kept("cache", name, len, json, json_len) } {
        0
    } else {
        len
    };
    // SAFETY: forwarded; an empty name matches nothing.
    unsafe { original(out, a2, name, len, json, json_len, a7, a8) }
}
