//! Themes: Rustcord's TOML palettes, written into Phoenix's live theme.
//!
//! Phoenix draws from one theme at a time: a flat struct of `0xRRGGBBAA`
//! colours, built when the appearance is chosen, each one a step of
//! Discord's palette (`NEUTRAL_82`, `BLUE_NEW_47`, ...) at some opacity.
//! Every icon's paint is handed that theme, so a stub at its start sees it.
//!
//! A Rustcord theme recolours palette families (all hundred steps of
//! `NEUTRAL` at once, say) and may set single steps. Each colour of the
//! theme is matched to its palette step, or to the nearest one, recoloured,
//! and written back with its own opacity. Switched off, the colours Phoenix
//! made go back. If Phoenix builds the theme again (a new appearance), the
//! next paint sees it and themes it afresh.
//!
//! ```toml
//! name = "Rustcord Red"
//!
//! [families.NEUTRAL]   # every NEUTRAL_n
//! hue = 352            # degrees
//! saturation = 0.30    # for the dark steps
//! light_saturation = 0.08
//! darken = 0.55        # dark steps' lightness, times this
//!
//! [colors]             # single steps, last
//! NEUTRAL_82 = "#0E0709"
//! ```

use core::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::Relaxed};
use std::collections::BTreeMap;
use std::sync::Mutex;

use rustcord_hook::Detour;
use rustcord_shared::anchors::Anchors;
use rustcord_shared::{log, paths};
use serde::Deserialize;

use crate::{anim, redraw, toggles};

/// The sample themes, written to the themes folder when missing.
const SAMPLES: [(&str, &str); 2] = [
    (
        "rustcord-red.toml",
        include_str!("../../../assets/themes/rustcord-red.toml"),
    ),
    (
        "rustcord-blue.toml",
        include_str!("../../../assets/themes/rustcord-blue.toml"),
    ),
];
/// A line only Rustcord Red as shipped up to 0.2.8 has: such a file was
/// never changed by its user, so the new one replaces it.
const OLD_RED: &str =
    "description = \"Red and black. Near-black backgrounds with a red cast, red in place of blurple.\"";
/// The switch for a theme file `<stem>.toml`.
pub const PREFIX: &str = "themes.";

/// The trampoline to the icon's paint, which the stub jumps to.
#[unsafe(no_mangle)]
static RUSTCORD_THEME_NEXT: AtomicUsize = AtomicUsize::new(0);

/// The palette table in the image: `(name, len, colour)` entries.
static PALETTE_AT: AtomicUsize = AtomicUsize::new(0);
static PALETTE_LEN: AtomicUsize = AtomicUsize::new(0);
const ENTRY: usize = 0x18;

/// Bumped whenever the themes switched on change; the paint applies the
/// generation it has not applied yet.
static WANTED: AtomicU64 = AtomicU64::new(1);
static APPLIED: AtomicU64 = AtomicU64::new(0);
/// The theme structs themed at the generation `APPLIED`: Phoenix paints
/// from more than one (the appearance's and others beside it), in turn.
static THEMED: [AtomicUsize; 8] = [const { AtomicUsize::new(0) }; 8];
/// When they were last checked for being rebuilt under us.
static CHECKED_AT: AtomicU64 = AtomicU64::new(0);
static BUSY: AtomicBool = AtomicBool::new(false);
const CHECK_MS: u64 = 400;

/// `[rustcord]` colours of the themes switched on.
static UI: Mutex<BTreeMap<String, u32>> = Mutex::new(BTreeMap::new());

/// The theme struct the UI last painted from.
static LAST_THEME: AtomicUsize = AtomicUsize::new(0);

/// Sets colour tokens, by name, to the colour of the token `from` in the
/// theme in use; returns what to `restore`. For a moment inside one render
/// (MessageLogger's deleted rows), so themes stay free to set both.
pub fn borrow_tokens(names: &[&str], from: &str) -> Vec<(usize, u32)> {
    match token(from) {
        Some(colour) => borrow_tokens_as(names, colour),
        None => Vec::new(),
    }
}

/// As `borrow_tokens`, to `colour` (`0xRRGGBBAA`).
pub fn borrow_tokens_as(names: &[&str], colour: u32) -> Vec<(usize, u32)> {
    let theme = LAST_THEME.load(Relaxed);
    let tokens = token_names();
    if theme == 0 || tokens.is_empty() {
        return Vec::new();
    }
    let slot = |name: &str| tokens.iter().position(|t| t == name);
    let count = colours(theme);
    let words = theme as *mut u32;
    let mut saved = Vec::new();
    for name in names {
        if let Some(n) = slot(name).filter(|&n| n < count) {
            // SAFETY: as above.
            unsafe {
                saved.push((theme + n * 4, words.add(n).read()));
                words.add(n).write(colour);
            }
        }
    }
    saved
}

/// A colour token of the theme in use, as `0xRRGGBBAA`.
pub fn token(name: &str) -> Option<u32> {
    let theme = LAST_THEME.load(Relaxed);
    if theme == 0 {
        return None;
    }
    let n = token_names().iter().position(|t| t == name)?;
    if n >= colours(theme) {
        return None;
    }
    // SAFETY: inside the theme's colours, measured by `colours`.
    Some(unsafe { (theme as *const u32).add(n).read() })
}

pub fn restore_tokens(saved: Vec<(usize, u32)>) {
    for (at, colour) in saved {
        // SAFETY: written by `borrow_tokens` in this render.
        unsafe { (at as *mut u32).write(colour) };
    }
}

/// The recolouring wanted: by palette name, the new colour (`0xRRGGBB`).
static WANT: Mutex<Option<BTreeMap<String, u32>>> = Mutex::new(None);
/// The glass of the themes switched on, if any of them has one.
static GLASS: Mutex<Option<Glass>> = Mutex::new(None);
/// What the CSS themes switched on give Phoenix's colours, by their place
/// in the theme struct.
static SLOTS: Mutex<BTreeMap<usize, u32>> = Mutex::new(BTreeMap::new());
/// Phoenix's colour token names, in the theme struct's order (the anchor).
static TOKENS_AT: AtomicUsize = AtomicUsize::new(0);
static TOKENS_LEN: AtomicUsize = AtomicUsize::new(0);
/// The background image of the CSS theme switched on, once cached.
static BACKDROP: Mutex<Option<std::path::PathBuf>> = Mutex::new(None);
/// A theme's `@import` is not in the cache yet: fetch it off the UI thread.
static FETCH: AtomicBool = AtomicBool::new(false);
/// Each theme struct as Phoenix made it, and as it was last written.
static STATE: Mutex<Vec<State>> = Mutex::new(Vec::new());

struct State {
    theme: usize,
    original: Vec<u32>,
    written: Vec<u32>,
}

/// How long a theme change takes to fade in.
const FADE_MS: u64 = 300;

/// A theme change fading in: each theme struct, its colours before and after.
struct Fade {
    start: u64,
    structs: Vec<(usize, Vec<u32>, Vec<u32>)>,
}

static FADE: Mutex<Option<Fade>> = Mutex::new(None);

/// One colour (`0xRRGGBBAA`) part of the way from `a` to `b`.
fn mix(a: u32, b: u32, t: f32) -> u32 {
    let mut out = 0;
    for shift in [24, 16, 8, 0] {
        let x = ((a >> shift) & 0xFF) as f32;
        let y = ((b >> shift) & 0xFF) as f32;
        out |= ((x + (y - x) * t).round() as u32 & 0xFF) << shift;
    }
    out
}

/// Writes the next step of a fade. `true` while one is running.
fn step_fade() -> bool {
    let Ok(mut fade) = FADE.try_lock() else {
        return true;
    };
    let Some(f) = fade.as_ref() else {
        return false;
    };
    // Called before every icon's paint: one step a frame is enough.
    static LAST_STEP: AtomicU64 = AtomicU64::new(0);
    let now = anim::now();
    let t = anim::ease_out(f.start, FADE_MS);
    if t < 1.0 && now.saturating_sub(LAST_STEP.load(Relaxed)) < 8 {
        return true;
    }
    LAST_STEP.store(now, Relaxed);
    for (at, from, to) in &f.structs {
        let now: Vec<u32> = from.iter().zip(to).map(|(&a, &b)| mix(a, b, t)).collect();
        // SAFETY: the theme struct `apply` measured; colours only.
        unsafe { core::ptr::copy_nonoverlapping(now.as_ptr(), *at as *mut u32, now.len()) };
    }
    if t >= 1.0 {
        *fade = None;
        redraw::all_windows();
    }
    true
}

// The stub keeps every argument the paint was called with: the four
// argument registers, integer and float, around a call that is handed the
// theme (the third argument), then jumps to the paint as if never stopped.
core::arch::global_asm!(
    ".globl rustcord_theme_stub",
    "rustcord_theme_stub:",
    "push rcx",
    "push rdx",
    "push r8",
    "push r9",
    "sub rsp, 0x68",
    "movdqu [rsp + 0x20], xmm0",
    "movdqu [rsp + 0x30], xmm1",
    "movdqu [rsp + 0x40], xmm2",
    "movdqu [rsp + 0x50], xmm3",
    "mov rcx, r8",
    "call rustcord_theme_seen",
    "movdqu xmm0, [rsp + 0x20]",
    "movdqu xmm1, [rsp + 0x30]",
    "movdqu xmm2, [rsp + 0x40]",
    "movdqu xmm3, [rsp + 0x50]",
    "add rsp, 0x68",
    "pop r9",
    "pop r8",
    "pop rdx",
    "pop rcx",
    "jmp qword ptr [rip + RUSTCORD_THEME_NEXT]",
);

unsafe extern "C" {
    fn rustcord_theme_stub();
}

/// Before every icon's paint, on the UI thread, with the theme it paints
/// from. Cheap unless something changed: a new theme struct, new themes
/// switched on, or (checked a few times a second) Phoenix rebuilt it.
#[unsafe(no_mangle)]
extern "C" fn rustcord_theme_seen(theme: usize) {
    LAST_THEME.store(theme, Relaxed);
    if step_fade() {
        return;
    }
    if FETCH.swap(false, Relaxed) {
        refresh_later();
    }
    let wanted = WANTED.load(Relaxed);
    let known = THEMED.iter().any(|t| t.load(Relaxed) == theme);
    let fresh = known && APPLIED.load(Relaxed) == wanted;
    if fresh {
        let now = anim::now();
        if now.saturating_sub(CHECKED_AT.load(Relaxed)) < CHECK_MS {
            return;
        }
        CHECKED_AT.store(now, Relaxed);
    }
    if BUSY.swap(true, Relaxed) {
        return;
    }
    let _ = std::panic::catch_unwind(|| apply(theme, wanted, fresh));
    BUSY.store(false, Relaxed);
}

/// Themes `theme`, and the other appearances' themes beside it, as
/// wanted. When `fresh`, only looks whether Phoenix wrote over them since.
fn apply(theme: usize, wanted: u64, fresh: bool) {
    let Ok(mut states) = STATE.try_lock() else {
        return;
    };
    let themes = siblings(theme);
    // The routine check: nothing to do unless Phoenix wrote over a theme.
    if fresh
        && themes.iter().all(|&at| {
            states.iter().find(|s| s.theme == at).is_some_and(|s| {
                // SAFETY: a theme struct `colours` measured before; static data.
                let live =
                    unsafe { core::slice::from_raw_parts(at as *const u32, s.written.len()) };
                s.written.as_slice() == live
            })
        })
    {
        CHECKED_AT.store(anim::now(), Relaxed);
        return;
    }
    let want = WANT.lock().ok().and_then(|w| w.clone());
    let glass = GLASS
        .lock()
        .ok()
        .and_then(|g| *g)
        .filter(|_| want.is_some());
    let palette = palette();
    let slots = SLOTS.lock().map(|s| s.clone()).unwrap_or_default();
    let mut touched = 0;
    let mut fading = Vec::new();
    for &at in &themes {
        let len = colours(at);
        if len == 0 {
            continue;
        }
        // SAFETY: `colours` checked the words are readable; they are
        // Phoenix's static theme data.
        let live = unsafe { core::slice::from_raw_parts(at as *const u32, len) };
        let index = match states.iter().position(|s| s.theme == at) {
            Some(i) => i,
            None => {
                states.push(State {
                    theme: at,
                    original: live.to_vec(),
                    written: live.to_vec(),
                });
                states.len() - 1
            }
        };
        let state = &mut states[index];
        let rebuilt = state.written.as_slice() != live;
        if fresh && !rebuilt {
            continue;
        }
        if rebuilt {
            state.original = live.to_vec();
        }
        let written: Vec<u32> = match &want {
            Some(want) => state
                .original
                .iter()
                .map(|&c| recolour(c, palette, want, glass.map(|g| g.opacity)))
                .collect(),
            None => state.original.clone(),
        };
        let mut written = written;
        if want.is_some() && !slots.is_empty() {
            overlay(&mut written, &state.original, &slots);
        }
        if written.as_slice() != live {
            if rebuilt {
                // SAFETY: the theme lives in Phoenix's writable data; colours only.
                unsafe {
                    core::ptr::copy_nonoverlapping(written.as_ptr(), at as *mut u32, len);
                }
            } else {
                // A theme switched on or off: fade to it.
                fading.push((at, live.to_vec(), written.clone()));
            }
            touched += 1;
        }
        state.written = written;
    }
    for (slot, &at) in THEMED
        .iter()
        .zip(themes.iter().chain(core::iter::repeat(&0)))
    {
        slot.store(at, Relaxed);
    }
    if !fading.is_empty()
        && let Ok(mut fade) = FADE.lock()
    {
        *fade = Some(Fade {
            start: anim::now(),
            structs: fading,
        });
        anim::run(FADE_MS + 40);
    }
    APPLIED.store(wanted, Relaxed);
    CHECKED_AT.store(anim::now(), Relaxed);
    crate::glass::set(glass.filter(|g| g.blur).map(|g| g.tint));
    crate::backdrop::set(
        BACKDROP
            .lock()
            .ok()
            .and_then(|b| b.clone())
            .filter(|_| want.is_some()),
    );
    if touched > 0 {
        log::append_loader(&format!(
            "event=themes.apply theme={theme:#x} structs={touched}/{} on={}",
            themes.len(),
            want.is_some()
        ));
        redraw::all_windows();
    }
}

/// The theme in use and the other appearances' themes laid out beside it:
/// each follows a header of six words, `(_, 1, 0x10, _, 2, 0xcd)`, at a
/// fixed stride. Without that header, the theme in use alone.
fn siblings(theme: usize) -> Vec<usize> {
    // Static data: the layout found once stays.
    static FOUND: Mutex<Vec<(usize, Vec<usize>)>> = Mutex::new(Vec::new());
    if let Ok(found) = FOUND.lock()
        && let Some((_, out)) = found.iter().find(|(t, _)| *t == theme)
    {
        return out.clone();
    }
    let out = find_siblings(theme);
    if let Ok(mut found) = FOUND.lock() {
        found.push((theme, out.clone()));
    }
    out
}

fn find_siblings(theme: usize) -> Vec<usize> {
    const MOST: usize = 8;
    let header = |at: usize| -> bool {
        let Some(start) = at.checked_sub(0x30) else {
            return false;
        };
        if !crate::mem::readable(start, 0x30) {
            return false;
        }
        // SAFETY: readable, checked just now.
        let q = unsafe { core::slice::from_raw_parts(start as *const u64, 6) };
        q[1] == 1 && q[2] == 0x10 && q[4] == 2 && q[5] == 0xcd
    };
    if !header(theme) {
        return vec![theme];
    }
    // The stride: back to the header before this one.
    let stride = (1..0x400)
        .map(|n| n * 8)
        .find(|&back| header(theme.wrapping_sub(back)));
    let Some(stride) = stride.filter(|&s| s >= 0x800) else {
        return vec![theme];
    };
    let mut out = vec![theme];
    let mut at = theme;
    while out.len() < MOST && header(at - stride) {
        at -= stride;
        out.push(at);
    }
    let mut at = theme;
    while out.len() < MOST && header(at + stride) {
        at += stride;
        out.push(at);
    }
    out
}

/// How many words from `theme` are colours: up to the float 1.0 that
/// follows them, or the first pointer into the image, at most 0x1000 bytes.
fn colours(theme: usize) -> usize {
    const MOST: usize = 0x1000 / 4;
    const ONE: u32 = 0x3F80_0000;
    if theme == 0 || !crate::mem::readable(theme, MOST * 4) {
        return 0;
    }
    // SAFETY: readable, checked just now.
    let words = unsafe { core::slice::from_raw_parts(theme as *const u32, MOST) };
    words.iter().position(|&w| w == ONE).unwrap_or(0)
}

/// Discord's palette, read from the image: name and `0xRRGGBB`.
/// Discord's palette, read once: it is constant data in the image.
fn palette() -> &'static [(String, u32)] {
    static READ: std::sync::OnceLock<Vec<(String, u32)>> = std::sync::OnceLock::new();
    READ.get_or_init(read_palette)
}

fn read_palette() -> Vec<(String, u32)> {
    let at = PALETTE_AT.load(Relaxed);
    let len = PALETTE_LEN.load(Relaxed);
    let mut out = Vec::with_capacity(len);
    if at == 0 || !crate::mem::readable(at, len * ENTRY) {
        return out;
    }
    for n in 0..len {
        let entry = at + n * ENTRY;
        // SAFETY: inside the table, checked readable; each name is a static
        // string in the image, its pointer relocated by the loader.
        unsafe {
            let name = *(entry as *const usize);
            let name_len = *((entry + 8) as *const usize);
            let colour = *((entry + 16) as *const u32);
            if name_len > 32 || !crate::mem::readable(name, name_len) {
                continue;
            }
            let bytes = core::slice::from_raw_parts(name as *const u8, name_len);
            if let Ok(name) = core::str::from_utf8(bytes) {
                out.push((name.to_owned(), colour >> 8));
            }
        }
    }
    out
}

/// `colour` (`0xRRGGBBAA`) as the theme wants it: its palette step, or the
/// nearest, recoloured; its own opacity kept.
fn recolour(
    colour: u32,
    palette: &[(String, u32)],
    want: &BTreeMap<String, u32>,
    glass: Option<f32>,
) -> u32 {
    let rgb = colour >> 8;
    let alpha = colour & 0xFF;
    let exact = palette
        .iter()
        .find(|(name, c)| *c == rgb && want.contains_key(name));
    let step = exact.or_else(|| {
        palette
            .iter()
            .filter(|(name, c)| want.contains_key(name) && alike(*c, rgb))
            .min_by_key(|(_, c)| distance(*c, rgb))
    });
    let Some((name, base)) = step else {
        return colour;
    };
    let target = want[name];
    // Off the palette: move by as much as its nearest step moved.
    let moved = if *base == rgb {
        target
    } else {
        shift(rgb, *base, target)
    };
    // Glass: the dark greys, the backgrounds, see-through. Colours already
    // see-through (washes, shadows) keep their own alpha.
    let alpha = match glass {
        Some(opacity)
            if alpha == 0xFF && name.starts_with("NEUTRAL") && hsl(moved).2 < GLASS_BELOW =>
        {
            (opacity.clamp(0.0, 1.0) * 255.0).round() as u32
        }
        _ => alpha,
    };
    (moved << 8) | alpha
}

/// Writes a CSS theme's colours into a theme struct. Colours the theme
/// does not set follow the ones it does that Phoenix gives the same
/// default: Phoenix has tokens the web never had (or no longer uses), and a
/// theme cannot name them, but one that starts out as the main background
/// should stay one. Where those it sets disagree, most of them win.
fn overlay(written: &mut [u32], original: &[u32], slots: &BTreeMap<usize, u32>) {
    let mut votes: BTreeMap<u32, BTreeMap<u32, u32>> = BTreeMap::new();
    for (&slot, &colour) in slots {
        if let Some(&was) = original.get(slot) {
            *votes.entry(was).or_default().entry(colour).or_default() += 1;
        }
    }
    let winner =
        |choice: &BTreeMap<u32, u32>| choice.iter().max_by_key(|(_, n)| **n).map(|(&c, _)| c);
    // An opaque dark grey: a surface, which the theme's own surfaces stand in
    // for even when it never names this one. Left opaque, it would hide a
    // see-through theme's picture.
    let surface = |c: u32| {
        let (_, s, l) = hsl(c >> 8);
        c & 0xFF >= 0xF0 && s < 0.2 && l < GLASS_BELOW
    };
    let surfaces: Vec<(u32, u32)> = votes
        .iter()
        .filter(|(was, _)| surface(**was))
        .filter_map(|(&was, choice)| Some((was, winner(choice)?)))
        .collect();
    for (slot, c) in written.iter_mut().enumerate() {
        let Some(&was) = original.get(slot) else {
            continue;
        };
        if let Some(&colour) = slots.get(&slot) {
            *c = colour;
        } else if let Some(colour) = votes.get(&was).and_then(winner) {
            *c = colour;
        } else if surface(was)
            && let Some(&(_, colour)) = surfaces
                .iter()
                .min_by_key(|(w, _)| distance(w >> 8, was >> 8))
        {
            *c = colour;
        }
    }
}

/// The lightness under which a grey is a background, for glass.
const GLASS_BELOW: f32 = 0.2;

/// Whether a colour off the palette may follow step `step`: both greys and
/// close, or both coloured and of nearly the same hue.
fn alike(step: u32, rgb: u32) -> bool {
    const GREY: f32 = 0.2;
    const NEAR: u32 = 24 * 24 * 3;
    const HUE: f32 = 0.03;
    let (sh, ss, _) = hsl(step);
    let (h, s, _) = hsl(rgb);
    match (ss < GREY, s < GREY) {
        (true, true) => distance(step, rgb) <= NEAR,
        (false, false) => {
            let d = (sh - h).abs();
            d.min(1.0 - d) <= HUE
        }
        _ => false,
    }
}

fn distance(a: u32, b: u32) -> u32 {
    let d = |s: u32| {
        let x = ((a >> s) & 0xFF) as i32 - ((b >> s) & 0xFF) as i32;
        (x * x) as u32
    };
    d(16) + d(8) + d(0)
}

/// `rgb` moved in HSL as `from` moved to `to`.
fn shift(rgb: u32, from: u32, to: u32) -> u32 {
    let (h, s, l) = hsl(rgb);
    let (fh, fs, fl) = hsl(from);
    let (th, ts, tl) = hsl(to);
    let ratio = |x: f32, a: f32, b: f32| {
        if a > 0.001 {
            (x * b / a).clamp(0.0, 1.0)
        } else {
            b
        }
    };
    from_hsl(
        (h + th - fh).rem_euclid(1.0),
        ratio(s, fs, ts),
        ratio(l, fl, tl),
    )
}

/// The recolouring for the themes switched on: each palette step a theme
/// touches, with its new colour.
fn wanted() -> Option<BTreeMap<String, u32>> {
    let dir = paths::data_dir().join("themes");
    let _ = std::fs::create_dir_all(&dir);
    for (file, text) in SAMPLES {
        let sample = dir.join(file);
        let old = std::fs::read_to_string(&sample).is_ok_and(|t| t.contains(OLD_RED));
        if !sample.exists() || old {
            let _ = std::fs::write(&sample, text);
        }
    }
    // The Themes page lists what is in the folder now.
    crate::pages::read_theme_cards(&dir);
    let palette = palette();
    let mut want = BTreeMap::new();
    let mut any = false;
    let mut glass = None;
    let mut files: Vec<_> = std::fs::read_dir(&dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml" || x == "css"))
        .collect();
    files.sort();
    let mut slots = BTreeMap::new();
    let mut backdrop = None;
    let mut accent = None;
    let mut ui = BTreeMap::new();
    for path in files {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let stem = stem.strip_suffix(".theme").unwrap_or(stem);
        let id = format!("{PREFIX}{stem}");
        // Only themes the Themes page shows, so each can be turned off.
        if !crate::pages::has_theme(&id) || !toggles::get(&id) {
            continue;
        }
        if path.extension().is_some_and(|x| x == "css") {
            if let Some(css) = css_theme(&path, &dir) {
                if css.glass.is_some() {
                    glass = css.glass;
                    backdrop = css.backdrop.or(backdrop);
                }
                accent = css.accent.or(accent);
                slots.extend(css.slots);
                any = true;
            }
            continue;
        }
        let parsed = std::fs::read_to_string(&path)
            .map_err(|e| e.to_string())
            .and_then(|text| toml::from_str::<ThemeFile>(&text).map_err(|e| e.to_string()));
        match parsed {
            Ok(theme) => {
                if let Some(g) = &theme.glass {
                    glass = Some(g.resolve());
                }
                for (key, hex) in &theme.rustcord {
                    if let Some(c) = parse_rgba(hex) {
                        ui.insert(key.clone(), c);
                    }
                }
                // `[rustcord] accent`: switches, strong buttons, fields.
                if let Some(a) = theme.rustcord.get("accent").and_then(|h| parse_rgba(h)) {
                    accent = Some(a);
                }
                theme.into_steps(palette, &mut want);
                any = true;
            }
            Err(e) => log::append_loader(&format!(
                "event=themes.bad file={stem} error={}",
                e.replace('\n', " ")
            )),
        }
    }
    // QuickCSS last, over the themes, while Enable Custom CSS is on.
    let quick = paths::data_dir().join("quickCss.css");
    if toggles::get("rc.quickCss")
        && quick.is_file()
        && let Some(css) = css_theme(&quick, &dir)
    {
        if css.glass.is_some() {
            glass = css.glass;
            backdrop = css.backdrop.or(backdrop);
        }
        accent = css.accent.or(accent);
        any |= !css.slots.is_empty();
        slots.extend(css.slots);
    }
    // See-through only with "Enable window transparency" on, as Vencord's.
    if !toggles::get("rc.transparent") {
        glass = None;
        backdrop = None;
    }
    crate::elements::set_see_through(glass.is_some());
    if let Ok(mut g) = GLASS.lock() {
        *g = glass;
    }
    if let Ok(mut s) = SLOTS.lock() {
        *s = slots;
    }
    if let Ok(mut u) = UI.lock() {
        *u = ui;
    }
    if let Ok(mut b) = BACKDROP.lock() {
        *b = backdrop;
    }
    // No theme: Discord's blurple; a theme that names no accent: Rustcord's red.
    crate::elements::set_accent(match (any, accent) {
        (false, _) => crate::elements::NO_THEME,
        (true, Some(a)) => a,
        (true, None) => crate::elements::RUSTCORD_RED,
    });
    any.then_some(want)
}

/// Phoenix's colour token names, in its theme struct's order.
fn token_names() -> &'static [String] {
    static READ: std::sync::OnceLock<Vec<String>> = std::sync::OnceLock::new();
    READ.get_or_init(|| {
        let at = TOKENS_AT.load(Relaxed);
        let len = TOKENS_LEN.load(Relaxed);
        if at == 0 {
            return Vec::new();
        }
        let mut size = 0x20000;
        while size >= 0x1000 && !crate::mem::readable(at, size) {
            size /= 2;
        }
        if size < 0x1000 {
            return Vec::new();
        }
        // SAFETY: readable, checked just now; the image's constant data.
        let text = unsafe { core::slice::from_raw_parts(at as *const u8, size) };
        let names: Vec<String> = rustcord_shared::tokens::parse(text)
            .into_iter()
            .map(|(n, _)| n)
            .collect();
        if names.len() == len {
            names
        } else {
            Vec::new()
        }
    })
}

struct CssTheme {
    slots: BTreeMap<usize, u32>,
    /// Its brand colour, for Rustcord's own switches and buttons.
    accent: Option<u32>,
    glass: Option<Glass>,
    /// Its background image, cached.
    backdrop: Option<std::path::PathBuf>,
}

/// The theme's sheets: its `@import`s from the cache, then itself.
fn sheets(
    path: &std::path::Path,
    dir: &std::path::Path,
) -> Option<Vec<rustcord_shared::css::Sheet>> {
    let text = std::fs::read_to_string(path).ok()?;
    let sheet = rustcord_shared::css::read(&text);
    let mut sheets = Vec::new();
    for url in &sheet.imports {
        // Fonts and other non-stylesheet imports have no colours.
        let Some(name) = import_name(url) else {
            continue;
        };
        match std::fs::read_to_string(dir.join("imports").join(name)) {
            Ok(text) => sheets.push(rustcord_shared::css::read(&text)),
            Err(_) => {
                log::append_loader(&format!("event=themes.import_missing url={url}"));
                FETCH.store(true, Relaxed);
            }
        }
    }
    sheets.push(sheet);
    Some(sheets)
}

/// The theme's background image link (midnight's `--background-image-url`,
/// unless its `--background-image` is off) and where it is cached.
fn background(
    sheets: &[rustcord_shared::css::Sheet],
    dir: &std::path::Path,
) -> Option<(String, std::path::PathBuf)> {
    use rustcord_shared::css;
    if css::property(sheets, "background-image").is_some_and(|v| v.trim() == "off") {
        return None;
    }
    let url = css::url(&css::property(sheets, "background-image-url")?)?;
    if !url.starts_with("https://") {
        return None;
    }
    let ext = url
        .split(['?', '#'])
        .next()?
        .rsplit('.')
        .next()
        .filter(|e| ["jpg", "jpeg", "png", "gif", "bmp"].contains(&e.to_ascii_lowercase().as_str()))
        .unwrap_or("img")
        .to_ascii_lowercase();
    let mut hash = std::collections::hash_map::DefaultHasher::new();
    std::hash::Hash::hash(&url, &mut hash);
    let name = format!("background-{:016x}.{ext}", std::hash::Hasher::finish(&hash));
    Some((url, dir.join("imports").join(name)))
}

/// A Vencord theme: its colour tokens by their place in Phoenix's theme,
/// with its `@import`s read first, from the cache in `themes/imports`.
fn css_theme(path: &std::path::Path, dir: &std::path::Path) -> Option<CssTheme> {
    let names = token_names();
    if names.is_empty() {
        log::append_loader("event=themes.css_skip reason=no_tokens");
        return None;
    }
    let sheets = sheets(path, dir)?;
    let backdrop = match background(&sheets, dir) {
        Some((_, cached)) if cached.exists() => Some(cached),
        Some((url, _)) => {
            log::append_loader(&format!("event=themes.image_missing url={url}"));
            FETCH.store(true, Relaxed);
            None
        }
        None => None,
    };
    let colours = rustcord_shared::css::colours(&sheets, names.iter().map(String::as_str));
    let slots: BTreeMap<usize, u32> = names
        .iter()
        .enumerate()
        .filter_map(|(i, n)| colours.get(n).map(|&c| (i, c)))
        .collect();
    // See-through backgrounds: blur the desktop behind, tinted like them.
    let frame = colours
        .get("background-base-lowest")
        .or_else(|| colours.get("app-frame-background"));
    let glass = frame.filter(|&&c| c & 0xFF < 0xF0).map(|&c| Glass {
        opacity: 1.0,
        blur: true,
        tint: (c & 0xFFFF_FF00) | 0x40,
    });
    log::append_loader(&format!(
        "event=themes.css file={} tokens={}/{} glass={}",
        path.file_name().and_then(|n| n.to_str()).unwrap_or("?"),
        slots.len(),
        names.len(),
        glass.is_some()
    ));
    let accent = ["background-brand", "brand-500", "text-brand"]
        .iter()
        .find_map(|n| colours.get(*n).copied())
        .filter(|c| c & 0xFF >= 0x80);
    Some(CssTheme {
        slots,
        glass,
        backdrop,
        accent,
    })
}

/// The cache's file name for an `@import` of a stylesheet.
fn import_name(url: &str) -> Option<String> {
    let path = url.split(['?', '#']).next()?;
    let name = path.rsplit('/').next()?;
    (name.ends_with(".css") && !url.contains("fonts.googleapis.com")).then(|| {
        name.chars()
            .filter(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
            .collect()
    })
}

/// Downloads the themes' missing `@import`s into the cache. Off the UI
/// thread only.
fn fetch_imports(dir: &std::path::Path) {
    #[link(name = "urlmon")]
    unsafe extern "system" {
        fn URLDownloadToFileW(
            caller: *mut core::ffi::c_void,
            url: *const u16,
            file: *const u16,
            reserved: u32,
            callback: *mut core::ffi::c_void,
        ) -> i32;
    }
    let imports = dir.join("imports");
    let _ = std::fs::create_dir_all(&imports);
    let files = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .chain(Some(paths::data_dir().join("quickCss.css")));
    for path in files.filter(|p| p.extension().is_some_and(|x| x == "css")) {
        let Ok(text) = std::fs::read_to_string(&path) else {
            continue;
        };
        for url in rustcord_shared::css::read(&text).imports {
            let Some(name) = import_name(&url) else {
                continue;
            };
            let target = imports.join(&name);
            if target.exists() || !url.starts_with("https://") {
                continue;
            }
            let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
            let file = wide(&target.to_string_lossy());
            // SAFETY: two NUL-terminated strings; no caller or callback.
            let result = unsafe {
                URLDownloadToFileW(
                    core::ptr::null_mut(),
                    wide(&url).as_ptr(),
                    file.as_ptr(),
                    0,
                    core::ptr::null_mut(),
                )
            };
            log::append_loader(&format!(
                "event=themes.import_fetch url={url} result={result:#x}"
            ));
        }
        // Then its background image, now its imports are here.
        if let Some(sheets) = sheets(&path, dir)
            && let Some((url, target)) = background(&sheets, dir)
            && !target.exists()
        {
            let wide = |s: &str| s.encode_utf16().chain(Some(0)).collect::<Vec<u16>>();
            let file = wide(&target.to_string_lossy());
            // SAFETY: two NUL-terminated strings; no caller or callback.
            let result = unsafe {
                URLDownloadToFileW(
                    core::ptr::null_mut(),
                    wide(&url).as_ptr(),
                    file.as_ptr(),
                    0,
                    core::ptr::null_mut(),
                )
            };
            log::append_loader(&format!(
                "event=themes.image_fetch url={url} result={result:#x}"
            ));
        }
    }
}

/// Applies changes to the themes folder and to QuickCSS as they are saved:
/// looks a few times a second at when each file last changed.
pub fn watch() {
    fn stamp() -> Vec<(std::path::PathBuf, std::time::SystemTime)> {
        let dir = paths::data_dir().join("themes");
        let mut files: Vec<_> = std::fs::read_dir(&dir)
            .into_iter()
            .flatten()
            .flatten()
            .map(|e| e.path())
            .chain(Some(paths::data_dir().join("quickCss.css")))
            .filter_map(|p| {
                let at = std::fs::metadata(&p).and_then(|m| m.modified()).ok()?;
                Some((p, at))
            })
            .collect();
        files.sort();
        files
    }
    let _ = std::thread::Builder::new()
        .name("rustcord-themes-watch".into())
        .spawn(|| {
            let mut last = stamp();
            loop {
                std::thread::sleep(std::time::Duration::from_millis(700));
                let now = stamp();
                if now != last {
                    last = now;
                    log::append_loader("event=themes.changed");
                    refresh_later();
                }
            }
        });
}

/// `refresh` from a thread of its own, so a click never waits on the disk.
pub fn refresh_later() {
    let work = || {
        fetch_imports(&paths::data_dir().join("themes"));
        refresh();
    };
    if std::thread::Builder::new()
        .name("rustcord-themes".into())
        .spawn(work)
        .is_err()
    {
        refresh();
    }
}

/// Reads the themes folder again and themes Discord with what is switched on,
/// at its next paint.
pub fn refresh() {
    let want = wanted();
    if let Ok(mut w) = WANT.lock() {
        *w = want;
    }
    WANTED.fetch_add(1, Relaxed);
    redraw::all_windows();
}

pub fn install(base: usize, anchors: &Anchors) {
    let g = &anchors.gpui;
    let (Some(paint), Some(table), Some(len)) = (g.icon_paint, g.palette, g.palette_len) else {
        crate::health::off("Themes", "not found in this Discord version: live theme");
        return;
    };
    PALETTE_AT.store(base + table as usize, Relaxed);
    PALETTE_LEN.store(len as usize, Relaxed);
    if let (Some(at), Some(len)) = (g.tokens, g.tokens_len) {
        TOKENS_AT.store(base + at as usize, Relaxed);
        TOKENS_LEN.store(len as usize, Relaxed);
    }
    // SAFETY: the anchor names the paint's start; the stub keeps its ABI
    // and Phoenix is suspended.
    let stub = rustcord_theme_stub as *const () as usize;
    match unsafe { Detour::install(base + paint as usize, stub) } {
        Ok(d) => {
            RUSTCORD_THEME_NEXT.store(d.trampoline, Relaxed);
            log::append_loader("event=themes.ok");
            refresh();
        }
        Err(e) => log::append_loader(&format!("event=themes.fail error={e}")),
    }
}

// --- The file ---------------------------------------------------------------

#[derive(Deserialize)]
struct ThemeFile {
    #[serde(default)]
    #[allow(dead_code, reason = "shown on the theme's card")]
    name: String,
    #[serde(default)]
    families: BTreeMap<String, Family>,
    #[serde(default)]
    colors: BTreeMap<String, String>,
    glass: Option<GlassFile>,
    /// `[rustcord]`: Rustcord's own colours, `"#RRGGBB"` or `"#RRGGBBAA"`:
    /// `accent` (switches, strong buttons), `banner` (Support the Project),
    /// `panel`, `panel_line`, `text`, `text_muted` (popups and their words),
    /// `deleted`, `edited` (MessageLogger's deleted text and old texts).
    #[serde(default)]
    rustcord: BTreeMap<String, String>,
}

/// `[glass]`: the backgrounds see-through, the desktop blurred behind.
#[derive(Deserialize)]
struct GlassFile {
    /// The backgrounds' opacity, 0 to 1.
    opacity: f32,
    /// Blur behind the window. Default on.
    blur: Option<bool>,
    /// The blur's tint, `#RRGGBB`, and how strong, 0 to 1.
    tint: Option<String>,
    tint_opacity: Option<f32>,
}

#[derive(Clone, Copy)]
struct Glass {
    opacity: f32,
    blur: bool,
    /// `0xRRGGBBAA`.
    tint: u32,
}

impl GlassFile {
    fn resolve(&self) -> Glass {
        let rgb = self.tint.as_deref().and_then(parse_hex).unwrap_or(0x000000);
        let alpha = (self.tint_opacity.unwrap_or(0.25).clamp(0.0, 1.0) * 255.0).round() as u32;
        Glass {
            opacity: self.opacity,
            blur: self.blur.unwrap_or(true),
            tint: (rgb << 8) | alpha,
        }
    }
}

/// How a palette family is recoloured. Unset, a step keeps that part.
#[derive(Deserialize)]
struct Family {
    /// Degrees.
    hue: Option<f32>,
    /// For every step, or the dark ones when `light_saturation` is set.
    saturation: Option<f32>,
    /// For the light steps (lightness 50% and up).
    light_saturation: Option<f32>,
    /// The dark steps' lightness, times this.
    darken: Option<f32>,
}

impl ThemeFile {
    fn into_steps(self, palette: &[(String, u32)], want: &mut BTreeMap<String, u32>) {
        for (name, rgb) in palette {
            let Some((family, _)) = name.rsplit_once('_') else {
                continue;
            };
            let Some(f) = self.families.get(family) else {
                continue;
            };
            let (mut h, mut s, mut l) = hsl(*rgb);
            if let Some(hue) = f.hue {
                h = (hue / 360.0).rem_euclid(1.0);
            }
            let light = l >= 0.5;
            match (light, f.light_saturation, f.saturation) {
                (true, Some(x), _) | (_, _, Some(x)) => s = x.clamp(0.0, 1.0),
                _ => {}
            }
            if !light && let Some(d) = f.darken {
                l = (l * d).clamp(0.0, 1.0);
            }
            want.insert(name.clone(), from_hsl(h, s, l));
        }
        for (name, hex) in self.colors {
            if let Some(rgb) = parse_hex(&hex) {
                want.insert(name, rgb);
            }
        }
    }
}

/// `#RRGGBB` (opaque) or `#RRGGBBAA` as `0xRRGGBBAA`.
fn parse_rgba(hex: &str) -> Option<u32> {
    let bare = hex.trim_start_matches('#');
    match bare.len() {
        6 => parse_hex(hex).map(|rgb| (rgb << 8) | 0xFF),
        8 => u32::from_str_radix(bare, 16).ok(),
        _ => None,
    }
}

/// A Rustcord colour the themes switched on set in `[rustcord]`, as
/// `0xRRGGBBAA`.
pub fn ui_colour(key: &str) -> Option<u32> {
    UI.lock().ok()?.get(key).copied()
}

/// `#RRGGBB` as `0xRRGGBB`.
fn parse_hex(hex: &str) -> Option<u32> {
    let hex = hex.trim_start_matches('#');
    (hex.len() == 6)
        .then(|| u32::from_str_radix(hex, 16).ok())
        .flatten()
}

// --- Colour -------------------------------------------------------------------

/// `0xRRGGBB` as hue, saturation, lightness, each 0 to 1.
fn hsl(rgb: u32) -> (f32, f32, f32) {
    let r = ((rgb >> 16) & 0xFF) as f32 / 255.0;
    let g = ((rgb >> 8) & 0xFF) as f32 / 255.0;
    let b = (rgb & 0xFF) as f32 / 255.0;
    let max = r.max(g).max(b);
    let min = r.min(g).min(b);
    let l = (max + min) / 2.0;
    let d = max - min;
    if d < 1e-6 {
        return (0.0, 0.0, l);
    }
    let s = d / (1.0 - (2.0 * l - 1.0).abs());
    let h = if max == r {
        ((g - b) / d).rem_euclid(6.0)
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    } / 6.0;
    (h, s.clamp(0.0, 1.0), l)
}

fn from_hsl(h: f32, s: f32, l: f32) -> u32 {
    let c = (1.0 - (2.0 * l - 1.0).abs()) * s;
    let x = c * (1.0 - ((h * 6.0).rem_euclid(2.0) - 1.0).abs());
    let m = l - c / 2.0;
    let (r, g, b) = match (h * 6.0) as u32 {
        0 => (c, x, 0.0),
        1 => (x, c, 0.0),
        2 => (0.0, c, x),
        3 => (0.0, x, c),
        4 => (x, 0.0, c),
        _ => (c, 0.0, x),
    };
    let byte = |v: f32| ((v + m).clamp(0.0, 1.0) * 255.0).round() as u32;
    (byte(r) << 16) | (byte(g) << 8) | byte(b)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hsl_round_trips() {
        for rgb in [
            0x20_2024, 0x58_65F2, 0xFF_FFFF, 0x00_0000, 0xDA_3E44, 0x97_979F,
        ] {
            let (h, s, l) = hsl(rgb);
            let back = from_hsl(h, s, l);
            assert!(distance(back, rgb) <= 3, "{rgb:06x} -> {back:06x}");
        }
    }

    #[test]
    fn sample_parses_and_reddens_neutrals() {
        for (name, text) in SAMPLES {
            let _: ThemeFile = toml::from_str(text).unwrap_or_else(|e| panic!("{name}: {e}"));
        }
        let glass: ThemeFile = toml::from_str("[glass]\nopacity = 0.32\n").expect("glass parses");
        assert!(glass.glass.is_some_and(|g| g.resolve().opacity < 1.0));
        let file: ThemeFile = toml::from_str(SAMPLES[0].1).expect("sample parses");
        let palette = vec![
            ("NEUTRAL_82".to_owned(), 0x20_2024),
            ("NEUTRAL_2".to_owned(), 0xFB_FBFB),
            ("BLUE_NEW_47".to_owned(), 0x1A_7CE6),
        ];
        let mut want = BTreeMap::new();
        file.into_steps(&palette, &mut want);
        let page = want["NEUTRAL_82"];
        let (h, _, l) = hsl(page);
        assert!(!(0.05..=0.95).contains(&h), "page hue is red: {page:06x}");
        assert!(l < hsl(0x20_2024).2, "page darker: {page:06x}");
        let (bh, ..) = hsl(want["BLUE_NEW_47"]);
        assert!((0.70..=0.78).contains(&bh), "links went violet");
        // An opacity is kept; a colour off the palette follows its step.
        assert_eq!(recolour(0x20_2024_80, &palette, &want, None) & 0xFF, 0x80);
        assert_ne!(recolour(0x21_2125_FF, &palette, &want, None), 0x21_2125_FF);
    }
}
