//! MessageLogger's rows in the message right-click menu, as Vencord's.
//! Deleted: "Clear Message", "Toggle Deleted Highlight", "Clear Message
//! History". Edited: "Clear Message", "Clear Message History". The clears
//! are red with a bin, as Discord's "Delete Message".
//!
//! `discord-desktop-chat\chat\context_menu.rs`:
//! - One function adds the message menu's entries. Its `state` keeps the
//!   channel and the message ("Copy ID" copies the message).
//! - Inside it, `(menu, &mut Vec<Vec<Item>>)` sets the menu's sections.
//!   While the message menu is built, one more section is pushed.
//! - An item with a click handler is a word 2, a word 0, the handler as an
//!   `Rc<dyn Fn>`, then the body `(out, label, 0, 0)` makes.
//! - `(out, item, id, id_len)` gives it an element id.
//! - Then, as "Delete Message": `(out, item, icon)` with the bin, and
//!   `(out, item, 2)` (2: danger, red).

use core::cell::Cell;
use core::ffi::c_void;
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

use rustcord_shared::anchors::Anchors;
use rustcord_shared::log as rlog;

use crate::health;

/// "Delete Message"'s danger variant.
const DANGER: u8 = 2;
/// Its icon.
const BIN: &str = "Trash";

/// An item's tag when it has a click handler, and where the handler goes.
const CLICKABLE: usize = 2;
const HANDLER: usize = 0x10;
/// Room for an item or its body, whatever this build's size.
const ROOM: usize = 0x400;

type EntriesFn = unsafe extern "C" fn(usize, usize, usize, usize, usize, usize, usize, usize) -> usize;
type SectionsFn = unsafe extern "C" fn(usize, usize, usize, usize) -> usize;
type BodyFn = unsafe extern "C" fn(*mut u8, *mut u8, u8, u8) -> *mut u8;
type ItemIdFn = unsafe extern "C" fn(*mut u8, *mut u8, *const u8, usize) -> *mut u8;
type IconFn = unsafe extern "C" fn(*mut u8, *mut u8, u16) -> *mut u8;
type ByteFn = unsafe extern "C" fn(*mut u8, *mut u8, u8) -> *mut u8;

struct Fns {
    /// Where the menu's state keeps the channel and the message.
    channel: usize,
    message: usize,
    /// An item's size, and where its body starts.
    size: usize,
    body_at: usize,
    body: BodyFn,
    item_id: ItemIdFn,
    icon: IconFn,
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

pub fn install(base: usize, a: &Anchors) {
    const NAME: &str = "MessageLogger (right-click menu)";
    let p = &a.plugins;
    let need = |what, rva| health::need(NAME, what, rva);
    let (Some(entries), Some(sections), Some(channel), Some(message)) = (
        need("message menu", p.menu),
        need("message menu sections", p.menu_sections),
        need("message menu's channel", p.menu_channel),
        need("message menu's message", p.menu_message),
    ) else {
        return;
    };
    let (Some(body), Some(body_at), Some(size), Some(item_id), Some(icon), Some(variant)) = (
        need("menu item", p.item_base),
        need("menu item body", p.item_body),
        need("menu item size", p.item_size),
        need("menu item id", p.item_id),
        need("menu item icon", p.item_icon),
        need("menu item variant", p.item_variant),
    ) else {
        return;
    };
    if size > ROOM || body_at < HANDLER + 16 || body_at >= size {
        health::off(NAME, "menu items have an unknown layout");
        return;
    }
    // SAFETY: function starts, found in this exact file; Phoenix is
    // suspended. Each is used with its own ABI.
    unsafe {
        let _ = FNS.set(Fns {
            channel,
            message,
            size,
            body_at,
            body: core::mem::transmute::<usize, BodyFn>(base + body),
            item_id: core::mem::transmute::<usize, ItemIdFn>(base + item_id),
            icon: core::mem::transmute::<usize, IconFn>(base + icon),
            variant: core::mem::transmute::<usize, ByteFn>(base + variant),
        });
        let Some(next) = health::hook(NAME, "menu sections", base + sections, on_sections as *const () as usize)
        else {
            return;
        };
        let _ = ORIG_SECTIONS.set(core::mem::transmute::<usize, SectionsFn>(next));
        let Some(next) = health::hook(NAME, "message menu", base + entries, on_entries as *const () as usize)
        else {
            return;
        };
        let _ = ORIG_ENTRIES.set(core::mem::transmute::<usize, EntriesFn>(next));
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
    let target = FNS.get().and_then(|f| {
        let id = word(state + f.message).filter(|&id| id != 0)?;
        Some((id, word(state + f.channel)?))
    });
    let outer = BUILDING.with(|b| b.replace(target));
    let original = ORIG_ENTRIES.get().expect("set before the hook runs");
    // SAFETY: forwarded unchanged.
    let ret = unsafe { original(out, state, a3, a4, a5, a6, a7, a8) };
    BUILDING.with(|b| b.set(outer));
    ret
}

unsafe extern "C" fn on_sections(menu: usize, sections: usize, a3: usize, a4: usize) -> usize {
    if let Some((id, _channel)) = BUILDING.with(|b| b.take()) {
        let rows = std::panic::catch_unwind(|| rows(id)).unwrap_or_default();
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
    let Some(bin) = crate::settings::icon(BIN) else {
        return;
    };
    let ui = crate::settings::ui_fns();
    // SAFETY: Phoenix's allocator, as its own `Vec<Item>` uses.
    let items = unsafe { (ui.alloc)(fns.size * rows.len(), 8) }.cast::<u8>();
    if items.is_null() {
        return;
    }
    for (n, &act) in rows.iter().enumerate() {
        let index = ACTS.iter().position(|&a| a == act).unwrap_or(0);
        let mut label = Buf::<0x40>([0; 0x40]);
        let mut raw = Buf::<ROOM>([0; ROOM]);
        let mut other = Buf::<ROOM>([0; ROOM]);
        let text = act.label();
        let id = act.id();
        // SAFETY: as Phoenix builds an item: the label moves into the body,
        // and each step moves the item from one buffer to the other.
        unsafe {
            let item = raw.0.as_mut_ptr();
            let moved = other.0.as_mut_ptr();
            (ui.literal)(label.0.as_mut_ptr(), text.as_ptr(), text.len());
            (fns.body)(item.add(fns.body_at), label.0.as_mut_ptr(), 0, 0);
            item.cast::<usize>().write_unaligned(CLICKABLE);
            item.add(8).cast::<usize>().write_unaligned(0);
            let slot = item.add(HANDLER);
            slot.cast::<*const RcBox>().write_unaligned(&BOXES[index]);
            slot.add(8).cast::<*const ClickVtable>().write_unaligned(&VTABLE);
            (fns.item_id)(moved, item, id.as_ptr(), id.len());
            let icon = if act.danger() {
                bin
            } else {
                let name = if super::shown_real(target) { "Eye" } else { "EyeSlash" };
                crate::settings::icon(name).unwrap_or(bin)
            };
            let place = items.add(n * fns.size);
            if act.danger() {
                (fns.icon)(item, moved, icon);
                (fns.variant)(place, item, DANGER);
            } else {
                (fns.icon)(place, moved, icon);
            }
        }
    }
    let section = RawVec {
        cap: rows.len(),
        ptr: items,
        len: rows.len(),
    };
    // SAFETY: `sections` is the menu's `Vec<RawVec>`; the section moves in.
    unsafe { push(sections as *mut RawVec, section) };
}

/// `Vec<Vec<Item>>::push`, with Phoenix's allocator. A full list moves to a
/// new one; the old block, a few words, is left.
///
/// # Safety
/// `list` is a live `Vec<Vec<Item>>` of Phoenix's.
unsafe fn push(list: *mut RawVec, section: RawVec) {
    // SAFETY: as above; the new block has room for every element.
    unsafe {
        let v = &mut *list;
        if v.len >= v.cap {
            let cap = v.len + 4;
            let bigger = (crate::settings::ui_fns().alloc)(cap * size_of::<RawVec>(), 8).cast::<u8>();
            if bigger.is_null() {
                return;
            }
            core::ptr::copy_nonoverlapping(v.ptr, bigger, v.len * size_of::<RawVec>());
            v.ptr = bigger;
            v.cap = cap;
        }
        v.ptr.cast::<RawVec>().add(v.len).write(section);
        v.len += 1;
    }
}
