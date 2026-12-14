//! Two more listeners that remove a deleted message: the store handler is
//! not the only one. Each compares the event name itself and returns its
//! "nothing to do" value for names it does not know, so a logged delete is
//! skipped by calling it with an empty name.
//!
//! - 0xc5a1d30 `(out, name, name_len, json, json_len)`; nothing: `*out = -2`.
//! - 0xe656ba0 `(out, ?, name, name_len, json, json_len)`, called from
//!   `client\state_access.rs`; nothing: five empty lists.
//!
//! Both take the gateway JSON as `(ptr, len)`, as 0xa9ec940 reads it.

use std::sync::OnceLock;

use rustcord_hook::Detour;
use rustcord_shared::log as rlog;

use super::log as mlog;

const ROUTER: (usize, &[u8]) = (
    0xc5a1d30,
    &[0x55, 0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0xb8, 0x08, 0x12, 0x00, 0x00],
);
const CACHE: (usize, &[u8]) = (
    0xe656ba0,
    &[
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
        0x48, 0x02, 0x00, 0x00,
    ],
);

type RouterFn = unsafe extern "C" fn(usize, *const u8, usize, *const u8, usize, usize) -> usize;
type CacheFn =
    unsafe extern "C" fn(usize, usize, *const u8, usize, *const u8, usize, usize, usize) -> usize;

static ORIG_ROUTER: OnceLock<RouterFn> = OnceLock::new();
static ORIG_CACHE: OnceLock<CacheFn> = OnceLock::new();

pub fn install(base: usize) {
    for (rva, head) in [ROUTER, CACHE] {
        // SAFETY: inside the image's code section.
        let found = unsafe { core::slice::from_raw_parts((base + rva) as *const u8, head.len()) };
        if found != head {
            rlog::append_loader(&format!("event=messagelogger.views_skip reason=bytes at={rva:#x}"));
            return;
        }
    }
    // SAFETY: function starts, checked above; Phoenix is suspended.
    unsafe {
        match Detour::install(base + ROUTER.0, on_router as *const () as usize) {
            Ok(d) => {
                let _ = ORIG_ROUTER.set(core::mem::transmute::<usize, RouterFn>(d.trampoline));
                core::mem::forget(d);
            }
            Err(e) => {
                rlog::append_loader(&format!("event=messagelogger.views_fail error={e}"));
                return;
            }
        }
        match Detour::install(base + CACHE.0, on_cache as *const () as usize) {
            Ok(d) => {
                let _ = ORIG_CACHE.set(core::mem::transmute::<usize, CacheFn>(d.trampoline));
                core::mem::forget(d);
            }
            Err(e) => {
                rlog::append_loader(&format!("event=messagelogger.views_fail error={e}"));
                return;
            }
        }
    }
    rlog::append_loader("event=messagelogger.views_ok");
}

/// Whether this event is a delete whose messages are all logged.
///
/// # Safety
/// The pointers are Phoenix's `&str`s for this call.
unsafe fn kept(which: &str, name: *const u8, len: usize, json: *const u8, json_len: usize) -> bool {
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
        let marked = deleted.ids.iter().filter(|&&id| super::is_deleted(id)).count();
        rlog::append_loader(&format!(
            "event=messagelogger.view hook={which} marked={marked} of={}",
            deleted.ids.len()
        ));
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
