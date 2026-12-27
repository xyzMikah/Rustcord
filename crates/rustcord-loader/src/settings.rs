//! The Rustcord category in Phoenix's User Settings.
//!
//! Rustcord adds its own sidebar category (heading, five rows, separator)
//! between Experience and the category after it, and renders its pages
//! through the last flag-gated page (Phoenix Dev on 2.0.101321), whose own
//! row is hidden:
//!
//! - `sidebar`: per render, resets the insertion state and, after a Rustcord
//!   row was clicked, switches Discord to the host page.
//! - `filter`: drops the host page from each category's visible pages.
//! - `heading`: when the first heading after Experience is built, adds
//!   Rustcord's entries to the sidebar's list first. The list is a local of
//!   the render, reached through its frame register: the push itself is
//!   inlined from 2.0.101652 on, so there is no function to hook for it.
//! - `selected`: while Rustcord is open, no Discord row shows selected.
//! - `select`, `changed`: any Discord navigation closes Rustcord.
//! - `section`: renders the Rustcord page in place of the host page.
//! - `page_names`: the host page's title becomes the open tab's name.
//!
//! All hooks run on Phoenix's UI thread. The state is atomics only so the
//! statics are `Sync`.
//!
//! Icons: Vencord's settings icons (`assets/icons`) are not drawable yet, so
//! the rows use the closest built-in Mana icons (`rustcord_sigs::resolve::ICONS`).

use core::ffi::c_void;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, AtomicU8, AtomicU64, Ordering::Relaxed};

use rustcord_hook::Detour;
use rustcord_shared::anchors::Anchors;
use rustcord_shared::log;

use crate::elements::{self, SCRATCH, Scratch};
use crate::pages::{TAB_COUNT, TABS};
use crate::{redraw, toggles, ui};

const HEADING_KEY: &str = "RUSTCORD_SETTINGS_SECTION";
const HEADING_TEXT: &str = "Rustcord";
/// Not a key Discord's translations know, so the default text is used.
const HEADING_HASH: u64 = 0x5275_7374_636f_7264;

/// Far more sidebar entries than Discord has; a list past it is misread.
const MOST_ENTRIES: usize = 1024;

/// No page: what `selected` answers while Rustcord is open.
const NO_PAGE: u8 = 0xFF;
// --- Anchors, resolved to addresses once in `install` ----------------------

struct Fns {
    host_page: u8,
    page_offset: usize,
    entry_size: usize,
    click_offset: usize,
    separator_tag: u32,
    after_descriptor: usize,
    /// The entry list, from the sidebar render's `rbp`.
    list: usize,
    grow: unsafe extern "C" fn(*mut EntryList),
    icons: [u16; TAB_COUNT],

    literal: unsafe extern "C" fn(*mut u8, *const u8, usize) -> *mut u8,
    row: unsafe extern "C" fn(
        *mut u8,
        *const u8,
        usize,
        *mut u8,
        u16,
        bool,
        bool,
        *mut u8,
    ) -> *mut u8,
    setter: unsafe extern "C" fn(*mut c_void, u8, *mut c_void),

    ui: elements::Fns,
    /// Ids of the icons the pages' buttons name.
    button_icons: Vec<(String, u16)>,
}

static FNS: OnceLock<Fns> = OnceLock::new();
static DESCRIPTOR: OnceLock<Descriptor> = OnceLock::new();

/// Trampolines to the originals.
struct Originals {
    sidebar: unsafe extern "C" fn(
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut c_void,
    ) -> *mut c_void,
    filter: unsafe extern "C" fn(*mut PageList, *mut c_void) -> *mut PageList,
    heading: unsafe extern "C" fn(*mut u8, *const Descriptor) -> *mut u8,
    selected: unsafe extern "C" fn(u8) -> u8,
    select: unsafe extern "C" fn(*mut c_void, u8, *mut c_void) -> u8,
    changed: unsafe extern "C" fn(*mut c_void, *mut c_void),
    section: unsafe extern "C" fn(
        *mut u8,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut c_void,
        *mut c_void,
    ) -> *mut u8,
    page_names: unsafe extern "C" fn(*mut u8, u8) -> *mut u8,
}

static ORIGINALS: OnceLock<Originals> = OnceLock::new();

// --- State ------------------------------------------------------------------

/// Rustcord's page is showing (implies Discord is on the host page).
static OPEN: AtomicBool = AtomicBool::new(false);
/// A Rustcord row was clicked; the next sidebar render selects the host page.
static PENDING: AtomicBool = AtomicBool::new(false);
/// Rustcord itself is selecting the host page, so `changed` keeps it open.
static SELECTING: AtomicBool = AtomicBool::new(false);
/// Discord's page setter, called for a Rustcord row, may report the change
/// after it returns (its own notification, a frame later). That one report
/// is expected; until it comes, or for a moment after the setter, the
/// sidebar keeps the Rustcord tab open. Without this the first click after
/// Settings opens was undone by the late report, and only a second click,
/// with the page already Rustcord's, stuck.
static EXPECT_CHANGE: AtomicBool = AtomicBool::new(false);
static SELECTED_AT: AtomicU64 = AtomicU64::new(0);
const SETTLE_MS: u64 = 1500;
static TAB: AtomicU8 = AtomicU8::new(0);

/// Inside the sidebar render.
static IN_SIDEBAR: AtomicBool = AtomicBool::new(false);
/// This render built the Experience heading.
static SEEN_EXPERIENCE: AtomicBool = AtomicBool::new(false);
static INSERTED: AtomicBool = AtomicBool::new(false);

// --- Layouts ----------------------------------------------------------------

/// A sidebar category descriptor, as the heading constructor reads it.
#[repr(C)]
struct Descriptor {
    kind: u64,
    key: *const u8,
    key_len: usize,
    text: *const u8,
    text_len: usize,
    hash: u64,
    pages: *const u8,
    pages_len: usize,
}
// SAFETY: points at `'static` string data only.
unsafe impl Send for Descriptor {}
// SAFETY: as above; never written after creation.
unsafe impl Sync for Descriptor {}

/// `Vec<u8>` as `{cap, ptr, len}`.
#[repr(C)]
struct PageList {
    cap: usize,
    ptr: *mut u8,
    len: usize,
}

/// The sidebar's `Vec<Entry>` as `{cap, ptr, len}`.
#[repr(C)]
struct EntryList {
    cap: usize,
    ptr: *mut u8,
    len: usize,
}

/// A boxed `dyn Fn` closure's vtable: drop, size, align, then the three call
/// methods (`call_once`, `call_mut`, `call`). Size and alignment stay those of
/// Log Out's closure, whose box the row constructor allocates.
#[repr(C)]
struct ClickVtable {
    drop: unsafe extern "C" fn(*mut u8),
    size: usize,
    align: usize,
    calls: [unsafe extern "C" fn(*const u64); 3],
}

static CLICK_VTABLE: ClickVtable = ClickVtable {
    drop: drop_nothing,
    size: 0x20,
    align: 8,
    calls: [clicked, clicked, clicked],
};

unsafe extern "C" fn drop_nothing(_: *mut u8) {}

/// A Rustcord row was clicked. The closure's first word is the tab.
unsafe extern "C" fn clicked(data: *const u64) {
    // SAFETY: `data` is the 32-byte closure box the row constructor copied
    // from `push_rustcord`.
    let tab = unsafe { *data } as u8;
    if usize::from(tab) < TABS.len() {
        // A popup or menu belongs to the tab it was opened on.
        crate::modal::close();
        crate::modal::set_menu(crate::modal::Menu::None);
        TAB.store(tab, Relaxed);
        OPEN.store(true, Relaxed);
        PENDING.store(true, Relaxed);
        redraw::all_windows();
    }
}

// --- Install ----------------------------------------------------------------

macro_rules! need {
    ($($v:expr),* $(,)?) => {
        ($( match $v {
            Some(v) => v,
            None => {
                crate::health::off(
                    "Settings pages",
                    concat!("not found in this Discord version: ", stringify!($v)),
                );
                return;
            }
        }, )*)
    };
}

/// Installs every hook, or none.
#[allow(
    clippy::missing_transmute_annotations,
    reason = "each field's type names the signature"
)]
pub fn install(base: usize, a: &Anchors) {
    let s = &a.settings;
    let g = &a.gpui;
    let (host_page, page_offset, entry_size, click_offset, separator_tag, after, kind) = need!(
        s.host_page,
        s.page_offset,
        s.entry_size,
        s.click_offset,
        s.separator_tag,
        s.after_descriptor,
        s.category_kind,
    );
    let (literal, row, setter) = need!(s.literal_text, s.row, s.setter);
    let (div_new, div_flex, div_flex_col, div_child, div_into_any, str_into_any, div_size) = need!(
        g.div_new,
        g.div_flex,
        g.div_flex_col,
        g.div_child,
        g.div_into_any,
        g.str_into_any,
        g.div_size,
    );
    let (list, grow) = need!(s.list, s.grow);
    let (sidebar, filter, heading, selected, select, changed, section, page_names) = need!(
        s.sidebar,
        s.filter,
        s.heading,
        s.selected,
        s.select,
        s.changed,
        s.section,
        s.page_names,
    );
    let (validation, redraw_message) = need!(a.window.validation, a.window.redraw);
    let (avatar_new, avatar_into_any, avatar_size, avatar_shape, media, set_media, icon_into_any) = need!(
        g.avatar_new,
        g.avatar_into_any,
        g.avatar_size,
        g.avatar_shape,
        g.avatar_media,
        g.avatar_set_media,
        g.icon_into_any,
    );
    let (button_new, button_into_any, button_size, button_variant, button_click) = need!(
        g.button_new,
        g.button_into_any,
        g.button_size,
        g.button_variant,
        g.button_click,
    );
    let (text_new, text_into_any, text_size, text_color, style_box) = need!(
        g.text_new,
        g.text_into_any,
        g.text_size,
        g.text_color,
        g.style_box,
    );
    let (alloc, style_size, hover_style) = need!(g.alloc, g.style_size, g.hover_style);
    let largest = [entry_size, div_size, button_size, text_size, avatar_size];
    if largest.iter().any(|&size| size as usize > SCRATCH) {
        log::append_loader("event=settings.skip reason=layout_too_large");
        return;
    }
    let mut icons = [0u16; TAB_COUNT];
    for (slot, tab) in icons.iter_mut().zip(&TABS) {
        match a.icons.iter().find(|(n, _)| n == tab.icon) {
            Some(&(_, id)) => *slot = id,
            None => {
                log::append_loader(&format!(
                    "event=settings.skip reason=no_icon name={}",
                    tab.icon
                ));
                return;
            }
        }
    }

    let at = |rva: u32| base + rva as usize;
    // SAFETY: every RVA was resolved from this exact image (size and time
    // checked by the caller), with the signatures documented in
    // `rustcord_sigs::locate`.
    let fns = unsafe {
        Fns {
            host_page,
            page_offset: page_offset as usize,
            entry_size: entry_size as usize,
            click_offset: click_offset as usize,
            separator_tag,
            after_descriptor: at(after),
            list: list as usize,
            grow: core::mem::transmute(at(grow)),
            icons,
            literal: core::mem::transmute(at(literal)),
            row: core::mem::transmute(at(row)),
            setter: core::mem::transmute(at(setter)),
            ui: elements::Fns {
                literal: core::mem::transmute(at(literal)),
                div_new: core::mem::transmute(at(div_new)),
                div_flex: core::mem::transmute(at(div_flex)),
                div_flex_col: core::mem::transmute(at(div_flex_col)),
                div_child: core::mem::transmute(at(div_child)),
                div_into_any: core::mem::transmute(at(div_into_any)),
                button_new: core::mem::transmute(at(button_new)),
                button_into_any: core::mem::transmute(at(button_into_any)),
                button_variant: button_variant as usize,
                button_click: button_click as usize,
                text_new: core::mem::transmute(at(text_new)),
                text_into_any: core::mem::transmute(at(text_into_any)),
                text_color: text_color as usize,
                style_box: style_box as usize,
                str_into_any: core::mem::transmute(at(str_into_any)),
                avatar_new: core::mem::transmute(at(avatar_new)),
                avatar_into_any: core::mem::transmute(at(avatar_into_any)),
                avatar_shape: avatar_shape as usize,
                avatar_media: core::mem::transmute(at(media)),
                avatar_set_media: core::mem::transmute(at(set_media)),
                icon_into_any: core::mem::transmute(at(icon_into_any)),
                alloc: core::mem::transmute(at(alloc)),
                style_size: style_size as usize,
                hover_style: hover_style as usize,
            },
            button_icons: a.icons.clone(),
        }
    };
    let _ = FNS.set(fns);
    let _ = DESCRIPTOR.set(Descriptor {
        kind: u64::from(kind),
        key: HEADING_KEY.as_ptr(),
        key_len: HEADING_KEY.len(),
        text: HEADING_TEXT.as_ptr(),
        text_len: HEADING_TEXT.len(),
        hash: HEADING_HASH,
        pages: core::ptr::NonNull::<u8>::dangling().as_ptr(),
        pages_len: 0,
    });
    redraw::init(validation, redraw_message);
    toggles::load();

    let targets: [(&str, u32, usize); 8] = [
        ("sidebar", sidebar, sidebar_hook as *const () as usize),
        ("filter", filter, filter_hook as *const () as usize),
        ("heading", heading, heading_entry as *const () as usize),
        ("selected", selected, selected_hook as *const () as usize),
        ("select", select, select_hook as *const () as usize),
        ("changed", changed, changed_hook as *const () as usize),
        ("section", section, section_hook as *const () as usize),
        (
            "page_names",
            page_names,
            page_names_hook as *const () as usize,
        ),
    ];
    let mut installed = Vec::new();
    for (name, rva, hook) in targets {
        // SAFETY: `rva` is the start of the function the anchor names, the
        // hook has its ABI, and Phoenix is suspended.
        match unsafe { Detour::install(at(rva), hook) } {
            Ok(d) => installed.push(d),
            Err(e) => {
                log::append_loader(&format!(
                    "event=settings.fail what=detour name={name} rva={rva:#x} error={e}"
                ));
                for d in installed {
                    // SAFETY: as for the install; nothing has run them yet.
                    let _ = unsafe { d.uninstall() };
                }
                return;
            }
        }
    }
    let t: Vec<usize> = installed.iter().map(|d| d.trampoline).collect();
    // SAFETY: each trampoline runs its original with the original's ABI.
    let originals = unsafe {
        Originals {
            sidebar: core::mem::transmute(t[0]),
            filter: core::mem::transmute(t[1]),
            heading: core::mem::transmute(t[2]),
            selected: core::mem::transmute(t[3]),
            select: core::mem::transmute(t[4]),
            changed: core::mem::transmute(t[5]),
            section: core::mem::transmute(t[6]),
            page_names: core::mem::transmute(t[7]),
        }
    };
    let _ = ORIGINALS.set(originals);
    // The detours stay for the life of the process.
    core::mem::forget(installed);
    log::append_loader(&format!(
        "event=settings.ok hooks=8 host_page={host_page} icons={icons:x?}"
    ));
}

fn fns() -> &'static Fns {
    FNS.get().expect("hooks run only after install")
}

/// The element builders, for `ui`.
/// Whether the element builders are there to use.
pub fn ui_ready() -> bool {
    FNS.get().is_some()
}

pub fn ui_fns() -> &'static elements::Fns {
    &fns().ui
}

/// A built-in icon's id by the name `rustcord_sigs::resolve::ICONS` gives it.
pub fn icon(name: &str) -> Option<u16> {
    fns()
        .button_icons
        .iter()
        .find(|(n, _)| n == name)
        .map(|&(_, id)| id)
}

fn originals() -> &'static Originals {
    ORIGINALS.get().expect("hooks run only after install")
}

/// # Safety
/// `state` must be Discord's live `HostState`.
unsafe fn page(state: *mut c_void) -> u8 {
    // SAFETY: forwarded; the offset was read off the section render.
    unsafe { *state.cast::<u8>().add(fns().page_offset) }
}

// --- Hooks --------------------------------------------------------------------

unsafe extern "C" fn sidebar_hook(
    sret: *mut c_void,
    state: *mut c_void,
    data: *mut c_void,
    window: *mut c_void,
    cx: *mut c_void,
) -> *mut c_void {
    let f = fns();
    if !state.is_null() {
        if PENDING.swap(false, Relaxed) {
            // Selecting the page even when it is already the host page also
            // re-renders the section for the newly chosen tab.
            // SAFETY: `state` is the sidebar's `HostState`.
            let already = unsafe { page(state) } == f.host_page;
            SELECTING.store(true, Relaxed);
            EXPECT_CHANGE.store(!already, Relaxed);
            SELECTED_AT.store(crate::anim::now(), Relaxed);
            // SAFETY: Discord's own page setter with the sidebar's state and
            // context, as its row clicks call it.
            unsafe { (f.setter)(state, f.host_page, cx) };
            SELECTING.store(false, Relaxed);
        }
        // Another page shown while a Rustcord tab is open: Discord moved on,
        // unless the setter's change is still on its way.
        let settling = crate::anim::now().saturating_sub(SELECTED_AT.load(Relaxed)) < SETTLE_MS;
        // SAFETY: `state` is the sidebar's `HostState`.
        if OPEN.load(Relaxed) && !settling && unsafe { page(state) } != f.host_page {
            crate::log_later("event=settings.tab_closed reason=page".into());
            OPEN.store(false, Relaxed);
        }
    }
    IN_SIDEBAR.store(true, Relaxed);
    SEEN_EXPERIENCE.store(false, Relaxed);
    INSERTED.store(false, Relaxed);
    // SAFETY: forwards the arguments verbatim.
    let out = unsafe { (originals().sidebar)(sret, state, data, window, cx) };
    IN_SIDEBAR.store(false, Relaxed);
    out
}

unsafe extern "C" fn filter_hook(out: *mut PageList, iter: *mut c_void) -> *mut PageList {
    // SAFETY: forwards the arguments verbatim.
    let list = unsafe { (originals().filter)(out, iter) };
    if !list.is_null() && IN_SIDEBAR.load(Relaxed) {
        let host = fns().host_page;
        // SAFETY: the original returned an initialised `Vec<u8>`; removing
        // elements in place keeps it valid.
        unsafe {
            let v = &mut *list;
            if !v.ptr.is_null() {
                let pages = core::slice::from_raw_parts_mut(v.ptr, v.len);
                let mut kept = 0;
                for n in 0..pages.len() {
                    if pages[n] != host {
                        pages[kept] = pages[n];
                        kept += 1;
                    }
                }
                v.len = kept;
            }
        }
    }
    list
}

/// `heading_hook` with the caller's frame register as a third argument.
/// Discord's function takes two, so `r8` is free; `rbp` is still the
/// caller's, as nothing has run yet that could change it.
#[unsafe(naked)]
unsafe extern "C" fn heading_entry(out: *mut u8, descriptor: *const Descriptor) -> *mut u8 {
    core::arch::naked_asm!("mov r8, rbp", "jmp {hook}", hook = sym heading_hook)
}

unsafe extern "C" fn heading_hook(
    out: *mut u8,
    descriptor: *const Descriptor,
    frame: *mut u8,
) -> *mut u8 {
    if IN_SIDEBAR.load(Relaxed) {
        if descriptor as usize == fns().after_descriptor {
            SEEN_EXPERIENCE.store(true, Relaxed);
        } else if SEEN_EXPERIENCE.load(Relaxed) && !INSERTED.load(Relaxed) {
            INSERTED.store(true, Relaxed);
            // SAFETY: only the sidebar render calls this function (the
            // locator checks), so `frame` is its `rbp` and the list, which
            // it reads again only after this returns, is at `list` from it.
            unsafe { push_rustcord(frame.add(fns().list).cast()) };
        }
    }
    // SAFETY: forwards the arguments verbatim.
    unsafe { (originals().heading)(out, descriptor) }
}

/// `Vec::push`, with Discord's own growth.
///
/// # Safety
/// `list` must be the sidebar render's entry list and `entry` one entry,
/// which moves into it.
unsafe fn push(list: *mut EntryList, entry: *const u8) {
    let f = fns();
    // SAFETY: forwarded; after `grow` there is room for one more.
    unsafe {
        if (*list).len == (*list).cap {
            (f.grow)(list);
        }
        let len = (*list).len;
        let slot = (*list).ptr.add(len * f.entry_size);
        core::ptr::copy_nonoverlapping(entry, slot, f.entry_size);
        (*list).len = len + 1;
    }
}

/// Pushes the Rustcord heading, its rows and a separator.
///
/// # Safety
/// `list` must be the sidebar render's entry list.
unsafe fn push_rustcord(list: *mut EntryList) {
    let f = fns();
    let o = originals();
    let open = OPEN.load(Relaxed);
    let active = TAB.load(Relaxed);
    let Some(descriptor) = DESCRIPTOR.get() else {
        return;
    };
    // SAFETY: forwarded; at least Experience's rows are in the list by now.
    let (cap, ptr, len) = unsafe { ((*list).cap, (*list).ptr, (*list).len) };
    if ptr.is_null() || (ptr as usize) & 7 != 0 || len == 0 || len > cap || cap > MOST_ENTRIES {
        crate::log_later("event=settings.skip reason=entry_list".into());
        return;
    }

    // SAFETY: each entry is built by Discord's own constructors into scratch
    // big enough for one entry, then moved into the list by its push.
    unsafe {
        let mut entry = Scratch::new();
        (o.heading)(entry.ptr(), descriptor);
        push(list, entry.ptr());

        for (n, tab) in TABS.iter().enumerate() {
            let mut label = Scratch::new();
            (f.literal)(label.ptr(), tab.title.as_ptr(), tab.title.len());
            let mut closure = [n as u64, 0, 0, 0];
            let mut entry = Scratch::new();
            let selected = open && usize::from(active) == n;
            (f.row)(
                entry.ptr(),
                tab.id.as_ptr(),
                tab.id.len(),
                label.ptr(),
                f.icons[n],
                selected,
                false,
                closure.as_mut_ptr().cast(),
            );
            entry
                .ptr()
                .add(f.click_offset)
                .cast::<*const ClickVtable>()
                .write_unaligned(&CLICK_VTABLE);
            push(list, entry.ptr());
        }

        let mut separator = Scratch::new();
        separator.ptr().cast::<u32>().write(f.separator_tag);
        push(list, separator.ptr());
    }
}

unsafe extern "C" fn selected_hook(page: u8) -> u8 {
    if IN_SIDEBAR.load(Relaxed) && OPEN.load(Relaxed) {
        return NO_PAGE;
    }
    // SAFETY: forwards the argument verbatim.
    unsafe { (originals().selected)(page) }
}

unsafe extern "C" fn select_hook(state: *mut c_void, page: u8, cx: *mut c_void) -> u8 {
    // A Discord row was clicked.
    OPEN.store(false, Relaxed);
    EXPECT_CHANGE.store(false, Relaxed);
    SELECTED_AT.store(0, Relaxed);
    crate::modal::close();
    crate::modal::set_menu(crate::modal::Menu::None);
    // SAFETY: forwards the arguments verbatim.
    unsafe { (originals().select)(state, page, cx) }
}

unsafe extern "C" fn changed_hook(state: *mut c_void, cx: *mut c_void) {
    // Our own setter's change, now or reported late, keeps the tab open;
    // any other change of page closes it.
    let expected = EXPECT_CHANGE.swap(false, Relaxed);
    if !SELECTING.load(Relaxed) && !expected && OPEN.load(Relaxed) {
        crate::log_later("event=settings.tab_closed reason=changed".into());
        OPEN.store(false, Relaxed);
    }
    // SAFETY: forwards the arguments verbatim.
    unsafe { (originals().changed)(state, cx) }
}

unsafe extern "C" fn section_hook(
    sret: *mut u8,
    state: *mut c_void,
    data: *mut c_void,
    vtable: *mut c_void,
    window: *mut c_void,
    cx: *mut c_void,
) -> *mut u8 {
    // SAFETY: `state` is the section's `HostState`.
    if OPEN.load(Relaxed) && !state.is_null() && unsafe { page(state) } == fns().host_page {
        let tab = &TABS[usize::from(TAB.load(Relaxed)).min(TABS.len() - 1)];
        // SAFETY: `sret` is the section's 32-byte `AnyElement` return slot,
        // and this is Phoenix's UI thread inside the section render.
        unsafe { ui::page(sret, tab) };
        return sret;
    }
    // SAFETY: forwards the arguments verbatim.
    unsafe { (originals().section)(sret, state, data, vtable, window, cx) }
}

unsafe extern "C" fn page_names_hook(out: *mut u8, page: u8) -> *mut u8 {
    let f = fns();
    if OPEN.load(Relaxed) && !IN_SIDEBAR.load(Relaxed) && page == f.host_page {
        let tab = &TABS[usize::from(TAB.load(Relaxed)).min(TABS.len() - 1)];
        // SAFETY: the literal constructor fills the same output type the
        // page-name function returns for its untranslated pages.
        return unsafe { (f.literal)(out, tab.title.as_ptr(), tab.title.len()) };
    }
    // SAFETY: forwards the arguments verbatim.
    unsafe { (originals().page_names)(out, page) }
}
