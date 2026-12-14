//! Deleted messages in red, as Vencord's "Red text" delete style.
//!
//! `discord-desktop-message-row`'s row function (0xc02fcd0) builds one chat
//! message: a `Div` whose element id is `("msg", message id)`, made by
//! 0xc014716 `(out, name, name_len, id)`, and returns it as an `AnyElement`.
//! No other caller of 0xc014716 names its id "msg".
//!
//! A deleted message is red, like Vencord's `--text-default` override: its
//! id is read from the row's data before the row is built, and while it is
//! built the theme's text tokens take the theme's own red
//! (`text-feedback-critical`), then go back. A parent `Div`'s text colour
//! does not work: the row sets its own colours from the theme.
//!
//! The id hook notes the "msg" id to check the early id, and to put the old
//! texts of edits above the row.

use core::cell::Cell;
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

use rustcord_hook::Detour;
use rustcord_shared::log as rlog;

use crate::elements::{Div, Hsla, Scratch};

/// Where the row's data keeps the message id.
const EARLY_ID: usize = 0x7d0;
/// The text colours a deleted row takes the theme's red for, as Vencord's
/// `.messagelogger-deleted` sets `--text-default` and the rest.
const RED_TOKENS: [&str; 6] = [
    "text-default",
    "text-muted",
    "text-strong",
    "text-link",
    "interactive-icon-default",
    "embed-title",
];

/// How often the early id matched the row's id, logged now and then.
fn check_early(early: u64, id: u64) {
    use core::sync::atomic::{AtomicU64, Ordering::Relaxed};
    static SAME: AtomicU64 = AtomicU64::new(0);
    static OTHER: AtomicU64 = AtomicU64::new(0);
    if id == 0 {
        return;
    }
    let n = if early == id { &SAME } else { &OTHER };
    let total = n.fetch_add(1, Relaxed) + 1;
    if total.is_power_of_two() && total >= 8 {
        rlog::append_loader(&format!(
            "event=messagelogger.early same={} other={}",
            SAME.load(Relaxed),
            OTHER.load(Relaxed)
        ));
    }
}

const ROW: (usize, &[u8]) = (
    0xc02fcd0,
    &[
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0xb8, 0xc8, 0x16,
        0x00, 0x00,
    ],
);
const ELEMENT_ID: (usize, &[u8]) = (
    0xc014716,
    &[0x55, 0x56, 0x48, 0x81, 0xec, 0x88, 0x00, 0x00, 0x00],
);

/// gpui's `Div::child` `(out, div, child) -> out`, which moves the div.
const DIV_CHILD: (usize, &[u8]) = (
    0x9a432b0,
    &[0x55, 0x56, 0x48, 0x83, 0xec, 0x78, 0x48, 0x8d, 0x6c, 0x24, 0x70],
);
/// Where the message body gives its `chat-visit` `Div` the message's
/// content (the return address of that `child` call): the old texts go in
/// just before, under the name and above the text.
const ROOT_CHILD_SITE: usize = 0xe4716b9;

#[unsafe(no_mangle)]
static RC_ML_CHILD_NEXT: AtomicUsize = AtomicUsize::new(0);
#[unsafe(no_mangle)]
static RC_ML_CHILD_SITE: AtomicUsize = AtomicUsize::new(0);
// Every `child` call but the root's goes straight on: compared in asm.
core::arch::global_asm!(
    ".globl rc_ml_child_stub",
    "rc_ml_child_stub:",
    "mov rax, qword ptr [rsp]",
    "cmp rax, qword ptr [rip + RC_ML_CHILD_SITE]",
    "je 2f",
    "jmp qword ptr [rip + RC_ML_CHILD_NEXT]",
    "2:",
    "jmp rc_ml_on_root_child",
);

unsafe extern "C" {
    fn rc_ml_child_stub();
}

type ChildFn = unsafe extern "C" fn(*mut u8, *mut u8, *mut u8) -> *mut u8;


type RowFn = unsafe extern "C" fn(
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
    usize,
) -> usize;
type IdFn = unsafe extern "C" fn(usize, *const u8, usize, u64) -> usize;

static ORIG_ROW: OnceLock<RowFn> = OnceLock::new();
static ORIG_ID: OnceLock<IdFn> = OnceLock::new();

thread_local! {
    /// The message whose row is being built; 0 outside a row.
    static ROW_ID: Cell<u64> = const { Cell::new(0) };
    /// The edited message whose row is being built, for its root's content.
    static EDITED: Cell<u64> = const { Cell::new(0) };
}

pub fn install(base: usize) {
    for (rva, head) in [ROW, ELEMENT_ID] {
        // SAFETY: inside the image's code section.
        let found = unsafe { core::slice::from_raw_parts((base + rva) as *const u8, head.len()) };
        if found != head {
            rlog::append_loader(&format!("event=messagelogger.row_skip reason=bytes at={rva:#x}"));
            return;
        }
    }
    // SAFETY: function starts, checked above; Phoenix is suspended.
    unsafe {
        match Detour::install(base + ELEMENT_ID.0, on_element_id as *const () as usize) {
            Ok(d) => {
                let _ = ORIG_ID.set(core::mem::transmute::<usize, IdFn>(d.trampoline));
                core::mem::forget(d);
            }
            Err(e) => {
                rlog::append_loader(&format!("event=messagelogger.row_fail error={e}"));
                return;
            }
        }
        match Detour::install(base + ROW.0, on_row as *const () as usize) {
            Ok(d) => {
                let _ = ORIG_ROW.set(core::mem::transmute::<usize, RowFn>(d.trampoline));
                core::mem::forget(d);
            }
            Err(e) => {
                rlog::append_loader(&format!("event=messagelogger.row_fail error={e}"));
                return;
            }
        }
    }
    // The old texts of edits, inside the row's root.
    // SAFETY: inside the image's code section.
    let found = unsafe { core::slice::from_raw_parts((base + DIV_CHILD.0) as *const u8, DIV_CHILD.1.len()) };
    if found == DIV_CHILD.1 {
        RC_ML_CHILD_SITE.store(base + ROOT_CHILD_SITE, Relaxed);
        // SAFETY: a function start, checked above; Phoenix is suspended.
        match unsafe { Detour::install(base + DIV_CHILD.0, rc_ml_child_stub as *const () as usize) } {
            Ok(d) => {
                RC_ML_CHILD_NEXT.store(d.trampoline, Relaxed);
                core::mem::forget(d);
            }
            Err(e) => rlog::append_loader(&format!("event=messagelogger.child_fail error={e}")),
        }
    } else {
        rlog::append_loader("event=messagelogger.child_skip reason=bytes");
    }
    rlog::append_loader("event=messagelogger.row_ok");
}

unsafe extern "C" fn on_element_id(out: usize, name: *const u8, len: usize, id: u64) -> usize {
    // SAFETY: the caller's `&str`.
    if len == 3 && unsafe { core::slice::from_raw_parts(name, 3) } == b"msg" {
        ROW_ID.with(|r| r.set(id));
    }
    let original = ORIG_ID.get().expect("set before the hook runs");
    // SAFETY: forwarded unchanged.
    unsafe { original(out, name, len, id) }
}

#[allow(clippy::too_many_arguments)]
unsafe extern "C" fn on_row(
    out: usize,
    a2: usize,
    a3: usize,
    a4: usize,
    a5: usize,
    a6: usize,
    a7: usize,
    a8: usize,
    a9: usize,
    a10: usize,
) -> usize {
    let original = ORIG_ROW.get().expect("set before the hook runs");
    let outer = ROW_ID.with(|r| r.replace(0));
    // The message the row is for, before it is built: the row's data keeps
    // its id at 0x7d0 (checked against the "msg" id below).
    // SAFETY: the row function itself reads this struct past 0x7d0.
    let early = if a2 == 0 { 0 } else { unsafe { ((a2 + EARLY_ID) as *const u64).read_unaligned() } };
    if early != 0 && super::on() && super::hidden(early) && crate::settings::ui_ready() {
        ROW_ID.with(|r| r.set(outer));
        // SAFETY: an empty `Div` in the row's place, written to `out`.
        unsafe { Div::column(crate::settings::ui_fns(), &crate::pages::CALLER).finish(out as *mut u8) };
        return out;
    }
    let red = early != 0 && super::on() && super::is_deleted(early) && !super::shown_real(early);
    let saved = if red {
        // The theme's `[rustcord] deleted`, or its own red.
        match crate::themes::ui_colour("deleted") {
            Some(c) => crate::themes::borrow_tokens_as(&RED_TOKENS, c),
            None => crate::themes::borrow_tokens(&RED_TOKENS, "text-feedback-critical"),
        }
    } else {
        Vec::new()
    };
    let edited = if early != 0 && super::on() && !super::edits(early).is_empty() { early } else { 0 };
    let outer_edited = EDITED.with(|e| e.replace(edited));
    // SAFETY: forwarded unchanged.
    let ret = unsafe { original(out, a2, a3, a4, a5, a6, a7, a8, a9, a10) };
    EDITED.with(|e| e.set(outer_edited));
    crate::themes::restore_tokens(saved);
    let id = ROW_ID.with(|r| r.replace(outer));
    check_early(early, id);
    if id != 0 && super::on() && crate::settings::ui_ready() && super::is_deleted(id) {
        log_once(id);
    }
    ret
}

/// Where a message's text starts: past the avatar.
const TEXT_LEFT: f32 = 78.0;
/// Old texts: as the message's own text, this see-through.
const OLD_OPACITY: f32 = 0.6;
/// Old texts: the theme's `[rustcord] edited`, or its normal text colour,
/// as the message's own; this white if the theme has neither.
const PLAIN: Hsla = [0.0, 0.0, 0.93, 1.0];

fn old_text_colour() -> Hsla {
    if let Some(c) = crate::themes::ui_colour("edited") {
        return crate::elements::from_rgba(c);
    }
    crate::themes::token("text-default").map_or(PLAIN, |c| {
        let mut hsla = crate::elements::rgb((c >> 24) as u8, (c >> 16) as u8, (c >> 8) as u8);
        hsla[3] = (c & 0xff) as f32 / 255.0;
        hsla
    })
}

/// The root's content is about to go in: the old texts go in first, so
/// they sit above it and inside the row, where its right-click is.
#[unsafe(no_mangle)]
unsafe extern "C" fn rc_ml_on_root_child(out: *mut u8, div: *mut u8, child: *mut u8) -> *mut u8 {
    let next = RC_ML_CHILD_NEXT.load(Relaxed);
    // SAFETY: the trampoline runs the original with its ABI.
    let original = unsafe { core::mem::transmute::<usize, ChildFn>(next) };
    let id = EDITED.with(|e| e.get());
    let edits = if id != 0 && crate::settings::ui_ready() { super::edits(id) } else { Vec::new() };
    if edits.is_empty() {
        // SAFETY: forwarded unchanged.
        return unsafe { original(out, div, child) };
    }
    #[repr(C, align(16))]
    struct Big([u8; 0x400]);
    let mut moved = Big([0; 0x400]);
    // SAFETY: `div` moves into `moved` with the old texts added, then on
    // into `out` with the content, as Phoenix would move it.
    unsafe {
        let mut texts = old_texts(id, &edits);
        // The content element: its arena pointer, first in the `AnyElement`.
        original(moved.0.as_mut_ptr(), div, texts.ptr());
        original(out, moved.0.as_mut_ptr(), child)
    }
}

/// Each old text of an edit, as a message's text, a little see-through.
///
/// # Safety
/// Phoenix's UI thread, in a render.
unsafe fn old_texts(id: u64, edits: &[super::Edit]) -> Scratch {
    let f = crate::settings::ui_fns();
    let caller = &crate::pages::CALLER;
    let colour = old_text_colour();
    // SAFETY: as above.
    unsafe {
        let mut column = Div::column(f, caller);
        column.opacity(OLD_OPACITY);
        for (n, edit) in edits.iter().enumerate() {
            let mut line = Div::row(f, caller);
            line.padding([2.0, 16.0, 0.0, TEXT_LEFT]);
            line.font(colour, 16.0, 400.0);
            line.line_height(22.0);
            line.child(&mut crate::elements::plain(f, leaked(id, n, &edit.content)));
            column.child(&mut line.into_any());
        }
        column.into_any()
    }
}

/// An old text as the text element wants it: leaked once per edit.
fn leaked(id: u64, n: usize, text: &str) -> &'static str {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static TEXTS: Mutex<Option<HashMap<(u64, usize), &'static str>>> = Mutex::new(None);
    let Ok(mut texts) = TEXTS.lock() else {
        return "";
    };
    texts
        .get_or_insert_with(HashMap::new)
        .entry((id, n))
        .or_insert_with(|| Box::leak(text.to_owned().into_boxed_str()))
}

/// Notes the first time each deleted message is painted.
fn log_once(id: u64) {
    use std::sync::Mutex;
    static PAINTED: Mutex<Vec<u64>> = Mutex::new(Vec::new());
    let Ok(mut painted) = PAINTED.lock() else {
        return;
    };
    if !painted.contains(&id) {
        painted.push(id);
        rlog::append_loader("event=messagelogger.paint");
    }
}
