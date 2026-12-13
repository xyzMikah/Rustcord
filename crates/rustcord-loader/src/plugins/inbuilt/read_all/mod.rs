//! ReadAll, after Vencord's `src/plugins/readAllNotificationsButton`
//! (GPL-3.0-or-later): a button under the Discord icon that marks every
//! server read.
//!
//! Vencord asks Discord's stores for the servers and acks them. Phoenix has
//! no stores to ask, so this reads the server list the rail is drawn from
//! and hands it to Phoenix's own `mark_guilds_read`, the function the
//! server and folder menus' "Mark As Read" use.
//!
//! The rail's row builder (`RailModel::rail_item`) is hooked to:
//! - put the button under the Home row (the Discord icon);
//! - remember the rail's model, for the server ids;
//! - remember the account and sign-in the rail belongs to.
//!
//! The addresses are for 2.0.101321 and are checked byte for byte before
//! anything is hooked or called; another build gets no button.

use core::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use rustcord_hook::Detour;
use rustcord_shared::log;

use crate::mem::readable;
use crate::plugins::Plugin;
use crate::toggles;

pub static PLUGIN: Plugin = Plugin {
    name: "ReadAll",
    description: "Read all server notifications with a single button click!",
    enabled: "plugins.ReadAll.enabled",
    restart: false,
    settings: &[],
    authors: &[crate::pages::KEMO, crate::pages::MK],
    user: false,
    short: OnceLock::new(),
};

const BUILD: &str = "2.0.101321";

/// `RailModel::rail_item(out, model, index, ..., cx)`: one row of the rail.
const ITEM: (usize, &[u8]) = (
    0x2a4ce1b,
    &[
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0xb8, 0x88, 0x11,
        0x00, 0x00,
    ],
);
/// `mark_guilds_read(ids: Vec<GuildId>, source: u8, account, sign_in, cx: &mut App)`.
const MARK: (usize, &[u8]) = (
    0x6433e6c,
    &[
        0x55, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x10, 0x01, 0x00, 0x00,
    ],
);
/// Starts the task behind a DM's "Mark As Read":
/// `(out: Task, account, sign_in, cx: &mut App, state: &Future, caller)`.
const DM_SPAWN: (usize, &[u8]) = (
    0x2e3e07a,
    &[
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
        0xf8, 0x01, 0x00, 0x00,
    ],
);
/// Lets that task run on its own: `(task, account, sign_in, cx, caller)`.
const DETACH: (usize, &[u8]) = (
    0x839bd7e,
    &[
        0x55, 0x41, 0x57, 0x41, 0x56, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0xa8, 0x05, 0x00, 0x00,
    ],
);
/// The panic locations the DM menu passes with those two calls.
const DM_CALLERS: [usize; 2] = [0x119a4708, 0x119a4720];
/// The DM task's state before it first runs: the account handle, the
/// channel id, and its stage byte (0, not started).
const DM_STATE: usize = 0x178;
const DM_STAGE: usize = 0x170;

/// Reads the `RailView` out of the rail's `Context` (`cx.entity().read(cx)`).
const VIEW: (usize, &[u8]) = (
    0x2a1fd70,
    &[0x56, 0x48, 0x83, 0xec, 0x60, 0x48, 0x89, 0xce, 0xe8],
);

// The model's fields, from `rail_item` and the row-id function in 2.0.101321.
/// `Vec<Row>`: 16 bytes a row, a `u32` kind first; 0 is Home.
const ROWS: usize = 0x348;
/// `Vec<Entry>`: 0x48 bytes an entry, a server or a folder of servers.
const ENTRIES: usize = 0x360;
const ENTRY: usize = 0x48;
/// `Vec<UnreadDm>`: 16 bytes each, the channel id first.
const DMS: usize = 0x3a8;
/// In a server's `Rc`: its id.
const GUILD_ID: usize = 0xd8;
/// In the `RailView`: the account's handle, then Phoenix's own number for
/// the account (its bridge id, a small number; not the user id), as
/// `Workspace` keeps them.
const HANDLE: usize = 0x20;
const ACCOUNT: usize = 0x30;
/// In what the handle points at: the sign-in id.
const SIGN_IN: usize = 0xe20;

type ItemFn =
    unsafe extern "C" fn(*mut u8, *mut u8, usize, usize, usize, usize, usize, usize) -> *mut u8;
type MarkFn = unsafe extern "C" fn(*mut [usize; 3], u8, u64, u64, *mut c_void);
type ViewFn = unsafe extern "C" fn(usize) -> usize;
type SpawnFn = unsafe extern "C" fn(*mut u8, u64, u64, *mut c_void, *mut u8, usize);
type DetachFn = unsafe extern "C" fn(*mut u8, u64, u64, *mut c_void, usize);

struct Fns {
    item: ItemFn,
    mark: MarkFn,
    view: ViewFn,
    spawn: SpawnFn,
    detach: DetachFn,
    callers: [usize; 2],
}

static FNS: OnceLock<Fns> = OnceLock::new();
/// When the hook was installed: Phoenix's start.
static STARTED: OnceLock<std::time::Instant> = OnceLock::new();
static MODEL: AtomicUsize = AtomicUsize::new(0);
static HANDLE_AT: AtomicUsize = AtomicUsize::new(0);
static ACCOUNT_ID: AtomicU64 = AtomicU64::new(0);
static SIGN_IN_ID: AtomicU64 = AtomicU64::new(0);

pub fn install(base: usize, build: &str) {
    if build != BUILD {
        log::append_loader("event=readall.skip reason=build");
        return;
    }
    for (name, (rva, head)) in [
        ("item", ITEM),
        ("mark", MARK),
        ("view", VIEW),
        ("dm_spawn", DM_SPAWN),
        ("detach", DETACH),
    ] {
        // SAFETY: inside the image's code section.
        let found = unsafe { core::slice::from_raw_parts((base + rva) as *const u8, head.len()) };
        if found != head {
            log::append_loader(&format!("event=readall.skip reason=bytes what={name}"));
            return;
        }
    }
    // SAFETY: the function's start, checked above; Phoenix is suspended.
    match unsafe { Detour::install(base + ITEM.0, hook as *const () as usize) } {
        Ok(detour) => {
            // SAFETY: the trampoline and the checked functions keep their ABIs.
            let fns = unsafe {
                Fns {
                    item: core::mem::transmute::<usize, ItemFn>(detour.trampoline),
                    mark: core::mem::transmute::<usize, MarkFn>(base + MARK.0),
                    view: core::mem::transmute::<usize, ViewFn>(base + VIEW.0),
                    spawn: core::mem::transmute::<usize, SpawnFn>(base + DM_SPAWN.0),
                    detach: core::mem::transmute::<usize, DetachFn>(base + DETACH.0),
                    callers: DM_CALLERS.map(|rva| base + rva),
                }
            };
            let _ = FNS.set(fns);
            let _ = STARTED.set(std::time::Instant::now());
            core::mem::forget(detour);
            log::append_loader("event=readall.ok");
        }
        Err(e) => log::append_loader(&format!("event=readall.fail error={e}")),
    }
}

fn word(at: usize) -> Option<u64> {
    // SAFETY: checked readable.
    readable(at, 8).then(|| unsafe { (at as *const u64).read_unaligned() })
}

fn snowflake(v: u64) -> bool {
    (10_000_000_000_000_000..4_000_000_000_000_000_000).contains(&v)
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn hook(
    out: *mut u8,
    model: *mut u8,
    index: usize,
    a4: usize,
    a5: usize,
    a6: usize,
    a7: usize,
    cx: usize,
) -> *mut u8 {
    let fns = FNS.get().expect("set before the hook runs");
    // SAFETY: forwarded unchanged.
    let result = unsafe { (fns.item)(out, model, index, a4, a5, a6, a7, cx) };
    if index != 0 || !is_home(model as usize, index) {
        return result;
    }
    if MODEL.swap(model as usize, Relaxed) != model as usize {
        crate::log_later(format!("event=readall.model at={:#x}", model as usize));
    }
    // SAFETY: what Phoenix's own row builder does with this `cx`.
    unsafe { remember_account(fns, cx) };
    if toggles::get(PLUGIN.enabled) && crate::settings::ui_ready() {
        // SAFETY: Phoenix's UI thread, during the rail's render; `out` holds
        // the Home row's element.
        unsafe { crate::ui::under(out, crate::ui::read_all_button) };
    }
    result
}

fn is_home(model: usize, index: usize) -> bool {
    let (Some(rows), Some(len)) = (word(model + ROWS), word(model + ROWS + 8)) else {
        return false;
    };
    let at = rows as usize + index * 16;
    // SAFETY: checked readable.
    index < len as usize && readable(at, 4) && unsafe { (at as *const u32).read_unaligned() } == 0
}

unsafe fn remember_account(fns: &Fns, cx: usize) {
    if cx == 0 || !readable(cx, 16) {
        return;
    }
    // SAFETY: the rail's `Context`, as Phoenix's row builder reads it.
    let view = unsafe { (fns.view)(cx) };
    if view == 0 {
        return;
    }
    let Some(handle) = word(view + HANDLE).map(|h| h as usize) else {
        return;
    };
    let account = word(view + ACCOUNT).unwrap_or(0);
    let sign_in = word(handle + SIGN_IN).unwrap_or(0);
    if (1..1000).contains(&account) && (1..1000).contains(&sign_in) {
        if ACCOUNT_ID.load(Relaxed) != account {
            crate::log_later(format!(
                "event=readall.account bridge={account} sign_in={sign_in}"
            ));
        }
        ACCOUNT_ID.store(account, Relaxed);
        HANDLE_AT.store(handle, Relaxed);
        SIGN_IN_ID.store(sign_in, Relaxed);
    }
}

/// Every server id in the rail: servers on their own and in folders.
fn server_ids() -> Vec<u64> {
    let model = MODEL.load(Relaxed);
    let mut ids = Vec::new();
    let (Some(ptr), Some(len)) = (word(model + ENTRIES), word(model + ENTRIES + 8)) else {
        return ids;
    };
    let (ptr, len) = (ptr as usize, (len as usize).min(1000));
    let mut push = |guild: u64| {
        if let Some(id) = word(guild as usize + GUILD_ID).filter(|&id| snowflake(id))
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    };
    for n in 0..len {
        let at = ptr + n * ENTRY;
        let (Some(first), Some(second), Some(third)) = (word(at), word(at + 8), word(at + 16))
        else {
            break;
        };
        if first == u64::MAX {
            // A server on its own: its `Rc`.
            push(second);
        } else if first < 1 << 20 && third <= first {
            // A folder: `Vec<Rc<Server>>` (capacity, pointer, length).
            for k in 0..third as usize {
                if let Some(guild) = word(second as usize + k * 8) {
                    push(guild);
                }
            }
        }
    }
    ids
}

/// The channel ids of the unread DMs the rail shows under the Discord icon.
fn unread_dms() -> Vec<u64> {
    let model = MODEL.load(Relaxed);
    let (Some(ptr), Some(len)) = (word(model + DMS), word(model + DMS + 8)) else {
        return Vec::new();
    };
    (0..(len as usize).min(200))
        .filter_map(|n| word(ptr as usize + n * 16))
        .filter(|&id| snowflake(id))
        .collect()
}

/// Does what a DM's "Mark As Read" does, for one DM.
///
/// # Safety
/// Phoenix's UI thread, in a click handler; `app` is its `&mut App`.
unsafe fn mark_dm(fns: &Fns, app: *mut c_void, account: u64, sign_in: u64, channel: u64) {
    let handle = HANDLE_AT.load(Relaxed);
    if handle == 0 || !readable(handle, 8) {
        return;
    }
    #[repr(C, align(16))]
    struct Buffer([u8; 0x200]);
    let mut state = Buffer([0; 0x200]);
    let mut task = Buffer([0; 0x200]);
    // SAFETY: the handle is an `Arc` whose count comes first; the task keeps
    // one, as the menu's own click adds one before handing it over.
    unsafe {
        (*(handle as *const core::sync::atomic::AtomicIsize)).fetch_add(1, Relaxed);
        let s = state.0.as_mut_ptr();
        s.cast::<usize>().write(handle);
        s.add(8).cast::<u64>().write(channel);
        s.add(DM_STAGE).write(0);
        let _ = DM_STATE;
        (fns.spawn)(
            task.0.as_mut_ptr(),
            account,
            sign_in,
            app,
            s,
            fns.callers[0],
        );
        (fns.detach)(task.0.as_mut_ptr(), account, sign_in, app, fns.callers[1]);
    }
}

/// The button's click: hands every server to Phoenix's "Mark As Read".
///
/// # Safety
/// Phoenix's UI thread, in a click handler; `app` is its `&mut App`.
pub unsafe fn run(app: *mut c_void) {
    let Some(fns) = FNS.get() else { return };
    // Phoenix sends the button stray clicks as it finishes starting; only
    // a click once it has settled counts, and one every two seconds.
    static LAST: AtomicU64 = AtomicU64::new(0);
    let now = crate::anim::now();
    let started = STARTED.get_or_init(std::time::Instant::now).elapsed();
    if started < std::time::Duration::from_secs(10)
        || now.saturating_sub(LAST.swap(now, Relaxed)) < 2000
    {
        crate::log_later("event=readall.ignored reason=too_soon".to_owned());
        return;
    }
    let (account, sign_in) = (ACCOUNT_ID.load(Relaxed), SIGN_IN_ID.load(Relaxed));
    let ids = server_ids();
    let dms = unread_dms();
    // A wrong account is only dropped by Phoenix ("call dropped: no
    // account"), but nothing is sent without one.
    if app.is_null() || account == 0 || sign_in == 0 || ids.is_empty() {
        crate::log_later(format!(
            "event=readall.none servers={} account={}",
            ids.len(),
            account != 0
        ));
        return;
    }
    let f = crate::settings::ui_fns();
    // Phoenix frees the list, so it is made with Phoenix's allocator.
    // SAFETY: `len * 8` bytes, aligned for `u64`.
    let buffer = unsafe { (f.alloc)(ids.len() * 8, 8) }.cast::<u64>();
    if buffer.is_null() {
        return;
    }
    // SAFETY: room for every id.
    unsafe { core::ptr::copy_nonoverlapping(ids.as_ptr(), buffer, ids.len()) };
    let mut list = [ids.len(), buffer as usize, ids.len()];
    crate::log_later(format!(
        "event=readall.run servers={} dms={}",
        ids.len(),
        dms.len()
    ));
    for channel in dms {
        // SAFETY: as Phoenix's DM menu does it, on the UI thread.
        unsafe { mark_dm(fns, app, account, sign_in, channel) };
    }
    // SAFETY: the checked function, called as Phoenix's `mark_guild_read`
    // calls it; it takes the list.
    unsafe { (fns.mark)(&mut list, 0, account, sign_in, app) };
}
