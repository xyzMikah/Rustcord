//! MessageLogger's rows in the message right-click menu, as Vencord's.
//! Deleted: "Clear Message", "Toggle Deleted Highlight", "Clear Message
//! History". Edited: "Clear Message", "Clear Message History". The clears
//! are red with a bin, as Discord's "Delete Message".
//!
//! `discord-desktop-chat\chat\context_menu.rs`:
//! - 0x6d81985 adds the message menu's entries. Its `state` keeps the
//!   channel at +0x80 and the message at +0x88 ("Copy ID" copies +0x88).
//! - Inside it, 0x6b838ff `(menu, &mut Vec<Vec<Item>>)` sets the menu's
//!   sections. While the message menu is built, one more section is pushed.
//! - An item (0x210 bytes) is made by 0x6b86e96 `(item, label, 0, 0,
//!   &closure)`: tag 2, then the click handler as an `Rc<dyn Fn>` at
//!   +0x10/+0x18. Rustcord's own handler takes its place; the closure box
//!   Phoenix made is left alone (a few bytes per menu).
//! - 0x6aaf818 `(out, item, id, id_len)` gives it an element id.
//! - Then, as "Delete Message": 0x72a97d4 `(out, item, icon)` (bin 0x281),
//!   0x1490c65 `(out, item, 1)`, 0x72a97f6 `(out, item, 2)` (2: danger, red).

use core::cell::Cell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

use rustcord_hook::Detour;
use rustcord_shared::log as rlog;

const ENTRIES: (usize, &[u8]) = (
    0x6d81985,
    &[
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0xb8, 0x38, 0x11,
        0x00, 0x00,
    ],
);
const SECTIONS: (usize, &[u8]) = (
    0x6b838ff,
    &[
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
        0xa8, 0x02,
    ],
);
const ITEM_NEW: (usize, &[u8]) = (0x6b86e96, &[0x55, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x18, 0x02, 0x00, 0x00]);
const ITEM_ID: (usize, &[u8]) = (0x6aaf818, &[0x55, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec, 0x78, 0x02, 0x00, 0x00]);
/// `__rust_alloc(align, size)`, as Phoenix's own `Vec`s use.
const ALLOC: (usize, &[u8]) = (0x64345c, &[0x56, 0x57, 0x48, 0x83, 0xec, 0x28, 0x48, 0x89, 0xce]);
const ICON: (usize, &[u8]) = (0x72a97d4, &[0x56, 0x48, 0x83, 0xec, 0x30, 0x48, 0x89, 0xce, 0x48, 0x8d, 0x44, 0x24, 0x2e, 0x66, 0x44, 0x89, 0x00]);
const FLAG: (usize, &[u8]) = (0x1490c65, &[0x56, 0x48, 0x83, 0xec, 0x30, 0x48, 0x89, 0xce, 0x48, 0x8d, 0x44, 0x24, 0x2f, 0x44, 0x88, 0x00, 0x49, 0x89, 0xc0, 0xe8, 0x6b, 0xd6, 0xec, 0xff]);
const VARIANT: (usize, &[u8]) = (0x72a97f6, &[0x56, 0x48, 0x83, 0xec, 0x30, 0x48, 0x89, 0xce, 0x48, 0x8d, 0x44, 0x24, 0x2f, 0x44, 0x88, 0x00, 0x49, 0x89, 0xc0, 0xe8, 0xc3, 0x96, 0xed, 0xff]);
/// "Delete Message"'s bin icon and its danger variant.
const BIN: u16 = 0x281;
const DANGER: u8 = 2;
/// `Vec<Vec<Item>>::push(&mut vec, &item_vec)`.
const PUSH_SECTION: (usize, &[u8]) = (0x1f971cc, &[0x55, 0x56, 0x57, 0x48, 0x83, 0xec, 0x30]);

/// Where the menu's state keeps the channel and the message.
const CHANNEL_ID: usize = 0x80;
const MESSAGE_ID: usize = 0x88;

const ITEM: usize = 0x210;
const HANDLER: usize = 0x10;

type EntriesFn = unsafe extern "C" fn(usize, usize, usize, usize, usize, usize, usize, usize) -> usize;
type SectionsFn = unsafe extern "C" fn(usize, usize, usize, usize) -> usize;
type ItemNewFn = unsafe extern "C" fn(*mut u8, *mut u8, u8, u8, *mut u8) -> *mut u8;
type ItemIdFn = unsafe extern "C" fn(*mut u8, *mut u8, *const u8, usize) -> *mut u8;
type AllocFn = unsafe extern "C" fn(usize, usize) -> *mut u8;
type PushFn = unsafe extern "C" fn(usize, *const RawVec);
type IconFn = unsafe extern "C" fn(*mut u8, *mut u8, u16) -> *mut u8;
type ByteFn = unsafe extern "C" fn(*mut u8, *mut u8, u8) -> *mut u8;

struct Fns {
    item_new: ItemNewFn,
    item_id: ItemIdFn,
    alloc: AllocFn,
    push: PushFn,
    icon: IconFn,
    flag: ByteFn,
    variant: ByteFn,
}

static ORIG_ENTRIES: OnceLock<EntriesFn> = OnceLock::new();
static ORIG_SECTIONS: OnceLock<SectionsFn> = OnceLock::new();
static FNS: OnceLock<Fns> = OnceLock::new();

thread_local! {
    /// The message (id, channel) whose menu is being built.
    static BUILDING: Cell<Option<(u64, u64)>> = const { Cell::new(None) };
}

/// The message the open menu is for: its rows act on it.
static TARGET_ID: AtomicUsize = AtomicUsize::new(0);

#[repr(C)]
struct RawVec {
    cap: usize,
    ptr: *mut u8,
    len: usize,
}

#[repr(C, align(16))]
struct Buf<const N: usize>([u8; N]);

pub fn install(base: usize) {
    let all = [ENTRIES, SECTIONS, ITEM_NEW, ITEM_ID, ALLOC, PUSH_SECTION, ICON, FLAG, VARIANT];
    for (rva, head) in all {
        // SAFETY: inside the image's code section.
        let found = unsafe { core::slice::from_raw_parts((base + rva) as *const u8, head.len()) };
        if found != head {
            rlog::append_loader(&format!("event=messagelogger.menu_skip reason=bytes at={rva:#x}"));
            return;
        }
    }
    // SAFETY: function starts, checked above; Phoenix is suspended.
    unsafe {
        let _ = FNS.set(Fns {
            item_new: core::mem::transmute::<usize, ItemNewFn>(base + ITEM_NEW.0),
            item_id: core::mem::transmute::<usize, ItemIdFn>(base + ITEM_ID.0),
            alloc: core::mem::transmute::<usize, AllocFn>(base + ALLOC.0),
            push: core::mem::transmute::<usize, PushFn>(base + PUSH_SECTION.0),
            icon: core::mem::transmute::<usize, IconFn>(base + ICON.0),
            flag: core::mem::transmute::<usize, ByteFn>(base + FLAG.0),
            variant: core::mem::transmute::<usize, ByteFn>(base + VARIANT.0),
        });
        match Detour::install(base + SECTIONS.0, on_sections as *const () as usize) {
            Ok(d) => {
                let _ = ORIG_SECTIONS.set(core::mem::transmute::<usize, SectionsFn>(d.trampoline));
                core::mem::forget(d);
            }
            Err(e) => {
                rlog::append_loader(&format!("event=messagelogger.menu_fail error={e}"));
                return;
            }
        }
        match Detour::install(base + ENTRIES.0, on_entries as *const () as usize) {
            Ok(d) => {
                let _ = ORIG_ENTRIES.set(core::mem::transmute::<usize, EntriesFn>(d.trampoline));
                core::mem::forget(d);
            }
            Err(e) => {
                rlog::append_loader(&format!("event=messagelogger.menu_fail error={e}"));
                return;
            }
        }
    }
    rlog::append_loader("event=messagelogger.menu_ok");
}

/// Reads a word, or `None` when the memory is not readable.
fn word(at: usize) -> Option<u64> {
    if at < 0x10000 || !crate::mem::readable(at, 8) {
        return None;
    }
    // SAFETY: checked readable.
    Some(unsafe { (at as *const u64).read_unaligned() })
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn on_entries(
    out: usize,
    state: usize,
    a3: usize,
    a4: usize,
    a5: usize,
    a6: usize,
    a7: usize,
    a8: usize,
) -> usize {
    let target = match (word(state + MESSAGE_ID), word(state + CHANNEL_ID)) {
        (Some(id), Some(channel)) if id != 0 => Some((id, channel)),
        _ => None,
    };
    let outer = BUILDING.with(|b| b.replace(target));
    let original = ORIG_ENTRIES.get().expect("set before the hook runs");
    // SAFETY: forwarded unchanged.
    let ret = unsafe { original(out, state, a3, a4, a5, a6, a7, a8) };
    BUILDING.with(|b| b.set(outer));
    ret
}

unsafe extern "C" fn on_sections(menu: usize, sections: usize, a3: usize, a4: usize) -> usize {
    if let Some((id, channel)) = BUILDING.with(|b| b.take()) {
        let rows = std::panic::catch_unwind(|| rows(id)).unwrap_or_default();
        rlog::append_loader(&format!("event=messagelogger.menu id={id} channel={channel} rows={}", rows.len()));
        if !rows.is_empty() && super::on() && crate::settings::ui_ready() {
            TARGET_ID.store(id as usize, Relaxed);
            // SAFETY: Phoenix's UI thread, inside its menu build; `sections`
            // is the `Vec` the menu is about to take.
            unsafe { push_section(sections, id, &rows) };
        }
    }
    let original = ORIG_SECTIONS.get().expect("set before the hook runs");
    // SAFETY: forwarded unchanged.
    unsafe { original(menu, sections, a3, a4) }
}

// --- The rows -------------------------------------------------------------------

#[derive(Clone, Copy, PartialEq, Debug)]
enum Act {
    ClearMessage,
    ToggleHighlight,
    ClearAll,
}

const ACTS: [Act; 3] = [Act::ClearMessage, Act::ToggleHighlight, Act::ClearAll];

impl Act {
    fn label(self) -> &'static str {
        match self {
            Act::ClearMessage => "Clear Message",
            Act::ToggleHighlight => "Toggle Deleted Highlight",
            Act::ClearAll => "Clear Message History",
        }
    }

    fn id(self) -> &'static str {
        match self {
            Act::ClearMessage => "rc-ml-clear",
            Act::ToggleHighlight => "rc-ml-highlight",
            Act::ClearAll => "rc-ml-clear-all",
        }
    }

    /// The bin and red, as "Delete Message", for the clears; an eye for the
    /// highlight.
    fn danger(self) -> bool {
        self != Act::ToggleHighlight
    }
}

/// Deleted: Clear Message, Toggle Deleted Highlight, Clear Message History.
/// Edited: Clear Message, Clear Message History.
fn rows(id: u64) -> Vec<Act> {
    let deleted = super::is_deleted(id);
    let edited = !super::edits(id).is_empty();
    match (deleted, edited) {
        (true, _) => vec![Act::ClearMessage, Act::ToggleHighlight, Act::ClearAll],
        (false, true) => vec![Act::ClearMessage, Act::ClearAll],
        (false, false) => Vec::new(),
    }
}

/// A never-freed `Rc` box per row: Phoenix counts on it, it is never dropped.
#[repr(C)]
struct RcBox {
    strong: AtomicUsize,
    weak: AtomicUsize,
    act: usize,
}

const FOREVER: usize = 1 << 40;

static BOXES: [RcBox; 3] = {
    const fn b(act: usize) -> RcBox {
        RcBox {
            strong: AtomicUsize::new(FOREVER),
            weak: AtomicUsize::new(FOREVER),
            act,
        }
    }
    [b(0), b(1), b(2)]
};

/// A boxed `dyn Fn`'s vtable: drop, size, align, `call_once`, `call_mut`,
/// `call`.
#[repr(C)]
struct ClickVtable {
    drop: unsafe extern "C" fn(*mut u8),
    size: usize,
    align: usize,
    calls: [unsafe extern "C" fn(*const usize, *const c_void, *mut c_void, *mut c_void); 3],
}

static VTABLE: ClickVtable = ClickVtable {
    drop: drop_nothing,
    size: size_of::<usize>(),
    align: align_of::<usize>(),
    calls: [clicked, clicked, clicked],
};

unsafe extern "C" fn drop_nothing(_: *mut u8) {}

/// `data` is the box's value: the row's index in `ACTS`.
unsafe extern "C" fn clicked(data: *const usize, _: *const c_void, _: *mut c_void, _: *mut c_void) {
    // SAFETY: `data` points at the `act` of one of `BOXES`.
    let Some(&act) = ACTS.get(unsafe { *data }) else {
        return;
    };
    let id = TARGET_ID.load(Relaxed) as u64;
    rlog::append_loader(&format!("event=messagelogger.menu_click act={act:?}"));
    let _ = std::panic::catch_unwind(|| match act {
        Act::ClearMessage => super::clear_message(id),
        Act::ToggleHighlight => super::toggle_real(id),
        Act::ClearAll => super::clear_all(),
    });
}

/// Pushes one section with `rows` onto the menu's sections.
///
/// # Safety
/// Phoenix's UI thread, in the message menu's build; `sections` is its
/// `Vec<Vec<Item>>`.
unsafe fn push_section(sections: usize, target: u64, rows: &[Act]) {
    let Some(fns) = FNS.get() else { return };
    let ui = crate::settings::ui_fns();
    // SAFETY: Phoenix's allocator, as its own `Vec<Item>` uses.
    let items = unsafe { (fns.alloc)(8, ITEM * rows.len()) };
    if items.is_null() {
        return;
    }
    for (n, &act) in rows.iter().enumerate() {
        let index = ACTS.iter().position(|&a| a == act).unwrap_or(0);
        let mut label = Buf::<0x40>([0; 0x40]);
        let mut closure = Buf::<0x80>([0; 0x80]);
        let mut raw = Buf::<ITEM>([0; ITEM]);
        let text = act.label();
        let id = act.id();
        // SAFETY: as Phoenix builds an item: the label moves into it; the
        // closure box it makes from `closure` (zeros) is never called, as
        // Rustcord's handler takes its place before anyone sees the item.
        unsafe {
            (ui.literal)(label.0.as_mut_ptr(), text.as_ptr(), text.len());
            (fns.item_new)(raw.0.as_mut_ptr(), label.0.as_mut_ptr(), 0, 0, closure.0.as_mut_ptr());
            let slot = raw.0.as_mut_ptr().add(HANDLER);
            slot.cast::<*const RcBox>().write_unaligned(&BOXES[index]);
            slot.add(8).cast::<*const ClickVtable>().write_unaligned(&VTABLE);
            // Each step moves the item from one buffer to the other.
            let mut other = Buf::<ITEM>([0; ITEM]);
            (fns.item_id)(other.0.as_mut_ptr(), raw.0.as_mut_ptr(), id.as_ptr(), id.len());
            let icon = if act.danger() {
                BIN
            } else {
                let name = if super::shown_real(target) { "Eye" } else { "EyeSlash" };
                crate::settings::icon(name).unwrap_or(BIN)
            };
            (fns.icon)(raw.0.as_mut_ptr(), other.0.as_mut_ptr(), icon);
            if act.danger() {
                (fns.flag)(other.0.as_mut_ptr(), raw.0.as_mut_ptr(), 1);
                (fns.variant)(items.add(n * ITEM), other.0.as_mut_ptr(), DANGER);
            } else {
                (fns.flag)(items.add(n * ITEM), raw.0.as_mut_ptr(), 1);
            }
        }
    }
    let section = RawVec {
        cap: rows.len(),
        ptr: items,
        len: rows.len(),
    };
    // SAFETY: the section moves into the menu's `Vec`.
    unsafe { (fns.push)(sections, &section) };
}
