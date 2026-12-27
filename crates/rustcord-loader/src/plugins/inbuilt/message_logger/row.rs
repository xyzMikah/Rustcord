//! Deleted messages in red, as Vencord's "Red text" delete style.
//!
//! `message_row.rs`'s row function builds one chat message and returns it as
//! an `AnyElement`. The message's id is read from the row's data.
//!
//! A deleted message is red, like Vencord's `--text-default` override: its
//! id is read from the row's data before the row is built, and while it is
//! built the theme's text tokens take the theme's own red
//! (`text-feedback-critical`), then go back. A parent `Div`'s text colour
//! does not work: the row sets its own colours from the theme.

use core::cell::Cell;
use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};
use std::sync::OnceLock;

use rustcord_shared::anchors::Anchors;
use rustcord_shared::log as rlog;

use crate::elements::{Div, Hsla, Scratch};
use crate::health;

/// Where the row's data keeps the message id.
static EARLY_ID: AtomicUsize = AtomicUsize::new(0);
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

// The message body gives its `chat-visit` `Div` the message's content with
// gpui's `Div::child` `(out, div, child) -> out`, which moves the div. That
// one call (by its return address) is where the old texts go in: just
// before, under the name and above the text.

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

static ORIG_ROW: OnceLock<RowFn> = OnceLock::new();

thread_local! {
    /// The edited message whose row is being built, for its root's content.
    static EDITED: Cell<u64> = const { Cell::new(0) };
}

pub fn install(base: usize, a: &Anchors) {
    const NAME: &str = "MessageLogger (red messages)";
    const EDITS: &str = "MessageLogger (old texts)";
    let p = &a.plugins;
    let (Some(row), Some(id)) = (
        health::need(NAME, "message row", p.row),
        health::need(NAME, "message id in its row", p.row_id),
    ) else {
        return;
    };
    EARLY_ID.store(id, Relaxed);
    // SAFETY: the function's start, found in this exact file; Phoenix is
    // suspended. The trampoline runs the original with its ABI.
    unsafe {
        let Some(next) = health::hook(NAME, "message row", base + row, on_row as *const () as usize)
        else {
            return;
        };
        let _ = ORIG_ROW.set(core::mem::transmute::<usize, RowFn>(next));
    }
    rlog::append_loader("event=messagelogger.row_ok");
    // The old texts of edits, inside the row's root.
    let (Some(child), Some(site)) = (
        health::need(EDITS, "message body", p.body_child),
        health::need(EDITS, "message body's content", p.body_site),
    ) else {
        return;
    };
    RC_ML_CHILD_SITE.store(base + site, Relaxed);
    let stub = rc_ml_child_stub as *const () as usize;
    // SAFETY: as above; the stub keeps every register.
    if let Some(next) = unsafe { health::hook(EDITS, "message body", base + child, stub) } {
        RC_ML_CHILD_NEXT.store(next, Relaxed);
        rlog::append_loader("event=messagelogger.edits_ok");
    }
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
    // The message the row is for, before it is built.
    let at = a2 + EARLY_ID.load(Relaxed);
    // SAFETY: the row function itself reads this field of its data.
    let early = if a2 == 0 { 0 } else { unsafe { (at as *const u64).read_unaligned() } };
    if early != 0 && super::on() && super::hidden(early) && crate::settings::ui_ready() {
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

