//! The elements Rustcord's pages are made of: styled `Div`s (with GPUI's hover
//! style), Discord's text, button, icons and avatar.
//!
//! GPUI's style setters are mostly inlined into their callers, so lengths and
//! colours are written straight into a `Div`'s style. The offsets are those of
//! GPUI's `StyleRefinement` in the builds `rustcord_sigs::locate::ui` accepts:
//! it checks that `Div::flex` and `flex_col` still write where this expects.

use core::ffi::c_void;

use crate::pages::Location;

/// Room for one `Div`, button or text; `install` checks the sizes.
pub const SCRATCH: usize = 0x400;

#[repr(C, align(16))]
pub struct Scratch(pub [u8; SCRATCH]);

impl Scratch {
    pub const fn new() -> Self {
        Self([0; SCRATCH])
    }
    pub fn ptr(&mut self) -> *mut u8 {
        self.0.as_mut_ptr()
    }
}

pub struct Fns {
    pub literal: unsafe extern "C" fn(*mut u8, *const u8, usize) -> *mut u8,
    pub div_new: unsafe extern "C" fn(*mut u8, *const Location) -> *mut u8,
    pub div_flex: unsafe extern "C" fn(*mut u8, *mut u8) -> *mut u8,
    pub div_flex_col: unsafe extern "C" fn(*mut u8, *mut u8) -> *mut u8,
    pub div_child: unsafe extern "C" fn(*mut u8, *mut u8, *mut u8) -> *mut u8,
    pub div_into_any: unsafe extern "C" fn(*mut u8, *mut u8) -> *mut u8,
    pub button_new: unsafe extern "C" fn(*mut u8, *const u8, usize, *mut u8) -> *mut u8,
    pub button_into_any: unsafe extern "C" fn(*mut u8, *mut u8) -> *mut u8,
    pub button_variant: usize,
    pub button_click: usize,
    pub text_new: unsafe extern "C" fn(*mut u8, u16, *mut u8, *const Location) -> *mut u8,
    pub text_into_any: unsafe extern "C" fn(*mut u8, *mut u8) -> *mut u8,
    pub text_color: usize,
    pub style_box: usize,
    pub str_into_any: unsafe extern "C" fn(*mut u8, *mut u8) -> *mut u8,
    /// `Avatar::new(out, id, id_len)`.
    pub avatar_new: unsafe extern "C" fn(*mut u8, *const u8, usize) -> *mut u8,
    pub avatar_into_any: unsafe extern "C" fn(*mut u8, *mut u8) -> *mut u8,
    pub avatar_shape: usize,
    /// Builds a remote picture from a `String`, which it drops.
    pub avatar_media: unsafe extern "C" fn(*mut [usize; 3]) -> *mut c_void,
    pub avatar_set_media: unsafe extern "C" fn(*mut u8, *mut u8, *mut c_void) -> *mut u8,
    pub icon_into_any: unsafe extern "C" fn(*mut u8, *mut u8, *const Location) -> *mut u8,
    /// `__rust_alloc(size, align)`, so GPUI can free the boxes it is given.
    pub alloc: unsafe extern "C" fn(usize, usize) -> *mut u8,
    pub style_size: usize,
    /// Where an `Interactivity` keeps its `Option<Box<StyleRefinement>>`
    /// hover style.
    pub hover_style: usize,
}

/// Offsets in the style, as named by GPUI's `Debug` for `StyleRefinement`.
mod at {
    /// The inherited text style: weight, size, colour.
    pub const FONT_WEIGHT: usize = 0x30;
    pub const FONT_SIZE: usize = 0x38;
    pub const LINE_HEIGHT: usize = 0x58;
    pub const TEXT_COLOR: usize = 0x88;
    /// Top, right, bottom, left.
    pub const BORDER_WIDTHS: [usize; 4] = [0x110, 0x118, 0x120, 0x128];
    pub const BORDER_COLOR: usize = 0x250;
    /// Corner radii: four absolute lengths.
    pub const RADII: [usize; 4] = [0x130, 0x138, 0x140, 0x148];
    /// The background, GPUI's `Background`: a tag (solid, linear gradient),
    /// colour space, solid HSLA, gradient angle, then two colour stops of
    /// HSLA and position.
    pub const BACKGROUND: usize = 0x150;
    pub const BACKGROUND_END: usize = 0x198;
    /// Top, right, bottom, left.
    pub const PADDING: [usize; 4] = [0x198, 0x1a0, 0x1a8, 0x1b0];
    /// Between columns, between rows.
    pub const GAP: [usize; 2] = [0x1b8, 0x1c0];
    pub const WIDTH: usize = 0x1e8;
    pub const HEIGHT: usize = 0x1f0;
    pub const MIN_WIDTH: usize = 0x1f8;
    pub const FLEX_GROW: usize = 0xf0;
    pub const OPACITY: usize = 0x100;
    /// Top, right, bottom, left.
    pub const INSET: [usize; 4] = [0x1c8, 0x1d0, 0x1d8, 0x1e0];
    /// Horizontal, vertical.
    pub const OVERFLOW: usize = 0x270;
    pub const POSITION: usize = 0x275;
    pub const ALIGN_ITEMS: usize = 0x279;
    pub const JUSTIFY_CONTENT: usize = 0x27c;
    /// `FlexDirection`, as `Div::flex_col` writes it.
    pub const FLEX_DIRECTION: usize = 0x278;
}

/// Values of GPUI's style enums.
const HIDDEN: u8 = 2;
const ABSOLUTE: u8 = 1;
const CENTER: u8 = 4;
const COLUMN_REVERSE: u8 = 3;

/// The tags of a length.
const PIXELS: u32 = 0;
const FRACTION: u32 = 2;

/// Text styles, in the order of Discord's list: `body-sm/normal`,
/// `body-md/normal`, `body-md/medium`.
pub const SMALL: u16 = 15;
pub const BODY: u16 = 18;
pub const HEADING: u16 = 19;

/// Text colours: the style's own, and the grey of an explanation.
pub const DEFAULT: u32 = 0;
pub const MUTED: u32 = 3;

/// `(hue, saturation, lightness, alpha)`. Everything but the banner is grey:
/// low-alpha greys read on every theme, as Vencord's `--card-background`,
/// `--border-subtle` and `--control-secondary-*` do.
pub type Hsla = [f32; 4];

/// An opaque colour from 0 to 255 channels, as measured off the screen.
pub const fn rgb(r: u8, g: u8, b: u8) -> Hsla {
    let (r, g, b) = (r as f32 / 255.0, g as f32 / 255.0, b as f32 / 255.0);
    let max = if r > g {
        if r > b { r } else { b }
    } else if g > b {
        g
    } else {
        b
    };
    let min = if r < g {
        if r < b { r } else { b }
    } else if g < b {
        g
    } else {
        b
    };
    let l = (max + min) / 2.0;
    let d = max - min;
    if d == 0.0 {
        return [0.0, 0.0, l, 1.0];
    }
    let s = if l > 0.5 {
        d / (2.0 - max - min)
    } else {
        d / (max + min)
    };
    let h = if max == r {
        let h = (g - b) / d;
        if h < 0.0 { h + 6.0 } else { h }
    } else if max == g {
        (b - r) / d + 2.0
    } else {
        (r - g) / d + 4.0
    };
    [h / 6.0, s, l, 1.0]
}

/// A background: one colour, or a gradient from top to bottom.
#[derive(Clone, Copy)]
pub enum Paint {
    Solid(Hsla),
    Vertical(Hsla, Hsla),
}

pub const CARD: Hsla = [0.0, 0.0, 0.5, 0.05];
pub const LINE: Hsla = [0.0, 0.0, 0.5, 0.18];
/// Vencord's warning card (`--background-feedback-mod-warning`).
pub const WARNING: Hsla = [0.11, 0.9, 0.45, 0.08];
pub const WARNING_LINE: Hsla = [0.11, 0.9, 0.45, 0.35];
/// A card on Phoenix's settings page (`rgb(32 32 36)`), as drawn: `rgb(37 37
/// 41)`. Raised controls are opaque on these, so the shadow
/// under them shows only round their edges.
pub const RAISED_CARD: Hsla = rgb(37, 37, 41);
pub const RAISED_CARD_EDGE: Hsla = rgb(48, 48, 54);
pub const RAISED_CARD_EDGE_HOVER: Hsla = rgb(60, 60, 67);
/// A quick action, resting and hovered (`--control-secondary-background-*`),
/// with a faint outline that brightens under the pointer.
pub const PILL: Hsla = rgb(45, 45, 50);
pub const PILL_HOVER: Hsla = rgb(54, 54, 60);
pub const PILL_EDGE: Hsla = rgb(53, 53, 59);
pub const PILL_EDGE_HOVER: Hsla = rgb(70, 70, 78);
/// Vencord's secondary `Button`: a little lighter at the top than at the
/// bottom, so it reads raised, with a border; all of it brighter on hover.
pub const BUTTON: Paint = Paint::Vertical(rgb(57, 57, 63), rgb(49, 49, 55));
pub const BUTTON_HOVER: Paint = Paint::Vertical(rgb(67, 67, 74), rgb(58, 58, 65));
pub const BUTTON_EDGE: Hsla = rgb(70, 70, 78);
pub const BUTTON_EDGE_HOVER: Hsla = rgb(86, 86, 95);
/// Drop shadows under raised controls: at rest and on hover
/// (`--elevation-high`).
pub const SHADOW: Hsla = [0.0, 0.0, 0.0, 0.22];
pub const SHADOW_HOVER: Hsla = [0.0, 0.0, 0.0, 0.34];
/// A plugin card's description: Vencord's `Paragraph`, a step under the title.
pub const NOTE: Hsla = [0.0, 0.0, 0.76, 1.0];
/// The plugin cards' cog and info icons, and their hover.
pub const ICON_MUTED: Hsla = [0.0, 0.0, 0.52, 1.0];
pub const ICON_HOVER: Hsla = [0.0, 0.0, 0.85, 1.0];
/// An icon button's disc and ring under the pointer, and its ring as it is
/// pressed.
pub const ICON_DISC: Hsla = rgb(58, 58, 65);
pub const ICON_RING: Hsla = rgb(84, 84, 94);
pub const ICON_RING_PRESSED: Hsla = [0.0, 0.0, 0.78, 1.0];
/// Words on the strong button of a popup ("Restart now"), which is filled in
/// the accent as in Vencord.
pub const STRONG_TEXT: Hsla = [0.0, 0.0, 1.0, 1.0];
/// Words on a drawn button or field, and their muted kind.
pub const WORDS: Hsla = [0.0, 0.0, 0.93, 1.0];
pub const WORDS_MUTED: Hsla = [0.0, 0.0, 0.62, 1.0];
pub const DARK_TEXT: Hsla = [0.0, 0.0, 0.08, 1.0];
/// The Plugins page's restart banner and its button: Vencord's warning amber.
pub const AMBER: Hsla = [0.08, 0.95, 0.55, 1.0];
pub const AMBER_HOVER: Hsla = [0.08, 0.95, 0.62, 1.0];
/// A switch, as Vencord's: a white knob with a dark tick on a deep red
/// track when on; a light grey knob with a grey cross on dark grey when off.
/// Only the track is ever red. The greys carry the red's hue (unseen at no
/// saturation) so the tween between them never sweeps round the hues.
pub const TRACK_OFF: Hsla = [0.99, 0.0, 0.22, 1.0];
pub const TRACK_ON: Hsla = [0.99, 0.62, 0.40, 1.0];
pub const KNOB_OFF: Hsla = [0.0, 0.0, 0.80, 1.0];
pub const KNOB_ON: Hsla = [0.0, 0.0, 0.98, 1.0];
/// The tick, and the cross.
pub const MARK: Hsla = [0.0, 0.0, 0.12, 1.0];
pub const MARK_OFF: Hsla = [0.0, 0.0, 0.45, 1.0];
/// The heart on Donate.
/// The Donate heart: Discord's red, `#F23F43`.
pub const HEART: u32 = 0xF23F_43FF;
/// The theme's accent, `0xRRGGBBAA`: [`NO_THEME`] for Discord's blurple,
/// [`RUSTCORD_RED`] for Rustcord's red.
static ACCENT: core::sync::atomic::AtomicU32 = core::sync::atomic::AtomicU32::new(NO_THEME);
/// Discord's blurple, `#5865F2`, with no theme on.
pub const NO_THEME: u32 = 0x5865_F2FF;
/// Rustcord Red's accent; also any theme that names none.
pub const RUSTCORD_RED: u32 = 0;
/// Whether a see-through theme is on: Rustcord's own surfaces let it show.
static SEE: core::sync::atomic::AtomicBool = core::sync::atomic::AtomicBool::new(false);

/// Takes the accent from the theme on.
pub fn set_accent(rgba: u32) {
    ACCENT.store(rgba, core::sync::atomic::Ordering::Relaxed);
}

/// Lets a see-through theme show through Rustcord's cards, buttons, fields,
/// menus and popups too.
pub fn set_see_through(on: bool) {
    SEE.store(on, core::sync::atomic::Ordering::Relaxed);
}

/// An opaque dark grey surface made see-through while a see-through theme
/// is on; any other colour as it is.
fn see_through(mut c: Hsla) -> Hsla {
    if SEE.load(core::sync::atomic::Ordering::Relaxed) && c[3] > 0.99 && c[1] < 0.25 && c[2] < 0.32
    {
        c[3] = 0.42;
    }
    c
}

/// The accent: a switch's track when on, the strong button, a focused field.
pub fn accent() -> Hsla {
    match ACCENT.load(core::sync::atomic::Ordering::Relaxed) {
        RUSTCORD_RED => TRACK_ON,
        c => rgb((c >> 24) as u8, (c >> 16) as u8, (c >> 8) as u8),
    }
}

/// The accent a little lighter, under the pointer.
pub fn accent_hover() -> Hsla {
    let mut a = accent();
    a[2] = (a[2] + 0.06).min(0.95);
    a
}

/// Words on the accent: dark on a bright one such as yellow, else white.
pub fn accent_text() -> Hsla {
    let c = ACCENT.load(core::sync::atomic::Ordering::Relaxed);
    let (r, g, b) = ((c >> 24) & 0xFF, (c >> 16) & 0xFF, (c >> 8) & 0xFF);
    if c != RUSTCORD_RED && 299 * r + 587 * g + 114 * b > 150_000 {
        DARK_TEXT
    } else {
        STRONG_TEXT
    }
}

/// A switch's track when off: grey, in the accent's hue so the tween to it
/// never sweeps round the hues.
pub fn track_off() -> Hsla {
    [accent()[0], 0.0, TRACK_OFF[2], 1.0]
}

/// Added to a switch track's lightness while the pointer is over it.
pub const TRACK_HOVER_LIFT: f32 = 0.06;
/// Popups: the dimmed page behind, the panel, and its edge.
pub const SCRIM: Hsla = [0.0, 0.0, 0.0, 0.6];
pub const PANEL: Hsla = [0.0, 0.0, 0.09, 1.0];
pub const PANEL_LINE: Hsla = [0.0, 0.0, 0.5, 0.22];

/// `0xRRGGBBAA` as `Hsla`.
pub fn from_rgba(c: u32) -> Hsla {
    let mut hsla = rgb((c >> 24) as u8, (c >> 16) as u8, (c >> 8) as u8);
    hsla[3] = (c & 0xFF) as f32 / 255.0;
    hsla
}

/// A colour of Rustcord's own boxes: the theme's `[rustcord] key`, else
/// the theme's Discord colour `token`, so the boxes match the theme, else
/// Rustcord's grey.
fn pick(key: &str, token: &str, fallback: Hsla) -> Hsla {
    let c = crate::themes::ui_colour(key)
        .or_else(|| crate::themes::token(token))
        .map_or(fallback, from_rgba);
    see_through(c)
}

/// The Support the Project card: the theme's `[rustcord] banner`, else a
/// dark shade of its `accent`, else Rustcord's red.
pub fn banner() -> Hsla {
    if let Some(c) = crate::themes::ui_colour("banner") {
        return from_rgba(c);
    }
    crate::themes::ui_colour("accent").map_or(BANNER, |c| {
        let a = from_rgba(c);
        [a[0], 0.72, 0.19, 1.0]
    })
}
/// The soft shapes on the card, a little lighter.
pub fn banner_shape() -> Hsla {
    let b = banner();
    [b[0], (b[1] - 0.1).max(0.0), b[2] + 0.06, 0.55]
}

/// Popups' panel, edge and words.
pub fn panel() -> Hsla {
    pick("panel", "background-base-low", PANEL)
}
pub fn panel_line() -> Hsla {
    pick("panel_line", "border-subtle", PANEL_LINE)
}
pub fn words() -> Hsla {
    pick("text", "text-default", WORDS)
}
pub fn words_muted() -> Hsla {
    pick("text_muted", "text-muted", WORDS_MUTED)
}
/// Plugin cards, theme cards and quick actions.
pub fn card() -> Hsla {
    pick("card", "background-surface-high", RAISED_CARD)
}
pub fn card_line() -> Hsla {
    pick("card_line", "border-subtle", RAISED_CARD_EDGE)
}
pub fn card_line_hover() -> Hsla {
    pick("card_line_hover", "border-normal", RAISED_CARD_EDGE_HOVER)
}
/// Tags, dropdown faces and the like.
/// A theme's own `[rustcord]` colour for `key`, else `or`.
fn own(key: &str, or: impl FnOnce() -> Hsla) -> Hsla {
    crate::themes::ui_colour(key).map_or_else(or, |c| see_through(from_rgba(c)))
}
/// Text fields and dropdown boxes, as the cards.
pub fn input() -> Hsla {
    own("input", card)
}
pub fn input_hover() -> Hsla {
    own("input_hover", pill)
}
/// A dropped-down list of options, as the popups.
pub fn menu() -> Hsla {
    own("menu", panel)
}
pub fn menu_line() -> Hsla {
    own("menu_line", panel_line)
}
pub fn pill() -> Hsla {
    pick("pill", "background-surface-higher", PILL)
}
pub fn pill_hover() -> Hsla {
    pick("pill_hover", "background-surface-highest", PILL_HOVER)
}
pub fn pill_line() -> Hsla {
    pick("pill_line", "border-subtle", PILL_EDGE)
}
pub fn pill_line_hover() -> Hsla {
    pick("pill_line_hover", "border-normal", PILL_EDGE_HOVER)
}
/// Secondary buttons.
pub fn button_fill() -> Paint {
    match crate::themes::ui_colour("button").or_else(|| crate::themes::token("control-secondary-background-default")) {
        Some(c) => Paint::Solid(see_through(from_rgba(c))),
        None => BUTTON,
    }
}
pub fn button_fill_hover() -> Paint {
    match crate::themes::ui_colour("button_hover").or_else(|| crate::themes::token("control-secondary-background-hover")) {
        Some(c) => Paint::Solid(see_through(from_rgba(c))),
        None => BUTTON_HOVER,
    }
}
pub fn button_line() -> Hsla {
    pick("button_line", "control-secondary-border-default", BUTTON_EDGE)
}
pub fn button_line_hover() -> Hsla {
    pick("button_line_hover", "control-secondary-border-hover", BUTTON_EDGE_HOVER)
}
/// A round icon button's disc and ring under the pointer.
pub fn icon_disc() -> Hsla {
    pick("icon_disc", "background-mod-normal", ICON_DISC)
}
pub fn icon_ring() -> Hsla {
    pick("icon_ring", "border-normal", ICON_RING)
}
/// The banner: dark red under a few big, soft shapes a little lighter, white
/// words, and Vencord's `overlayPrimary` Donate button in near white.
pub const BANNER: Hsla = [0.985, 0.72, 0.19, 1.0];
pub const BANNER_TEXT: Hsla = [0.0, 0.0, 1.0, 1.0];
pub const DONATE: Paint = Paint::Solid([0.0, 0.0, 1.0, 1.0]);
pub const DONATE_HOVER: Paint = Paint::Solid([0.0, 0.0, 0.92, 1.0]);
pub const DONATE_TEXT: Hsla = [0.0, 0.0, 0.10, 1.0];

/// `a` to `b` by `t` in `0..=1`.
pub fn mix(a: Hsla, b: Hsla, t: f32) -> Hsla {
    core::array::from_fn(|n| a[n] + (b[n] - a[n]) * t)
}

/// A `Div` being built. Every builder moves the value, so two buffers take
/// turns.
pub struct Div<'f> {
    f: &'f Fns,
    a: Scratch,
    b: Scratch,
}

impl<'f> Div<'f> {
    /// # Safety
    /// Phoenix's UI thread, during a render; the same holds for every method.
    pub unsafe fn new(f: &'f Fns, caller: &'static Location) -> Self {
        let mut div = Self {
            f,
            a: Scratch::new(),
            b: Scratch::new(),
        };
        // SAFETY: the constructor fills the buffer.
        unsafe { (f.div_new)(div.a.ptr(), caller) };
        div
    }

    /// A column: children take its full width.
    pub unsafe fn column(f: &'f Fns, caller: &'static Location) -> Self {
        // SAFETY: each builder moves the previous value into the next.
        unsafe {
            let mut div = Self::new(f, caller);
            (f.div_flex)(div.b.ptr(), div.a.ptr());
            (f.div_flex_col)(div.a.ptr(), div.b.ptr());
            div
        }
    }

    pub unsafe fn row(f: &'f Fns, caller: &'static Location) -> Self {
        // SAFETY: as above.
        unsafe {
            let mut div = Self::new(f, caller);
            (f.div_flex)(div.b.ptr(), div.a.ptr());
            core::mem::swap(&mut div.a, &mut div.b);
            div
        }
    }

    pub unsafe fn child(&mut self, any: &mut Scratch) {
        // SAFETY: moves the `Div` and the element into the new `Div`.
        unsafe { (self.f.div_child)(self.b.ptr(), self.a.ptr(), any.ptr()) };
        core::mem::swap(&mut self.a, &mut self.b);
    }

    pub unsafe fn into_any(mut self) -> Scratch {
        let mut any = Scratch::new();
        // SAFETY: moves the `Div` into the element.
        unsafe { (self.f.div_into_any)(any.ptr(), self.a.ptr()) };
        any
    }

    pub unsafe fn finish(mut self, out: *mut u8) {
        // SAFETY: `out` takes one `AnyElement`.
        unsafe { (self.f.div_into_any)(out, self.a.ptr()) };
    }

    unsafe fn style(&mut self) -> *mut u8 {
        // SAFETY: a `Div` holds its interactivity second, which boxes the
        // style, as `Div::flex` reaches it.
        unsafe {
            let interactivity = *self.a.ptr().add(8).cast::<*const u8>();
            *interactivity.add(self.f.style_box).cast::<*mut u8>()
        }
    }

    unsafe fn length(&mut self, offset: usize, tag: u32, value: f32) {
        // SAFETY: `offset` is a length field: a tag, then an `f32`.
        unsafe {
            let field = self.style().add(offset);
            field.cast::<u32>().write_unaligned(tag);
            field.add(4).cast::<f32>().write_unaligned(value);
        }
    }

    /// `[top, right, bottom, left]` in pixels.
    pub unsafe fn padding(&mut self, sides: [f32; 4]) {
        for (offset, px) in at::PADDING.into_iter().zip(sides) {
            // SAFETY: padding fields.
            unsafe { self.length(offset, PIXELS, px) };
        }
    }

    pub unsafe fn gap(&mut self, px: f32) {
        for offset in at::GAP {
            // SAFETY: gap fields.
            unsafe { self.length(offset, PIXELS, px) };
        }
    }

    pub unsafe fn radius(&mut self, px: f32) {
        for offset in at::RADII {
            // SAFETY: radius fields.
            unsafe { self.length(offset, PIXELS, px) };
        }
    }

    pub unsafe fn height(&mut self, px: f32) {
        // SAFETY: the height field.
        unsafe { self.length(at::HEIGHT, PIXELS, px) };
    }

    /// A share of the parent's width, and never wider for its content.
    pub unsafe fn share(&mut self, fraction: f32) {
        // SAFETY: width fields.
        unsafe {
            self.length(at::WIDTH, FRACTION, fraction);
            self.length(at::MIN_WIDTH, PIXELS, 0.0);
        }
    }

    /// A one pixel border.
    pub unsafe fn border(&mut self, hsla: [f32; 4]) {
        // SAFETY: forwarded.
        unsafe { self.border_width(1.0, hsla) };
    }

    pub unsafe fn border_width(&mut self, px: f32, hsla: [f32; 4]) {
        for offset in at::BORDER_WIDTHS {
            // SAFETY: border width fields.
            unsafe { self.length(offset, PIXELS, px) };
        }
        // SAFETY: the border colour field.
        unsafe { self.optional(at::BORDER_COLOR, hsla) };
    }

    /// A fixed size in pixels that never shrinks.
    pub unsafe fn size(&mut self, width: f32, height: f32) {
        // SAFETY: size fields.
        unsafe {
            self.length(at::WIDTH, PIXELS, width);
            self.length(at::MIN_WIDTH, PIXELS, width);
            self.height(height);
        }
    }

    /// Takes the space its siblings leave, however long its text.
    pub unsafe fn grow(&mut self) {
        // SAFETY: the flex grow and minimum width fields.
        unsafe {
            self.optional(at::FLEX_GROW, [1.0]);
            self.length(at::MIN_WIDTH, PIXELS, 0.0);
        }
    }

    /// Out of the flow, over the parent; drawn in child order.
    pub unsafe fn absolute(&mut self) {
        // SAFETY: the position byte.
        unsafe { self.style().add(at::POSITION).write(ABSOLUTE) };
    }

    /// Absolute, covering the parent.
    pub unsafe fn cover(&mut self) {
        // SAFETY: position and inset fields.
        unsafe {
            self.absolute();
            for offset in at::INSET {
                self.length(offset, PIXELS, 0.0);
            }
        }
    }

    /// Lays the children out bottom to top. GPUI paints in child order, so
    /// a column built backwards this way paints its top child last, over
    /// the rest: how a list that drops down over them stays on top.
    pub unsafe fn reverse(&mut self) {
        // SAFETY: the direction byte.
        unsafe { self.style().add(at::FLEX_DIRECTION).write(COLUMN_REVERSE) };
    }

    /// Absolute, `top` pixels down from the parent's top and as wide as it;
    /// its height its own. Out of flow, so the parent keeps its size.
    pub unsafe fn drop_below(&mut self, top: f32) {
        // SAFETY: position and inset fields.
        unsafe {
            self.absolute();
            self.length(at::INSET[0], PIXELS, top);
            self.length(at::INSET[1], PIXELS, 0.0);
            self.length(at::INSET[3], PIXELS, 0.0);
        }
    }

    /// Absolute, at a distance from the parent's left and top.
    pub unsafe fn place(&mut self, left: f32, top: f32) {
        // SAFETY: position and inset fields.
        unsafe {
            self.absolute();
            self.length(at::INSET[0], PIXELS, top);
            self.length(at::INSET[3], PIXELS, left);
        }
    }

    /// Cuts off what sticks out, clicks included.
    pub unsafe fn clip(&mut self) {
        // SAFETY: the two overflow bytes.
        unsafe {
            let field = self.style().add(at::OVERFLOW);
            field.write(HIDDEN);
            field.add(1).write(HIDDEN);
        }
    }

    pub unsafe fn opacity(&mut self, value: f32) {
        // SAFETY: the opacity field.
        unsafe { self.optional(at::OPACITY, [value]) };
    }

    /// Children centred along the main axis.
    pub unsafe fn justify_center(&mut self) {
        // SAFETY: the justify content byte.
        unsafe { self.style().add(at::JUSTIFY_CONTENT).write(CENTER) };
    }

    /// Children centred across a row.
    pub unsafe fn align_center(&mut self) {
        // SAFETY: the align items byte.
        unsafe { self.style().add(at::ALIGN_ITEMS).write(CENTER) };
    }

    /// Children centred both ways.
    pub unsafe fn center(&mut self) {
        // SAFETY: the alignment bytes.
        unsafe {
            self.align_center();
            self.justify_center();
        }
    }

    /// An `Option` of floats: a tag, then the value.
    unsafe fn optional<const N: usize>(&mut self, offset: usize, value: [f32; N]) {
        // SAFETY: `offset` is such a field.
        unsafe {
            let field = self.style().add(offset);
            field.cast::<u32>().write_unaligned(1);
            field.add(4).cast::<[f32; N]>().write_unaligned(value);
        }
    }

    /// The colour, size and weight that plain strings inside inherit.
    pub unsafe fn font(&mut self, hsla: [f32; 4], size: f32, weight: f32) {
        // SAFETY: text style fields.
        unsafe {
            self.optional(at::TEXT_COLOR, hsla);
            self.length(at::FONT_SIZE, PIXELS, size);
            self.optional(at::FONT_WEIGHT, [weight]);
        }
    }

    /// The text size inherited inside, alone. Mana icons take their size
    /// from it, as text does.
    pub unsafe fn text_size(&mut self, px: f32) {
        // SAFETY: the font size field, a length.
        unsafe { self.length(at::FONT_SIZE, PIXELS, px) };
    }

    pub unsafe fn line_height(&mut self, px: f32) {
        // SAFETY: the line height field, a length.
        unsafe { self.length(at::LINE_HEIGHT, PIXELS, px) };
    }

    pub unsafe fn background(&mut self, hsla: [f32; 4]) {
        // SAFETY: the background field of this `Div`'s style.
        unsafe { solid(self.style(), hsla) };
    }

    pub unsafe fn paint(&mut self, paint: Paint) {
        // SAFETY: the background field of this `Div`'s style.
        unsafe { fill(self.style(), paint) };
    }

    /// Absolute, inset from each of the parent's edges by a fraction of the
    /// parent's size: top, right, bottom, left.
    pub unsafe fn inset_fraction(&mut self, sides: [f32; 4]) {
        // SAFETY: position and inset fields.
        unsafe {
            self.absolute();
            for (offset, fraction) in at::INSET.into_iter().zip(sides) {
                self.length(offset, FRACTION, fraction);
            }
        }
    }

    /// Absolute, at these distances inside the parent's edges: top, right,
    /// bottom, left. Negative reaches past them.
    pub unsafe fn inset(&mut self, sides: [f32; 4]) {
        // SAFETY: position and inset fields.
        unsafe {
            self.absolute();
            for (offset, px) in at::INSET.into_iter().zip(sides) {
                self.length(offset, PIXELS, px);
            }
        }
    }

    /// While the pointer is over this `Div`, its background is `fill` and it
    /// sits `lift` pixels higher (Vencord's `translateY(-1px)`): GPUI's own
    /// `hover_style`, which also redraws as the pointer comes and goes.
    ///
    /// Call it after every other setter. The hover style starts as a copy of
    /// the style so far, so refining with it changes only what is set here;
    /// the copy is sound because the setters above write plain values only,
    /// never anything a `StyleRefinement` owns on the heap.
    pub unsafe fn hover(&mut self, fill: Hsla, lift: f32) {
        // SAFETY: forwarded.
        unsafe { self.hover_with(Paint::Solid(fill), lift, None) };
    }

    /// `hover` with any paint, and a border colour if `edge` is given (the
    /// border's width must already be set).
    pub unsafe fn hover_with(&mut self, paint: Paint, lift: f32, edge: Option<Hsla>) {
        let f = self.f;
        // SAFETY: the `Interactivity` is the `Div`'s second word, as in
        // `style`; the hover slot is an `Option<Box<StyleRefinement>>`, null
        // when `None`. The box comes from GPUI's own allocator, so GPUI
        // frees it when it drops the `Div`.
        unsafe {
            let interactivity = *self.a.ptr().add(8).cast::<*mut u8>();
            let slot = interactivity.add(f.hover_style).cast::<*mut u8>();
            if !slot.read_unaligned().is_null() {
                return;
            }
            let base = self.style();
            let hovered = (f.alloc)(f.style_size, 8);
            if hovered.is_null() {
                return;
            }
            core::ptr::copy_nonoverlapping(base, hovered, f.style_size);
            fill(hovered, paint);
            if let Some(edge) = edge {
                let field = hovered.add(at::BORDER_COLOR);
                field.cast::<u32>().write_unaligned(1);
                field.add(4).cast::<Hsla>().write_unaligned(edge);
            }
            if lift != 0.0 {
                // From wherever `offset_y` put it, so a press still shows.
                let top = pixels(hovered, at::INSET[0]).unwrap_or(0.0);
                let bottom = pixels(hovered, at::INSET[2]).unwrap_or(0.0);
                write_length(hovered, at::INSET[0], PIXELS, top - lift);
                write_length(hovered, at::INSET[2], PIXELS, bottom + lift);
            }
            slot.write_unaligned(hovered);
        }
    }

    /// The colour words and icons inside take while hovered. Call it after
    /// `hover` or `hover_with`, which make the hover style it changes.
    pub unsafe fn hover_text(&mut self, hsla: Hsla) {
        // SAFETY: as in `hover`: the hover slot holds GPUI's boxed
        // `StyleRefinement`, or null.
        unsafe {
            let interactivity = *self.a.ptr().add(8).cast::<*mut u8>();
            let hovered = interactivity
                .add(self.f.hover_style)
                .cast::<*mut u8>()
                .read_unaligned();
            if hovered.is_null() {
                return;
            }
            let field = hovered.add(at::TEXT_COLOR);
            field.cast::<u32>().write_unaligned(1);
            field.add(4).cast::<Hsla>().write_unaligned(hsla);
        }
    }

    /// Moves the `Div` down by `px` without moving anything else: a relative
    /// offset in flow, or a shifted absolute cover. Set insets first.
    pub unsafe fn offset_y(&mut self, px: f32) {
        // SAFETY: inset fields; top wins over bottom in flow.
        unsafe {
            let style = self.style();
            let top = pixels(style, at::INSET[0]).unwrap_or(0.0);
            let bottom = pixels(style, at::INSET[2]).unwrap_or(0.0);
            write_length(style, at::INSET[0], PIXELS, top + px);
            write_length(style, at::INSET[2], PIXELS, bottom - px);
        }
    }

    pub unsafe fn width(&mut self, px: f32) {
        // SAFETY: width fields.
        unsafe {
            self.length(at::WIDTH, PIXELS, px);
            self.length(at::MIN_WIDTH, PIXELS, px);
        }
    }
}

/// A length field's value when it holds pixels.
///
/// # Safety
/// `style` is a live `StyleRefinement`; `offset` one of its length fields.
unsafe fn pixels(style: *mut u8, offset: usize) -> Option<f32> {
    // SAFETY: a length is a tag, then an `f32`.
    unsafe {
        let field = style.add(offset);
        (field.cast::<u32>().read_unaligned() == PIXELS)
            .then(|| field.add(4).cast::<f32>().read_unaligned())
    }
}

/// # Safety
/// `style` is a live `StyleRefinement`; `offset` one of its length fields.
unsafe fn write_length(style: *mut u8, offset: usize, tag: u32, value: f32) {
    // SAFETY: a length is a tag, then an `f32`.
    unsafe {
        let field = style.add(offset);
        field.cast::<u32>().write_unaligned(tag);
        field.add(4).cast::<f32>().write_unaligned(value);
    }
}

/// GPUI's background tags and the angle of a gradient that runs downwards.
const LINEAR_GRADIENT: u32 = 1;
const DOWNWARDS: f32 = 180.0;

/// # Safety
/// `style` is a live `StyleRefinement`.
unsafe fn fill(style: *mut u8, paint: Paint) {
    let (top, bottom) = match paint {
        // SAFETY: forwarded.
        Paint::Solid(hsla) => return unsafe { solid(style, hsla) },
        Paint::Vertical(top, bottom) => (top, bottom),
    };
    // SAFETY: the background field, written as a linear gradient: tag, sRGB,
    // a solid colour GPUI ignores, the angle, then the two stops.
    unsafe {
        let fill = style.add(at::BACKGROUND);
        fill.write_bytes(0, at::BACKGROUND_END - at::BACKGROUND);
        fill.cast::<u32>().write_unaligned(LINEAR_GRADIENT);
        fill.add(8).cast::<Hsla>().write_unaligned(top);
        fill.add(24).cast::<f32>().write_unaligned(DOWNWARDS);
        fill.add(28).cast::<Hsla>().write_unaligned(top);
        fill.add(44).cast::<f32>().write_unaligned(0.0);
        fill.add(48).cast::<Hsla>().write_unaligned(bottom);
        fill.add(64).cast::<f32>().write_unaligned(1.0);
    }
}

/// # Safety
/// `style` is a live `StyleRefinement`.
unsafe fn solid(style: *mut u8, hsla: Hsla) {
    let hsla = see_through(hsla);
    // SAFETY: the background field, written as a solid fill.
    unsafe {
        let fill = style.add(at::BACKGROUND);
        fill.write_bytes(0, at::BACKGROUND_END - at::BACKGROUND);
        fill.add(8).cast::<[f32; 4]>().write_unaligned(hsla);
    }
}

/// Discord's text.
///
/// # Safety
/// Phoenix's UI thread, during a render.
pub unsafe fn text(
    f: &Fns,
    line: &'static str,
    style: u16,
    color: u32,
    caller: &'static Location,
) -> Scratch {
    let mut string = Scratch::new();
    let mut value = Scratch::new();
    let mut any = Scratch::new();
    // SAFETY: the string moves into the text, the text into the element.
    unsafe {
        (f.literal)(string.ptr(), line.as_ptr(), line.len());
        (f.text_new)(value.ptr(), style, string.ptr(), caller);
        value
            .ptr()
            .add(f.text_color)
            .cast::<u32>()
            .write_unaligned(color);
        (f.text_into_any)(any.ptr(), value.ptr());
    }
    any
}

/// A bare string, styled by the `Div` around it.
///
/// # Safety
/// Phoenix's UI thread, during a render.
pub unsafe fn plain(f: &Fns, line: &'static str) -> Scratch {
    let mut string = Scratch::new();
    let mut any = Scratch::new();
    // SAFETY: the string moves into the element.
    unsafe {
        (f.literal)(string.ptr(), line.as_ptr(), line.len());
        (f.str_into_any)(any.ptr(), string.ptr());
    }
    any
}

/// Discord's button. Its label may be empty, where Rustcord draws its own
/// content over it.
///
/// # Safety
/// Phoenix's UI thread, during a render; `handler` and `vtable` make an `Rc`
/// that is never freed.
pub unsafe fn button(
    f: &Fns,
    id: &'static str,
    label: &'static str,
    variant: u8,
    handler: *const c_void,
    vtable: *const c_void,
) -> Scratch {
    let mut text = Scratch::new();
    let mut value = Scratch::new();
    let mut any = Scratch::new();
    // SAFETY: the label moves into the button, the button into the element.
    // A new button has no handler, so there is nothing to drop.
    unsafe {
        (f.literal)(text.ptr(), label.as_ptr(), label.len());
        (f.button_new)(value.ptr(), id.as_ptr(), id.len(), text.ptr());
        value.ptr().add(f.button_variant).write(variant);
        let slot = value.ptr().add(f.button_click);
        slot.cast::<*const c_void>().write_unaligned(handler);
        slot.add(8).cast::<*const c_void>().write_unaligned(vtable);
        (f.button_into_any)(any.ptr(), value.ptr());
    }
    any
}

/// One of Discord's icons, in the theme's icon colour, or in `tint`
/// (`0xRRGGBBAA`, as GPUI's `rgba`).
///
/// # Safety
/// Phoenix's UI thread, during a render.
pub unsafe fn icon(
    f: &Fns,
    id: u16,
    scale: f32,
    tint: Option<u32>,
    caller: &'static Location,
) -> Scratch {
    let mut art = Scratch::new();
    let mut any = Scratch::new();
    // SAFETY: the fields Discord writes when it builds an `IconArt`; the rest
    // stay zero, which is `None` for each.
    unsafe {
        let p = art.ptr();
        p.cast::<u64>().write(u64::MAX);
        p.add(0x48).write(0xFF);
        p.add(0x68).cast::<f32>().write(scale);
        p.add(0x70).cast::<u16>().write(id);
        // The art's colours: one for the whole icon and one for each of its
        // layers, each an `Option<u32>` the renderer prefers to the theme's.
        if let Some(rgba) = tint {
            for slot in [0x20, 0x28, 0x30, 0x38] {
                p.add(slot).cast::<u32>().write(1);
                p.add(slot + 4).cast::<u32>().write(rgba);
            }
        }
        (f.icon_into_any)(any.ptr(), p, caller);
    }
    any
}

/// An icon in a `px` square box. Mana icons fill the box Discord gives them,
/// as its own call sites wrap each `IconArt` in a sized `Div`.
///
/// # Safety
/// Phoenix's UI thread, during a render.
pub unsafe fn icon_sized(
    f: &Fns,
    id: u16,
    px: f32,
    tint: Option<u32>,
    caller: &'static Location,
) -> Scratch {
    // SAFETY: forwarded.
    unsafe {
        let mut frame = Div::row(f, caller);
        frame.size(px, px);
        frame.center();
        frame.text_size(px);
        frame.child(&mut icon(f, id, px / 16.0, tint, caller));
        frame.into_any()
    }
}

/// Discord's avatar sizes, as indices: 16, 20, 24, 32, 40, 44, 48, 56, 72,
/// 80, 96, 120, 152 pixels.
pub const AVATAR_20: u8 = 1;
pub const AVATAR_24: u8 = 2;
pub const AVATAR_96: u8 = 10;

/// The avatar index for a picture drawn in a `px` box.
pub fn avatar_size(px: f32) -> u8 {
    match px as u32 {
        0..=16 => 0,
        17..=20 => AVATAR_20,
        21..=24 => AVATAR_24,
        25..=32 => 3,
        33..=40 => 4,
        41..=44 => 5,
        45..=48 => 6,
        49..=56 => 7,
        57..=72 => 8,
        73..=80 => 9,
        81..=96 => AVATAR_96,
        97..=120 => 11,
        _ => 12,
    }
}

/// Discord's round avatar showing the picture at `url`, `size` an index of
/// `AVATAR_*`. The calls are those of the Appearance page's example avatar.
///
/// # Safety
/// Phoenix's UI thread, during a render.
pub unsafe fn avatar(f: &Fns, url: &'static str, size: u8) -> Scratch {
    let mut value = Scratch::new();
    let mut pictured = Scratch::new();
    let mut any = Scratch::new();
    // A `String` with no capacity: dropping it frees nothing.
    let mut string = [0, url.as_ptr() as usize, url.len()];
    // SAFETY: the avatar moves into the one with the picture, and that into
    // the element.
    unsafe {
        (f.avatar_new)(value.ptr(), url.as_ptr(), 0);
        value.ptr().add(f.avatar_shape + 1).write(size);
        let media = (f.avatar_media)(&mut string);
        (f.avatar_set_media)(pictured.ptr(), value.ptr(), media);
        (f.avatar_into_any)(any.ptr(), pictured.ptr());
    }
    any
}
