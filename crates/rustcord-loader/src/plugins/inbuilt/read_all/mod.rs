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

use core::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU64, AtomicUsize, Ordering::Relaxed};

use rustcord_shared::anchors::Anchors;
use rustcord_shared::log;

use crate::health;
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

/// An entry of the rail's server list: a server or a folder of servers.
const ENTRY: usize = 0x48;

/// Where the rail's model (`Vec` pointers, each with its length next) and
/// the values it leads to keep what is needed.
struct Fields {
    /// `Vec<Row>`: 16 bytes a row, a `u32` kind first; 0 is Home.
    rows: usize,
    /// `Vec<Entry>`.
    entries: usize,
    /// `Vec<UnreadDm>`: 16 bytes each, the channel id first.
    dms: usize,
    /// In a server's `Rc`: its id.
    guild_id: usize,
    /// In the `RailView`: the account's handle.
    handle: usize,
}

/// `RailModel::rail_item(out, model, index, ..., cx)`: one row of the rail.
type ItemFn =
    unsafe extern "C" fn(*mut u8, *mut u8, usize, usize, usize, usize, usize, usize) -> *mut u8;
/// `mark_guilds_read(ids: Vec<GuildId>, source: u8, account, sign_in, cx: &mut App)`.
type MarkFn = unsafe extern "C" fn(*mut [usize; 3], u8, u64, u64, *mut c_void);
/// Reads the `RailView` out of the rail's `Context` (`cx.entity().read(cx)`).
type ViewFn = unsafe extern "C" fn(usize) -> usize;
/// The click of a DM's "Mark As Read": `(closure, event, window, cx)`. It
/// adds its own count to the handle and leaves event and window alone.
type DmClickFn = unsafe extern "C" fn(*const DmClosure, usize, usize, *const Context);

/// What that click captured.
#[repr(C)]
struct DmClosure {
    handle: usize,
    channel: u64,
}

/// A `Context`: the app, then the view it belongs to.
#[repr(C)]
struct Context {
    app: *mut c_void,
    entity: u64,
}

struct Fns {
    item: ItemFn,
    mark: MarkFn,
    view: ViewFn,
    /// `(view) -> (account, sign_in)` in rax:rdx.
    identity: usize,
    dm_click: DmClickFn,
    at: Fields,
}

static FNS: OnceLock<Fns> = OnceLock::new();
/// When the hook was installed: Phoenix's start.
static STARTED: OnceLock<std::time::Instant> = OnceLock::new();
static MODEL: AtomicUsize = AtomicUsize::new(0);
static HANDLE_AT: AtomicUsize = AtomicUsize::new(0);
static ACCOUNT_ID: AtomicU64 = AtomicU64::new(0);
static SIGN_IN_ID: AtomicU64 = AtomicU64::new(0);
/// The rail view's entity id.
static ENTITY: AtomicU64 = AtomicU64::new(0);

pub fn install(base: usize, a: &Anchors) {
    let p = &a.plugins;
    let need = |what, rva| health::need(PLUGIN.name, what, rva);
    let (Some(rail), Some(mark), Some(view), Some(identity), Some(dm_click)) = (
        need("server rail", p.rail),
        need("mark servers read", p.mark),
        need("server rail view", p.rail_view),
        need("signed-in account", p.identity),
        need("mark a DM read", p.dm_click),
    ) else {
        return;
    };
    let (Some(rows), Some(entries), Some(dms), Some(guild_id), Some(handle)) = (
        need("server rail rows", p.rail_rows),
        need("server rail servers", p.rail_entries),
        need("server rail DMs", p.rail_dms),
        need("server id", p.guild_id),
        need("account handle", p.handle),
    ) else {
        return;
    };
    // SAFETY: the function's start, found in this exact file; Phoenix is
    // suspended.
    let next = unsafe { health::hook(PLUGIN.name, "server rail", base + rail, hook as *const () as usize) };
    let Some(next) = next else { return };
    // SAFETY: the trampoline and the found functions keep their ABIs.
    let fns = unsafe {
        Fns {
            item: core::mem::transmute::<usize, ItemFn>(next),
            mark: core::mem::transmute::<usize, MarkFn>(base + mark),
            view: core::mem::transmute::<usize, ViewFn>(base + view),
            identity: base + identity,
            dm_click: core::mem::transmute::<usize, DmClickFn>(base + dm_click),
            at: Fields {
                rows,
                entries,
                dms,
                guild_id,
                handle,
            },
        }
    };
    let _ = FNS.set(fns);
    let _ = STARTED.set(std::time::Instant::now());
    log::append_loader("event=readall.ok");
}

/// Calls `(view) -> (account, sign_in)`, whose pair comes back in rax:rdx.
///
/// # Safety
/// `at` is that function and `view` a live signed-in view.
unsafe fn identity(at: usize, view: usize) -> (u64, u64) {
    let (account, sign_in): (u64, u64);
    // SAFETY: the Win64 ABI: 32 bytes of home space, an aligned stack.
    unsafe {
        core::arch::asm!(
            "sub rsp, 32",
            "call {at}",
            "add rsp, 32",
            at = in(reg) at,
            inout("rcx") view => _,
            out("rax") account,
            out("rdx") sign_in,
            clobber_abi("win64"),
        );
    }
    (account, sign_in)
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
    if index != 0 || !is_home(&fns.at, model as usize, index) {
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

fn is_home(at: &Fields, model: usize, index: usize) -> bool {
    let (Some(rows), Some(len)) = (word(model + at.rows), word(model + at.rows + 8)) else {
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
    let Some(handle) = word(view + fns.at.handle).map(|h| h as usize) else {
        return;
    };
    if !readable(handle, 8) {
        return;
    }
    // SAFETY: the view was just read out of its entity.
    let (account, sign_in) = unsafe { identity(fns.identity, view) };
    if (1..1000).contains(&account) && (1..1000).contains(&sign_in) {
        if ACCOUNT_ID.load(Relaxed) != account {
            crate::log_later(format!(
                "event=readall.account bridge={account} sign_in={sign_in}"
            ));
        }
        ACCOUNT_ID.store(account, Relaxed);
        HANDLE_AT.store(handle, Relaxed);
        SIGN_IN_ID.store(sign_in, Relaxed);
        ENTITY.store(word(cx + 8).unwrap_or(0), Relaxed);
    }
}

/// Every server id in the rail: servers on their own and in folders.
fn server_ids(at: &Fields) -> Vec<u64> {
    let model = MODEL.load(Relaxed);
    let mut ids = Vec::new();
    let (Some(ptr), Some(len)) = (word(model + at.entries), word(model + at.entries + 8)) else {
        return ids;
    };
    let (ptr, len) = (ptr as usize, (len as usize).min(1000));
    let mut push = |guild: u64| {
        if let Some(id) = word(guild as usize + at.guild_id).filter(|&id| snowflake(id))
            && !ids.contains(&id)
        {
            ids.push(id);
        }
    };
    for n in 0..len {
        let entry = ptr + n * ENTRY;
        let (Some(first), Some(second), Some(third)) = (word(entry), word(entry + 8), word(entry + 16))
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
fn unread_dms(at: &Fields) -> Vec<u64> {
    let model = MODEL.load(Relaxed);
    let (Some(ptr), Some(len)) = (word(model + at.dms), word(model + at.dms + 8)) else {
        return Vec::new();
    };
    (0..(len as usize).min(200))
        .filter_map(|n| word(ptr as usize + n * 16))
        .filter(|&id| snowflake(id))
        .collect()
}

/// Clicks a DM's "Mark As Read", for one DM.
///
/// # Safety
/// Phoenix's UI thread, in a click handler; `app` is its `&mut App`.
unsafe fn mark_dm(fns: &Fns, app: *mut c_void, channel: u64) {
    let handle = HANDLE_AT.load(Relaxed);
    let entity = ENTITY.load(Relaxed);
    if entity == 0 || !readable(handle, 8) {
        return;
    }
    let closure = DmClosure { handle, channel };
    let cx = Context { app, entity };
    // SAFETY: what Phoenix's menu passes: its captures and a view that keeps
    // the same account, here the rail's.
    unsafe { (fns.dm_click)(&closure, 0, 0, &cx) };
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
    let ids = server_ids(&fns.at);
    let dms = unread_dms(&fns.at);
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
        unsafe { mark_dm(fns, app, channel) };
    }
    // SAFETY: the checked function, called as Phoenix's `mark_guild_read`
    // calls it; it takes the list.
    unsafe { (fns.mark)(&mut list, 0, account, sign_in, app) };
}
