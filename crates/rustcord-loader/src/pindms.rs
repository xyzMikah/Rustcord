//! PinDMs: keeping chosen DMs at the top of the DM list.
//!
//! The DM sidebar is a virtualized GPUI list. Its rows come from the cached
//! `dm_rows` selector state, and each row's context menu is built by
//! `dms.rs`. Both are found by `rustcord-sigs` and hooked here.
//!
//! `RUSTCORD_DM_DEBUG=1` logs the first copies of the rows state and the
//! channel id of a DM whose context menu is opened. The hooks only read; no
//! list or menu is modified yet.

use core::cell::{Cell, RefCell};
use core::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicU8, Ordering::Relaxed};

use rustcord_hook::Detour;
use rustcord_shared::anchors::Anchors;
use rustcord_shared::log;

use crate::toggles;

type MenuFn = unsafe extern "C" fn(*mut u8, *const u8, *mut u8, *mut u8, *mut u8) -> *mut u8;
type StateFn = unsafe extern "C" fn(*mut u8, *mut u8, *mut u8) -> *mut u8;
type SectionFn =
    unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, *mut u8, *mut u8, *mut u8) -> *mut u8;
type ListFn =
    unsafe extern "C" fn(*mut u8, *mut u8, *mut u8, *mut u8, *mut u8, *mut u8, *mut u8) -> *mut u8;
type StoreFn = unsafe extern "C" fn(*mut u8) -> *mut u8;

struct Originals {
    menu: MenuFn,
    state: StateFn,
    section: SectionFn,
    list: ListFn,
}

static ORIGINALS: OnceLock<Originals> = OnceLock::new();
static STORE: OnceLock<usize> = OnceLock::new();
static DUMPS: AtomicU8 = AtomicU8::new(0);
static MENU_LOGS: AtomicU8 = AtomicU8::new(0);
static SECTION_LOGS: AtomicU8 = AtomicU8::new(0);
static LIST_LOGS: AtomicU8 = AtomicU8::new(0);
static ROW_DUMPS: AtomicU8 = AtomicU8::new(0);

thread_local! {
    /// The DM section render is building rows right now.
    static CAPTURING: Cell<bool> = const { Cell::new(false) };
    /// The channel ids the row views asked menus for, in build order.
    static IDS: RefCell<Vec<u64>> = const { RefCell::new(Vec::new()) };
}

pub fn install(base: usize, a: &Anchors) {
    // The pinning itself is not implemented yet; the hooks below only record
    // what the DM sidebar does, and only when asked to.
    if !debug() {
        log::append_loader("event=pindms.idle reason=not_implemented");
        return;
    }
    let d = &a.dms;
    let (Some(menu), Some(state), Some(section), Some(list), Some(store)) =
        (d.menu, d.state, d.section, d.list, d.store)
    else {
        log::append_loader("event=pindms.skip reason=no_anchor");
        return;
    };
    let at = |rva: u32| base + rva as usize;
    let _ = STORE.set(at(store));

    let mut installed = Vec::new();
    for (name, rva, hook) in [
        ("menu", menu, menu_hook as *const () as usize),
        ("state", state, state_hook as *const () as usize),
        ("section", section, section_hook as *const () as usize),
        ("list", list, list_hook as *const () as usize),
    ] {
        // SAFETY: `rva` is the start of the function the anchor names and the
        // hook has its ABI; Phoenix is suspended at load.
        match unsafe { Detour::install(at(rva), hook) } {
            Ok(detour) => installed.push(detour),
            Err(e) => {
                log::append_loader(&format!(
                    "event=pindms.fail what=detour name={name} rva={rva:#x} error={e}"
                ));
                for detour in installed {
                    // SAFETY: as for the install; nothing has run them yet.
                    let _ = unsafe { detour.uninstall() };
                }
                return;
            }
        }
    }
    let t: Vec<usize> = installed.iter().map(|d| d.trampoline).collect();
    // SAFETY: each trampoline runs its original with the original's ABI.
    let originals = unsafe {
        Originals {
            menu: core::mem::transmute::<
                usize,
                unsafe extern "C" fn(*mut u8, *const u8, *mut u8, *mut u8, *mut u8) -> *mut u8,
            >(t[0]),
            state: core::mem::transmute::<
                usize,
                unsafe extern "C" fn(*mut u8, *mut u8, *mut u8) -> *mut u8,
            >(t[1]),
            section: core::mem::transmute::<
                usize,
                unsafe extern "C" fn(
                    *mut u8,
                    *mut u8,
                    *mut u8,
                    *mut u8,
                    *mut u8,
                    *mut u8,
                ) -> *mut u8,
            >(t[2]),
            list: core::mem::transmute::<
                usize,
                unsafe extern "C" fn(
                    *mut u8,
                    *mut u8,
                    *mut u8,
                    *mut u8,
                    *mut u8,
                    *mut u8,
                    *mut u8,
                ) -> *mut u8,
            >(t[3]),
        }
    };
    let _ = ORIGINALS.set(originals);
    // The detours stay for the life of the process.
    core::mem::forget(installed);
    log::append_loader(&format!(
        "event=pindms.ok menu={menu:#x} state={state:#x} section={section:#x} list={list:#x} store={store:#x}"
    ));
}

fn originals() -> &'static Originals {
    ORIGINALS.get().expect("hooks run only after install")
}

fn debug() -> bool {
    std::env::var_os("RUSTCORD_DM_DEBUG").is_some_and(|v| v == "1")
}

/// Builds the context menu for one DM row. The first word of `row` (the 0x98
/// row context) is the channel id. The menu value is built into `out`.
unsafe extern "C" fn menu_hook(
    out: *mut u8,
    channel: *const u8,
    row: *mut u8,
    a4: *mut u8,
    a5: *mut u8,
) -> *mut u8 {
    if CAPTURING.with(Cell::get)
        && let Some(id) = unsafe { channel_id(channel) }
    {
        IDS.with(|ids| ids.borrow_mut().push(id));
    }
    // SAFETY: forwards the arguments verbatim.
    let result = unsafe { (originals().menu)(out, channel, row, a4, a5) };
    if debug() && toggles::get("plugins.PinDMs.enabled") && MENU_LOGS.fetch_add(1, Relaxed) < 8 {
        // SAFETY: `row` is the 0x98 row context and `out` the built menu.
        unsafe { dump_menu(out, channel, row) };
    }
    result
}

/// The DM section render: it builds one element per row and returns them in a
/// `Vec<AnyElement>` at `out`. While it runs, the row views ask for their
/// menus, which gives the channel ids in build order.
unsafe extern "C" fn section_hook(
    out: *mut u8,
    a2: *mut u8,
    a3: *mut u8,
    a4: *mut u8,
    a5: *mut u8,
    a6: *mut u8,
) -> *mut u8 {
    IDS.with(|ids| ids.borrow_mut().clear());
    CAPTURING.with(|on| on.set(true));
    // SAFETY: forwards the arguments verbatim.
    let result = unsafe { (originals().section)(out, a2, a3, a4, a5, a6) };
    CAPTURING.with(|on| on.set(false));
    if debug() && SECTION_LOGS.fetch_add(1, Relaxed) < 2 {
        let ids = IDS.with(|ids| ids.borrow().clone());
        // SAFETY: the render wrote its `Vec` (cap, ptr, len) to `out`.
        let (cap, ptr, len) = unsafe {
            (
                out.cast::<u64>().read_unaligned(),
                out.add(8).cast::<u64>().read_unaligned(),
                out.add(0x10).cast::<u64>().read_unaligned(),
            )
        };
        let list: Vec<String> = ids.iter().map(|id| format!("{id:#x}")).collect();
        log::append_loader(&format!(
            "event=pindms.section vec=cap{cap} ptr{ptr:#x} len{len} ids={} [{}]",
            ids.len(),
            list.join(" ")
        ));
    }
    result
}

/// One DM list row, by index. It reads the store row and renders it, calling
/// the row view (and so the menu builder) for its channel.
unsafe extern "C" fn list_hook(
    out: *mut u8,
    props: *mut u8,
    state: *mut u8,
    index: *mut u8,
    a5: *mut u8,
    a6: *mut u8,
    a7: *mut u8,
) -> *mut u8 {
    IDS.with(|ids| ids.borrow_mut().clear());
    CAPTURING.with(|on| on.set(true));
    // SAFETY: forwards the arguments verbatim.
    let result = unsafe { (originals().list)(out, props, state, index, a5, a6, a7) };
    CAPTURING.with(|on| on.set(false));
    if debug() {
        let ids = IDS.with(|ids| ids.borrow().clone());
        if LIST_LOGS.fetch_add(1, Relaxed) < 16 {
            let list: Vec<String> = ids.iter().map(|id| format!("{id:#x}")).collect();
            log::append_loader(&format!(
                "event=pindms.list index={:#x} ids=[{}]",
                index as usize,
                list.join(" ")
            ));
        }
        if ROW_DUMPS.fetch_add(1, Relaxed) < 2 {
            // SAFETY: `state` is the list's state value.
            unsafe { dump_store(state) };
        }
    }
    result
}

/// Logs the DM store's row array.
///
/// # Safety
/// `state` must be the DM list state the row render received.
unsafe fn dump_store(state: *mut u8) {
    if !readable(state as usize, 0x4C8 + 8) {
        return;
    }
    let Some(&address) = STORE.get() else {
        return;
    };
    // SAFETY: the accessor's address was resolved from this image.
    let accessor: StoreFn = unsafe { core::mem::transmute(address) };
    // SAFETY: `state + 0x4C8` is the entity the list itself passes.
    let store = unsafe { accessor(state.add(0x4C8)) };
    if !readable(store as usize, 0x68) {
        return;
    }
    // SAFETY: `readable` checked the store header.
    let (ptr, len) = unsafe {
        (
            store.add(0x58).cast::<u64>().read_unaligned() as usize,
            store.add(0x60).cast::<u64>().read_unaligned() as usize,
        )
    };
    log::append_loader(&format!(
        "event=pindms.store at={:#x} ptr={ptr:#x} len={len}",
        store as usize
    ));
    if !readable(ptr, len.saturating_mul(0x20)) {
        return;
    }
    for n in 0..len.min(16) {
        let at = ptr + n * 0x20;
        // SAFETY: `readable` checked the whole array.
        let w = unsafe { core::slice::from_raw_parts(at as *const u64, 4) };
        log::append_loader(&format!(
            "event=pindms.rrow i={n} words={:016x},{:016x},{:016x},{:016x}",
            w[0], w[1], w[2], w[3]
        ));
        let payload = w[1] as usize;
        if readable(payload, 0x40) {
            // SAFETY: `readable` checked the payload.
            let p = unsafe { core::slice::from_raw_parts(payload as *const u64, 8) };
            log::append_loader(&format!(
                "event=pindms.prow i={n} at={payload:#x} words={:016x},{:016x},{:016x},{:016x},{:016x},{:016x},{:016x},{:016x}",
                p[0], p[1], p[2], p[3], p[4], p[5], p[6], p[7]
            ));
        }
        if readable(payload, 0x200) {
            // SAFETY: `readable` checked the payload.
            let p = unsafe { core::slice::from_raw_parts(payload as *const u64, 0x200 / 8) };
            let ids: Vec<String> = p
                .iter()
                .enumerate()
                .filter(|&(_, w)| (0x0100_0000_0000_0000u64..=0x1fff_ffff_ffff_ffffu64).contains(w))
                .map(|(o, w)| format!("+{:#x}={w:#x}", o * 8))
                .collect();
            if !ids.is_empty() {
                log::append_loader(&format!("event=pindms.pids i={n} ids=[{}]", ids.join(" ")));
            }
        }
    }
}

/// The channel id inside the row's channel value.
///
/// # Safety
/// `channel` must be the channel value the row view passes to the menu.
unsafe fn channel_id(channel: *const u8) -> Option<u64> {
    if !readable(channel as usize, 0x20) {
        return None;
    }
    // SAFETY: `readable` checked the range.
    Some(unsafe { channel.add(0x18).cast::<u64>().read_unaligned() })
}

/// Logs the row context and the built menu value, once.
///
/// # Safety
/// `out` is the built context menu, `row` the 0x98 row context and `channel`
/// the row's channel value.
unsafe fn dump_menu(out: *const u8, channel: *const u8, row: *const u8) {
    if readable(channel as usize, 0x100) {
        let ch = unsafe { core::slice::from_raw_parts(channel.cast::<u64>(), 0x100 / 8) };
        let hex: String = ch.iter().map(|w| format!("{w:016x} ")).collect();
        let ids: Vec<String> = ch
            .iter()
            .enumerate()
            .filter(|&(_, w)| (0x0100_0000_0000_0000u64..=0x1fff_ffff_ffff_ffffu64).contains(w))
            .map(|(n, w)| format!("+{:#x}={w:#x}", n * 8))
            .collect();
        log::append_loader(&format!(
            "event=pindms.channel at={:#x} ids=[{}] words={hex}",
            channel as usize,
            ids.join(" ")
        ));
    }
    let context = unsafe { core::slice::from_raw_parts(row.cast::<u64>(), 0x98 / 8) };
    let hex: String = context.iter().map(|w| format!("{w:016x} ")).collect();
    log::append_loader(&format!(
        "event=pindms.menu row={:#x} words={hex}",
        row as usize
    ));
    let value = unsafe { core::slice::from_raw_parts(out, 4) };
    log::append_loader(&format!(
        "event=pindms.menuv value={:016x},{:016x},{:016x},{:016x}",
        value[0], value[1], value[2], value[3]
    ));
}

/// Copies the cached `dm_rows` state (0x118 bytes) into `out`.
unsafe extern "C" fn state_hook(out: *mut u8, state: *mut u8, select: *mut u8) -> *mut u8 {
    // SAFETY: forwards the arguments verbatim.
    let result = unsafe { (originals().state)(out, state, select) };
    if debug() && DUMPS.fetch_add(1, Relaxed) < 2 {
        // SAFETY: the original filled `out` with the 0x118-byte state.
        unsafe { dump_state(out) };
    }
    result
}

/// Logs the state words and any plausible `{cap, ptr, len}` triples with the
/// rows they point at.
///
/// # Safety
/// `out` must point at the 0x118-byte state the original wrote.
unsafe fn dump_state(out: *const u8) {
    let words = unsafe { core::slice::from_raw_parts(out.cast::<u64>(), 0x118 / 8) };
    let hex: String = words.iter().map(|w| format!("{w:016x} ")).collect();
    log::append_loader(&format!("event=pindms.state words={hex}"));

    for n in 0..words.len().saturating_sub(2) {
        let (a, b, c) = (words[n], words[n + 1], words[n + 2]);
        // This image's `Vec` layout is `{cap, ptr, len}`; some values are
        // `{ptr, cap, len}`. Try both.
        for (cap, ptr, len) in [(a, b, c), (b, a, c)] {
            let (cap, ptr, len) = (cap as usize, ptr as usize, len as usize);
            if !(1..=4096).contains(&cap) || len == 0 || len > cap {
                continue;
            }
            if !readable(ptr, len * 0x20) {
                continue;
            }
            log::append_loader(&format!(
                "event=pindms.vec at=+{:#x} cap={cap} ptr={ptr:#x} len={len}",
                n * 8
            ));
            dump_rows(ptr, len);
        }
    }
}

/// Four words of the first rows of a candidate vector.
fn dump_rows(ptr: usize, len: usize) {
    for n in 0..len.min(8) {
        let at = ptr + n * 0x20;
        if !readable(at, 0x20) {
            break;
        }
        // SAFETY: `readable` checked the range.
        let w = unsafe { core::slice::from_raw_parts(at as *const u64, 4) };
        log::append_loader(&format!(
            "event=pindms.row i={n} at={at:#x} words={:016x},{:016x},{:016x},{:016x}",
            w[0], w[1], w[2], w[3]
        ));
    }
}

/// Whether `len` bytes at `ptr` are committed and readable.
pub(crate) fn readable(ptr: usize, len: usize) -> bool {
    use windows_sys::Win32::System::Memory::{
        MEM_COMMIT, MEMORY_BASIC_INFORMATION, PAGE_GUARD, PAGE_NOACCESS, VirtualQuery,
    };
    if ptr == 0 || len == 0 {
        return false;
    }
    let end = ptr.saturating_add(len);
    let mut at = ptr;
    while at < end {
        let mut info = unsafe { core::mem::zeroed::<MEMORY_BASIC_INFORMATION>() };
        // SAFETY: a valid out pointer and its size.
        let asked = unsafe {
            VirtualQuery(
                at as *const c_void,
                &mut info,
                core::mem::size_of::<MEMORY_BASIC_INFORMATION>(),
            )
        };
        if asked == 0
            || info.State != MEM_COMMIT
            || info.Protect & (PAGE_NOACCESS | PAGE_GUARD) != 0
        {
            return false;
        }
        let next = info.BaseAddress as usize + info.RegionSize;
        if next <= at {
            return false;
        }
        at = next;
    }
    true
}
