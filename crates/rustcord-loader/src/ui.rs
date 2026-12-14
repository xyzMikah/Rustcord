//! Draws Rustcord's pages (`pages`) the way Vencord builds its settings tabs.
//!
//! | Vencord (`src/components`) | Here |
//! |---|---|
//! | `settings/SpecialCard` | `banner`: words and Donate left, picture right |
//! | `settings/QuickAction` | `quick_actions`: a card of pills, three a row |
//! | `FormSwitch`, `Switch` | `switch_row`, `switch_control` |
//! | `Button` | `button`: drawn here, secondary grey |
//! | `Card`, `Divider`, `Heading`, `Paragraph` | `card`, `Block::Divider`, text |
//! | `tabs/plugins` and `AddonCard` | `plugins_header`, `filters`, `plugin_grid` |
//! | `RestartCard` / `openModal` | `popup`: centred, over a dimmed window |
//!
//! Animations:
//! - Hover: GPUI's hover style (`Div::hover`) for every drawn control, with
//!   Vencord's lighter background and edge, and the pills' and cards' 1 pixel
//!   rise onto a soft shadow.
//! - Click: a quick highlight over the control that fades (`press_glow`);
//!   nothing moves or bounces.
//! - Switches: a critically damped spring of about 250 ms moves the knob,
//!   tweens the fill and crossfades the tick and cross (`anim::settle`).
//! - Popups: fade in as the panel grows from 96% about its centre in 150 ms,
//!   fade out in 120 ms; the dimmed page or Escape closes them.
//!
//! Clicks: under each drawn control lies Discord's button with an empty label,
//! all but invisible. Drawn layers above it make no hitbox that blocks the
//! pointer (a hover style's hitbox does not), so the button still takes the
//! click while the drawing shows the hover. While a popup is open the page's
//! buttons still get clicks, and their handlers ignore them.

use core::ffi::c_void;
use std::sync::OnceLock;

use crate::actions::{self, Action, Icon};
use crate::elements::{self, Div, Hsla, Paint, Scratch};
use crate::modal::{self, Modal};
use crate::pages::{Block, CALLER, Tab, Tone};
use crate::plugins::{self, PLUGINS, Plugin, Setting};
use crate::settings::{icon, ui_fns};
use crate::toggles;

/// The banner's picture: the developer's GitHub avatar.
const PICTURE: &str = "https://github.com/xyzMikah.png";

/// A column holding the tab's blocks, and the open popup over them.
///
/// # Safety
/// Phoenix's UI thread, during a render; `sret` takes one `AnyElement`.
pub unsafe fn page(sret: *mut u8, tab: &'static Tab) {
    let f = ui_fns();
    modal::hook_escape();
    // SAFETY: forwarded.
    unsafe {
        // The popup is a sibling of the content column, never a child of it.
        // A popup belongs over the page, not in its flow, and splitting the
        // two keeps the page's size unchanged when one opens.
        let mut root = Div::column(f, &CALLER);
        let mut content = Div::column(f, &CALLER);
        content.grow();
        // Discord's settings pane leaves about 60 pixels above the first block
        // (its own page padding). The home tab's banner sits at the top of the
        // page in Vencord, so the whole page is raised into that gap.
        if matches!(tab.blocks.first(), Some(Block::Banner)) {
            content.offset_y(-48.0);
        }
        // Built bottom up and laid out top down again, so each block paints
        // over the ones below it: a menu that drops down from a block floats
        // over what follows.
        content.reverse();
        for (n, block) in tab.blocks.iter().enumerate().rev() {
            let Some(mut element) = block_element(block) else {
                continue;
            };
            let mut spaced = Div::column(f, &CALLER);
            spaced.padding([0.0, 0.0, space_after(tab, n), 0.0]);
            spaced.child(&mut element);
            content.child(&mut spaced.into_any());
        }
        root.child(&mut content.into_any());
        if let Some(mut popup) = popup() {
            root.child(&mut popup);
        }
        root.finish(sret);
    }
}

/// Vencord's bottom margins, the collapsing ones merged. Each value is taken
/// from the CSS of the component the block stands for.
fn space_after(tab: &Tab, n: usize) -> f32 {
    let block = &tab.blocks[n];
    let next = tab.blocks.get(n + 1);
    let before_switch = matches!(next, Some(Block::Switch(_)));
    let before_grid = matches!(next, Some(Block::PluginGrid));
    // Backup & Restore's `Flex` gap is `0.5em` between every child.
    if tab.id == "rc-backup-restore" {
        return 8.0;
    }
    match block {
        // A heading's `bottom8` (8) before the switch list; the switches' own
        // wrapper adds its `margin-bottom` after them.
        Block::Heading(_) | Block::HeadingStrong(_) if before_switch => 8.0,
        // `.vc-plugins-grid` has `margin-top: 16px` and the heading none.
        Block::Heading(_) | Block::HeadingStrong(_) if before_grid => 16.0,
        Block::Heading(_) | Block::HeadingStrong(_) => 8.0,
        // A paragraph's `bottom8` before its buttons.
        Block::Text(_) | Block::TextLarge(_) if matches!(next, Some(Block::Buttons(_))) => 8.0,
        // `.vc-settings-switches` gap 8 plus `.vc-form-switch-wrapper` 20.
        Block::Switch(_) if matches!(next, Some(Block::Switch(_))) => 28.0,
        Block::Switch(_) => 20.0,
        // The plugins page's cards and headings.
        Block::PluginsHeader => 8.0,
        Block::Filters => 20.0,
        Block::PluginGrid | Block::ThemeGrid => 0.0,
        // `1em` under cards, quick actions, dividers and paragraphs.
        _ => 16.0,
    }
}

/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn block_element(block: &'static Block) -> Option<Scratch> {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        Some(match block {
            Block::Banner => banner(),
            Block::Heading(title) => heading(title),
            Block::HeadingStrong(title) => heading_strong(title),
            Block::Text(lines) => {
                let mut column = Div::column(f, &CALLER);
                column.gap(4.0);
                for line in *lines {
                    column.child(&mut text(line, elements::SMALL, elements::DEFAULT));
                }
                column.into_any()
            }
            Block::TextLarge(lines) => {
                let mut column = Div::column(f, &CALLER);
                column.gap(4.0);
                for line in *lines {
                    column.child(&mut text(line, elements::BODY, elements::DEFAULT));
                }
                column.into_any()
            }
            Block::Card(tone, title, lines) => card(*tone, title, lines),
            Block::Switch(switch) => {
                return switch_row(switch.id, switch.title, switch.description);
            }
            Block::QuickActions(ids) => quick_actions(ids),
            Block::Buttons(ids) => buttons(ids),
            Block::Divider => {
                let mut line = Div::new(f, &CALLER);
                line.height(1.0);
                line.background(elements::LINE);
                line.into_any()
            }
            Block::PluginsHeader => plugins_header()?,
            Block::Filters => filters(),
            Block::PluginGrid => plugin_grid(),
            Block::ThemeGrid => columns_grid(
                crate::pages::theme_cards()
                    .iter()
                    .map(|c| move || theme_card(c)),
            ),
            Block::UpdateStatus => update_status()?,
            Block::UntilThemeOn(hint) => {
                if any_theme_on() {
                    return None;
                }
                return block_element(hint);
            }
        })
    }
}

// --- Text -------------------------------------------------------------------

/// Discord's text in one of its styles and colours.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn text(line: &'static str, style: u16, color: u32) -> Scratch {
    // SAFETY: forwarded.
    unsafe { elements::text(ui_fns(), line, style, color, &CALLER) }
}

/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn heading(line: &'static str) -> Scratch {
    // SAFETY: forwarded.
    unsafe { text(line, elements::HEADING, elements::DEFAULT) }
}

/// Vencord's `h4`: 16 pixels, semibold, used by the plugins page's headings
/// and cards.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn heading_strong(line: &'static str) -> Scratch {
    // SAFETY: forwarded.
    unsafe { styled(line, elements::words(), 16.0, 600.0, 20.0) }
}

/// A bare string in its own colour, size, weight and line height.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn styled(line: &'static str, color: Hsla, size: f32, weight: f32, height: f32) -> Scratch {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        let mut words = Div::column(f, &CALLER);
        words.font(color, size, weight);
        words.line_height(height);
        words.child(&mut elements::plain(f, line));
        words.into_any()
    }
}

/// A Mana icon by name in a `px` box, in the colour of the words around it.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn mana_icon(name: &str, px: f32) -> Option<Scratch> {
    // SAFETY: forwarded.
    unsafe { tinted_icon(name, px, None) }
}

/// A Mana icon in a `px` box in `tint` (`0xRRGGBBAA`), or the theme's colour.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn tinted_icon(name: &str, px: f32, tint: Option<u32>) -> Option<Scratch> {
    let id = icon(name)?;
    // SAFETY: forwarded.
    Some(unsafe { elements::icon_sized(ui_fns(), id, px, tint, &CALLER) })
}

/// An action's icon: a Mana icon, or a picture from the web in a circle.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn action_icon(icon: Icon, px: f32, tint: Option<u32>) -> Option<Scratch> {
    // SAFETY: forwarded.
    unsafe {
        match icon {
            Icon::Mana(name) => tinted_icon(name, px, tint),
            Icon::Picture(url) => {
                let f = ui_fns();
                let mut frame = Div::row(f, &CALLER);
                frame.size(px, px);
                frame.center();
                // Vencord's GitHub mark fills 24 of its 30 unit box.
                frame.child(&mut elements::avatar(
                    f,
                    url,
                    elements::avatar_size(px * 0.8),
                ));
                Some(frame.into_any())
            }
        }
    }
}

// --- Cards --------------------------------------------------------------------

/// Vencord's `Card`: `1em` padding, 8 pixel corners, a subtle border.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn card(tone: Tone, title: &'static str, lines: &'static [&'static str]) -> Scratch {
    let f = ui_fns();
    let (fill, edge) = match tone {
        Tone::Plain => (elements::CARD, elements::LINE),
        Tone::Warning => (elements::WARNING, elements::WARNING_LINE),
    };
    // SAFETY: forwarded.
    unsafe {
        let mut card = Div::column(f, &CALLER);
        card.padding([16.0; 4]);
        card.gap(4.0);
        card.radius(8.0);
        card.background(fill);
        card.border(edge);
        card.child(&mut heading(title));
        for line in lines {
            card.child(&mut text(line, elements::SMALL, elements::DEFAULT));
        }
        card.into_any()
    }
}

// --- Buttons --------------------------------------------------------------------

/// A hit area's label, never seen: Discord's button is as wide as its
/// label, so this makes it wider than anything it covers, and the area
/// cuts it to size. With no label it was a small button in the middle, and
/// clicks beside it went past.
const WIDE: &str = "MMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMMM";

/// Covers its parent with Discord's button, all but invisible, to
/// take the clicks. Add it before the drawing it lies under.
///
/// # Safety
/// As for `elements::button`.
unsafe fn hit_area(id: &'static str, handler: *const c_void, vtable: *const c_void) -> Scratch {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        let mut area = Div::column(f, &CALLER);
        area.cover();
        // A button shorter than what it covers sits in its middle.
        area.justify_center();
        // Not zero: a fully transparent element may be left out entirely.
        area.opacity(0.001);
        // Cut to the area, so it takes clicks there and nowhere else.
        area.clip();
        area.child(&mut elements::button(f, id, WIDE, 1, handler, vtable));
        area.into_any()
    }
}

/// An action's click target.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn action_hit_area(action: &'static Action) -> Option<Scratch> {
    let handler = actions::handler(action)?;
    // SAFETY: forwarded; the handler is one of the static `Rc` boxes.
    Some(unsafe {
        hit_area(
            action.id,
            handler,
            core::ptr::from_ref(&actions::VTABLE).cast(),
        )
    })
}

/// A catch for clicks over a large area. A hit area is one of Discord's
/// buttons, which keeps its own height: over a tall area it is only a strip
/// across the middle. This stacks `rows` bands, each with its own button
/// cut to `BAND` pixels, so every point of the area takes the click.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn catch_bands(action: &'static Action, rows: usize) -> Option<Scratch> {
    /// No taller than any of Discord's buttons, so each band is all button.
    const BAND: f32 = 24.0;
    let f = ui_fns();
    let handler = actions::handler(action)?;
    let vtable = core::ptr::from_ref(&actions::VTABLE).cast();
    // SAFETY: forwarded; the handler is one of the static `Rc` boxes.
    unsafe {
        let mut column = Div::column(f, &CALLER);
        column.cover();
        column.clip();
        column.opacity(0.001);
        for row in 0..rows {
            let mut band = Div::column(f, &CALLER);
            band.height(BAND);
            band.clip();
            band.justify_center();
            band.child(&mut elements::button(
                f,
                band_id(action.id, row),
                WIDE,
                1,
                handler,
                vtable,
            ));
            column.child(&mut band.into_any());
        }
        Some(column.into_any())
    }
}

/// `id` and a band's number: each of GPUI's elements keeps its own id.
fn band_id(id: &'static str, row: usize) -> &'static str {
    use std::collections::HashMap;
    use std::sync::Mutex;
    static IDS: Mutex<Option<HashMap<(&str, usize), &str>>> = Mutex::new(None);
    let Ok(mut ids) = IDS.lock() else {
        return id;
    };
    ids.get_or_insert_with(HashMap::new)
        .entry((id, row))
        .or_insert_with(|| Box::leak(format!("{id}#{row}").into_boxed_str()))
}

/// How a drawn button looks.
#[derive(Clone, Copy)]
struct Look {
    fill: Paint,
    hover: Paint,
    words: Hsla,
    /// The border at rest and under the pointer, if any.
    edge: Option<(Hsla, Hsla)>,
    /// The icon's own colour (`0xRRGGBBAA`), when not the theme's.
    icon: Option<u32>,
    /// Fixed height; the width follows the words unless `wide`.
    height: f32,
    /// Fills its parent's width.
    wide: bool,
}

/// Vencord's secondary `Button`, medium: 38 high, `7px 15px`, 16 pixel
/// medium words, 8 pixel corners, a border; raised on a soft shadow.
fn secondary() -> Look {
    Look {
        fill: elements::button_fill(),
        hover: elements::button_fill_hover(),
        words: elements::words(),
        edge: Some((elements::button_line(), elements::button_line_hover())),
        icon: None,
        height: 38.0,
        wide: false,
    }
}

/// A filled button in one colour, lighter on hover.
const fn filled(fill: Hsla, hover: Hsla, words: Hsla) -> Look {
    Look {
        fill: Paint::Solid(fill),
        hover: Paint::Solid(hover),
        words,
        edge: None,
        icon: None,
        height: 38.0,
        wide: false,
    }
}

/// A soft drop shadow under a raised, opaque control of `radius` corners: two
/// dark layers, the second wider and fainter, that deepen and drop a pixel
/// further while the pointer is over the control; with `at_rest` false they
/// show only then. Add it before the face.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn shadow(radius: f32, at_rest: bool) -> [Scratch; 2] {
    let f = ui_fns();
    let layer = |drop: f32, spread: f32, fade: f32| {
        // SAFETY: forwarded.
        unsafe {
            let mut rest = elements::SHADOW;
            rest[3] *= if at_rest { fade } else { 0.0 };
            let mut hovered = elements::SHADOW_HOVER;
            hovered[3] *= fade;
            let mut layer = Div::new(f, &CALLER);
            layer.inset([drop, -spread, -drop, -spread]);
            layer.radius(radius + spread);
            layer.background(rest);
            layer.hover(hovered, -1.0);
            layer.into_any()
        }
    };
    [layer(1.0, 0.0, 1.0), layer(2.0, 1.0, 0.45)]
}

/// The highlight a click leaves on its control, as Vencord's controls flash
/// their active colour: a wash over the face that fades in about 160 ms.
/// Light faces take a dark wash. Add it as the face's last child.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn press_glow(action: &'static Action, radius: f32, dark: bool) -> Scratch {
    let f = ui_fns();
    let strength = actions::pressed(action);
    let wash = if dark {
        [0.0, 0.0, 0.0, 0.14 * strength]
    } else {
        [0.0, 0.0, 1.0, 0.10 * strength]
    };
    // SAFETY: forwarded.
    unsafe {
        let mut glow = Div::new(f, &CALLER);
        glow.cover();
        glow.radius(radius);
        glow.background(wash);
        glow.into_any()
    }
}

/// A drawn button for `action`: a face with its icon and label over the hit
/// area, lighter under the pointer, briefly highlighted on a click.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn button(action: &'static Action, look: Look) -> Option<Scratch> {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        let mut area = action_hit_area(action)?;
        let mut face = Div::row(f, &CALLER);
        face.height(look.height);
        face.center();
        face.gap(8.0);
        face.padding([0.0, 15.0, 0.0, 15.0]);
        face.radius(8.0);
        face.font(look.words, 16.0, 500.0);
        face.line_height(20.0);
        face.paint(look.fill);
        if let Some((edge, _)) = look.edge {
            face.border(edge);
        }
        face.hover_with(look.hover, 0.0, look.edge.map(|(_, hovered)| hovered));
        if let Some(mut glyph) = action.icon.and_then(|i| action_icon(i, 16.0, look.icon)) {
            face.child(&mut glyph);
        }
        face.child(&mut elements::plain(f, action.label));
        face.child(&mut press_glow(action, 8.0, look.words[2] < 0.5));

        // The face in flow sizes the button; the hit area covers it.
        let mut button = if look.wide {
            Div::column(f, &CALLER)
        } else {
            Div::row(f, &CALLER)
        };
        if look.edge.is_some() {
            for mut layer in shadow(8.0, true) {
                button.child(&mut layer);
            }
        }
        button.child(&mut area);
        button.child(&mut face.into_any());
        Some(button.into_any())
    }
}

/// Buttons side by side, each its own width: Vencord's `Flex` of `Button`s.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn buttons(ids: &'static [&'static str]) -> Scratch {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        let mut row = Div::row(f, &CALLER);
        row.gap(12.0);
        for action in ids.iter().filter_map(|id| actions::find(id)) {
            if let Some(mut b) = button(action, secondary()) {
                row.child(&mut b);
            }
        }
        row.into_any()
    }
}

/// A setting that is one button: its title and description, then the
/// button, in the accent as Vencord's MessageLogger "Clear Logs".
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn button_row(action: &'static str, title: &'static str, description: &'static str) -> Scratch {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        let mut column = Div::column(f, &CALLER);
        column.gap(8.0);
        column.child(&mut heading(title));
        column.child(&mut text(description, elements::SMALL, elements::MUTED));
        let look = filled(elements::accent(), elements::accent_hover(), elements::accent_text());
        if let Some(mut b) = actions::find(action).and_then(|a| button(a, look)) {
            let mut row = Div::row(f, &CALLER);
            row.padding([4.0, 0.0, 0.0, 0.0]);
            row.child(&mut b);
            column.child(&mut row.into_any());
        }
        column.into_any()
    }
}

/// A round icon button, as Vencord's plugin cog and info buttons and a
/// popup's X: the icon alone in a muted grey, brightening with a soft disc
/// under the pointer, and the disc flashing on a click.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn icon_button(id: &str, name: &str, size: f32, glyph: f32) -> Option<Scratch> {
    let f = ui_fns();
    let action = actions::find(id)?;
    // SAFETY: forwarded.
    unsafe {
        let mut area = action_hit_area(action)?;
        let mut face = Div::row(f, &CALLER);
        face.cover();
        face.center();
        face.radius(size / 2.0);
        face.font(elements::ICON_MUTED, 15.0, 400.0);
        // A clear disc and ring under the pointer, from nothing at rest.
        face.background([0.0, 0.0, 0.5, 0.0]);
        face.border([0.0, 0.0, 0.5, 0.0]);
        face.hover_with(
            Paint::Solid(elements::icon_disc()),
            0.0,
            Some(elements::icon_ring()),
        );
        face.hover_text(elements::ICON_HOVER);
        face.child(&mut mana_icon(name, glyph)?);
        face.child(&mut press_glow(action, size / 2.0, false));
        // While pressed, a brighter ring fades out over the disc.
        let pressed = actions::pressed(action);
        if pressed > 0.0 {
            let mut ring = Div::new(f, &CALLER);
            ring.cover();
            ring.radius(size / 2.0);
            let mut line = elements::ICON_RING_PRESSED;
            line[3] *= pressed;
            ring.border(line);
            face.child(&mut ring.into_any());
        }

        let mut button = Div::row(f, &CALLER);
        button.size(size, size);
        button.child(&mut area);
        button.child(&mut face.into_any());
        Some(button.into_any())
    }
}

// --- Server list ----------------------------------------------------------------

/// Puts what `extra` builds under the element in `out`, in one column.
///
/// # Safety
/// Phoenix's UI thread, during a render; `out` holds an `AnyElement`.
pub unsafe fn under(out: *mut u8, extra: unsafe fn() -> Option<Scratch>) {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        let Some(mut below) = extra() else {
            return;
        };
        // An `AnyElement` is far smaller than this; the rest is left behind.
        let mut above = Scratch::new();
        core::ptr::copy_nonoverlapping(out, above.ptr(), 0x40);
        let mut column = Div::column(f, &CALLER);
        column.child(&mut above);
        column.child(&mut below);
        column.finish(out);
    }
}

/// ReadAll's button, after Vencord's: "Read All" under the Discord icon.
///
/// # Safety
/// Phoenix's UI thread, during a render.
pub unsafe fn read_all_button() -> Option<Scratch> {
    let f = ui_fns();
    let action = actions::find("rc-read-all")?;
    // SAFETY: forwarded.
    unsafe {
        let mut area = action_hit_area(action)?;
        let mut face = Div::row(f, &CALLER);
        face.cover();
        face.center();
        face.radius(8.0);
        face.font(elements::words(), 12.0, 600.0);
        face.line_height(16.0);
        face.paint(elements::button_fill());
        face.hover_with(elements::button_fill_hover(), 0.0, None);
        face.child(&mut elements::plain(f, action.label));
        face.child(&mut press_glow(action, 8.0, false));

        let mut button = Div::row(f, &CALLER);
        button.size(60.0, 24.0);
        button.child(&mut area);
        button.child(&mut face.into_any());

        let mut line = Div::row(f, &CALLER);
        line.justify_center();
        line.padding([4.0, 0.0, 4.0, 0.0]);
        line.child(&mut button.into_any());
        Some(line.into_any())
    }
}

// --- Quick actions ------------------------------------------------------------

/// `QuickActionCard`: a card with `0.5em` padding and gap, three equal
/// columns (`repeat(3, 1fr)`).
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn quick_actions(ids: &'static [&'static str]) -> Scratch {
    const COLUMNS: usize = 3;
    const GAP: f32 = 8.0;
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        let mut card = Div::column(f, &CALLER);
        card.padding([8.0; 4]);
        card.gap(GAP);
        card.radius(8.0);
        card.background(elements::CARD);
        card.border(elements::LINE);
        for chunk in ids.chunks(COLUMNS) {
            card.child(&mut columns(COLUMNS, GAP, |column| {
                let mut cell = Div::column(f, &CALLER);
                cell.height(40.0);
                if let Some(action) = chunk.get(column).and_then(|id| actions::find(id)) {
                    quick_action(&mut cell, action);
                }
                Some(cell.into_any())
            }));
        }
        card.into_any()
    }
}

/// A row of `count` columns of exactly equal width with `gap` between, as a
/// CSS grid's `1fr` tracks: each cell takes its share of the row and gives
/// back its part of the gaps as padding, so content never widens a column.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn columns(
    count: usize,
    gap: f32,
    mut cell: impl FnMut(usize) -> Option<Scratch>,
) -> Scratch {
    let f = ui_fns();
    let n = count as f32;
    // SAFETY: forwarded.
    unsafe {
        let mut row = Div::row(f, &CALLER);
        for column in 0..count {
            let c = column as f32;
            let left = gap * c / n;
            let right = gap * (n - 1.0 - c) / n;
            let mut slot = Div::column(f, &CALLER);
            slot.share(1.0 / n);
            slot.padding([0.0, right, 0.0, left]);
            if let Some(mut content) = cell(column) {
                slot.child(&mut content);
            }
            row.child(&mut slot.into_any());
        }
        row.into_any()
    }
}

/// `.vc-settings-quickActions-pill`: a 24 pixel icon and the label, `8px 9px`
/// padding, 8 pixel corners, a grey fill with a faint outline; under the
/// pointer lighter, a pixel higher, on a soft shadow.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn quick_action(cell: &mut Div<'_>, action: &'static Action) {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        let Some(mut area) = action_hit_area(action) else {
            return;
        };
        for mut layer in shadow(8.0, false) {
            cell.child(&mut layer);
        }
        cell.child(&mut area);

        let mut pill = Div::row(f, &CALLER);
        pill.cover();
        pill.align_center();
        pill.gap(8.0);
        pill.padding([0.0, 9.0, 0.0, 9.0]);
        pill.radius(8.0);
        pill.font(elements::words(), 16.0, 500.0);
        pill.line_height(20.0);
        pill.background(elements::pill());
        pill.border(elements::pill_line());
        pill.hover_with(
            Paint::Solid(elements::pill_hover()),
            1.0,
            Some(elements::pill_line_hover()),
        );
        // A missing icon costs the icon, not the button.
        if let Some(mut glyph) = action.icon.and_then(|i| action_icon(i, 24.0, None)) {
            pill.child(&mut glyph);
        }
        pill.child(&mut elements::plain(f, action.label));
        pill.child(&mut press_glow(action, 8.0, false));
        cell.child(&mut pill.into_any());
    }
}

// --- Switches -----------------------------------------------------------------

/// `FormSwitch`: title and description at the left, the switch at the right,
/// the whole row clickable as Vencord's `<label>` is.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn switch_row(
    id: &'static str,
    title: &'static str,
    description: Option<&'static str>,
) -> Option<Scratch> {
    let f = ui_fns();
    let state = toggles::state(id)?;
    // SAFETY: forwarded; the handler is one of the static `Rc` boxes.
    unsafe {
        let mut words = Div::column(f, &CALLER);
        words.grow();
        words.justify_center();
        words.gap(8.0);
        words.child(&mut heading(title));
        if let Some(description) = description {
            words.child(&mut text(description, elements::SMALL, elements::MUTED));
        }

        let mut row = Div::row(f, &CALLER);
        row.gap(16.0);
        row.child(&mut toggle_hit_area(id, &state));
        row.child(&mut words.into_any());
        row.child(&mut switch_control(state.position));
        Some(row.into_any())
    }
}

/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn toggle_hit_area(id: &'static str, state: &toggles::State) -> Scratch {
    // SAFETY: the handler is one of the static `Rc` boxes.
    unsafe {
        hit_area(
            id,
            state.handler.cast(),
            core::ptr::from_ref(&toggles::VTABLE).cast(),
        )
    }
}

/// `Switch`: Vencord's 44 by 28 track and 20 pixel knob, 4 pixels in. On: a
/// deep red track, a white knob, a dark tick. Off: dark grey, a light grey
/// knob, a grey cross. Only the track is red. The knob sits on a faint
/// shadow.
///
/// `position` drives everything at once: the knob's travel, the fill and a
/// crossfade between the tick and the cross, which sit on top of each other
/// so neither shifts as the other appears.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn switch_control(position: f32) -> Scratch {
    const WIDTH: f32 = 44.0;
    const HEIGHT: f32 = 28.0;
    const KNOB: f32 = 20.0;
    const INSET: f32 = (HEIGHT - KNOB) / 2.0;
    const TRAVEL: f32 = WIDTH - KNOB - 2.0 * INSET;
    let f = ui_fns();
    let shade = position.clamp(0.0, 1.0);
    let track_fill = elements::mix(elements::track_off(), elements::accent(), shade);
    let mut track_hover = track_fill;
    track_hover[2] = (track_hover[2] + elements::TRACK_HOVER_LIFT).min(1.0);
    let left = INSET + TRAVEL * shade;
    // SAFETY: forwarded.
    unsafe {
        let mut track = Div::new(f, &CALLER);
        track.cover();
        track.radius(HEIGHT / 2.0);
        track.background(track_fill);
        track.hover(track_hover, 0.0);

        let mut under = Div::new(f, &CALLER);
        under.place(left, INSET + 1.0);
        under.size(KNOB, KNOB);
        under.radius(KNOB / 2.0);
        under.background([0.0, 0.0, 0.0, 0.28]);

        let mut knob = Div::new(f, &CALLER);
        knob.place(left, INSET);
        knob.size(KNOB, KNOB);
        knob.radius(KNOB / 2.0);
        knob.background(elements::mix(elements::KNOB_OFF, elements::KNOB_ON, shade));
        knob.child(&mut knob_mark(MarkKind::Cross, 1.0 - shade));
        knob.child(&mut knob_mark(MarkKind::Tick, shade));

        let mut control = Div::column(f, &CALLER);
        control.size(WIDTH, HEIGHT);
        control.child(&mut track.into_any());
        control.child(&mut under.into_any());
        control.child(&mut knob.into_any());
        control.into_any()
    }
}

#[derive(Clone, Copy)]
enum MarkKind {
    Tick,
    Cross,
}

/// A knob's tick or cross at `opacity`, centred over the whole knob.
///
/// Vencord draws both with a 2.25 stroke in its 20 pixel knob: the tick 11.8
/// wide, the cross 9.7. Discord's bold small icons have the same stroke to
/// size ratio: the tick in an 18 pixel box is 11.2 wide on a 2.25 stroke, the
/// cross in a 16 pixel box 10 across on 2. Both are centred in their 24 unit
/// grid. Without them, thin text marks stand in.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn knob_mark(kind: MarkKind, opacity: f32) -> Scratch {
    let f = ui_fns();
    let (name, px, color, fallback) = match kind {
        MarkKind::Tick => ("CheckmarkSmallBold", 18.0, elements::MARK, "\u{2713}"),
        MarkKind::Cross => ("XSmallBold", 16.0, elements::MARK_OFF, "\u{2715}"),
    };
    // SAFETY: forwarded.
    unsafe {
        let mut layer = Div::row(f, &CALLER);
        layer.cover();
        layer.center();
        layer.opacity(opacity.clamp(0.0, 1.0));
        layer.font(color, 11.0, 500.0);
        layer.line_height(18.0);
        match mana_icon(name, px) {
            Some(mut icon) => layer.child(&mut icon),
            None => layer.child(&mut elements::plain(f, fallback)),
        }
        layer.into_any()
    }
}

// --- Plugins --------------------------------------------------------------------

/// The Plugin Management card, or Vencord's restart card in its place.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn plugins_header() -> Option<Scratch> {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        if !toggles::plugins_need_restart() {
            // The first-time hint, gone once a plugin is on.
            if PLUGINS.iter().any(|p| toggles::get(p.enabled)) {
                return None;
            }
            let mut card = Div::column(f, &CALLER);
            card.padding([16.0; 4]);
            card.gap(4.0);
            card.height(128.0);
            card.radius(8.0);
            card.background(elements::CARD);
            card.border(elements::LINE);
            card.child(&mut heading_strong("Plugin Management"));
            for line in [
                "Press the cog wheel or info icon to get more info on a plugin",
                "Plugins with a cog wheel have settings you can modify!",
            ] {
                card.child(&mut text(line, elements::SMALL, elements::DEFAULT));
            }
            return Some(card.into_any());
        }
        let mut card = Div::column(f, &CALLER);
        card.padding([16.0; 4]);
        card.gap(4.0);
        card.radius(8.0);
        card.background(elements::WARNING);
        card.border(elements::WARNING_LINE);
        card.child(&mut heading_strong("Restart required!"));
        card.child(&mut text(
            "Restart now to apply new plugins and their settings",
            elements::SMALL,
            elements::DEFAULT,
        ));
        let mut gap = Div::column(f, &CALLER);
        gap.padding([8.0, 0.0, 0.0, 0.0]);
        if let Some(mut restart) = actions::find("rc-plugins-restart").and_then(|a| {
            button(
                a,
                Look {
                    wide: true,
                    ..filled(elements::AMBER, elements::AMBER_HOVER, elements::DARK_TEXT)
                },
            )
        }) {
            gap.child(&mut restart);
        }
        card.child(&mut gap.into_any());
        Some(card.into_any())
    }
}

/// A field: Vencord's input or select box, its words and an icon at the right.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn field(id: &str, words: &'static str, muted: bool, chevron: bool) -> Option<Scratch> {
    // SAFETY: forwarded.
    unsafe { field_with(id, words, muted, chevron, false) }
}

/// A field, outlined in the accent while it takes typing.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn field_with(
    id: &str,
    words: &'static str,
    muted: bool,
    chevron: bool,
    focused: bool,
) -> Option<Scratch> {
    let f = ui_fns();
    let action = actions::find(id)?;
    // SAFETY: forwarded.
    unsafe {
        let mut area = action_hit_area(action)?;
        let mut label = Div::column(f, &CALLER);
        label.grow();
        label.child(&mut elements::plain(f, words));

        let mut face = Div::row(f, &CALLER);
        face.height(40.0);
        face.align_center();
        face.padding([0.0, 12.0, 0.0, 14.0]);
        face.radius(8.0);
        let color = if muted {
            elements::words_muted()
        } else {
            elements::words()
        };
        face.font(color, 16.0, 400.0);
        face.line_height(20.0);
        face.background(elements::INPUT);
        let edge = if focused {
            elements::accent()
        } else {
            elements::LINE
        };
        face.border(edge);
        face.hover_with(
            Paint::Solid(elements::INPUT_HOVER),
            0.0,
            Some(if focused {
                elements::accent()
            } else {
                elements::card_line_hover()
            }),
        );
        face.child(&mut label.into_any());
        if chevron && let Some(mut icon) = mana_icon("ChevronSmallDown", 20.0) {
            face.child(&mut icon);
        }
        face.child(&mut press_glow(action, 8.0, false));

        let mut field = Div::column(f, &CALLER);
        field.child(&mut area);
        field.child(&mut face.into_any());
        Some(field.into_any())
    }
}

/// The search field and, under it, Show All and Filter by Tags side by side.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn filters() -> Scratch {
    let f = ui_fns();
    let typing = modal::menu() == modal::Menu::Search;
    let query = plugins::query();
    // SAFETY: forwarded.
    unsafe {
        let mut column = Div::column(f, &CALLER);
        column.gap(8.0);
        // The search field: what is typed, with a caret while typing, or the
        // placeholder.
        let (words, muted) = match (query.is_empty(), typing) {
            (true, false) => ("Search for a plugin...", true),
            (_, true) => (caret(query), false),
            (false, false) => (query, false),
        };
        if let Some(mut search) = field_with("rc-plugins-search", words, muted, false, typing) {
            column.child(&mut search);
        }
        let mut row = Div::row(f, &CALLER);
        row.gap(10.0);

        // "Show All": the box and, unfolded, its five options floating under it.
        let mut select = Div::column(f, &CALLER);
        select.grow();
        if let Some(mut dropdown) = field("rc-plugins-filter", plugins::filter_label(), false, true)
        {
            select.child(&mut dropdown);
        }
        if modal::menu() == modal::Menu::Filter {
            let chosen = plugins::filter();
            let options = plugins::FILTERS
                .iter()
                .enumerate()
                .filter_map(|(n, label)| Some((actions::filter_option(n)?, *label, n == chosen)));
            select.child(&mut option_list(options));
        }
        row.child(&mut select.into_any());
        column.child(&mut row.into_any());
        column.into_any()
    }
}

/// `text` with a caret after it, leaked once per text.
fn caret(text: &'static str) -> &'static str {
    use std::sync::Mutex;
    static LAST: Mutex<(&str, &str)> = Mutex::new(("", "|"));
    let Ok(mut last) = LAST.lock() else {
        return "|";
    };
    if last.0 != text {
        *last = (text, Box::leak(format!("{text}|").into_boxed_str()));
    }
    last.1
}

/// A dropped-down list of options, floating just under the box above it and
/// over whatever follows: opaque, outlined, the chosen option marked.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn option_list(
    options: impl Iterator<Item = (&'static Action, &'static str, bool)>,
) -> Scratch {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        let mut list = Div::column(f, &CALLER);
        list.drop_below(44.0);
        list.padding([4.0; 4]);
        list.gap(2.0);
        list.radius(8.0);
        list.background(elements::MENU);
        list.border(elements::MENU_LINE);
        for (action, label, chosen) in options {
            let Some(mut area) = action_hit_area(action) else {
                continue;
            };
            let mut face = Div::row(f, &CALLER);
            face.height(36.0);
            face.align_center();
            face.padding([0.0, 10.0, 0.0, 10.0]);
            face.radius(6.0);
            face.font(elements::words(), 15.0, 400.0);
            face.line_height(20.0);
            face.background(if chosen {
                elements::pill()
            } else {
                [0.0, 0.0, 0.6, 0.0]
            });
            face.hover(elements::pill_hover(), 0.0);
            face.child(&mut elements::plain(f, label));
            let mut item = Div::column(f, &CALLER);
            item.child(&mut area);
            item.child(&mut face.into_any());
            list.child(&mut item.into_any());
        }
        list.into_any()
    }
}

/// The plugins that pass the filter in Vencord's grid: two equal columns
/// across the full width with 16 pixels between, the last row's empty cell
/// kept so a lone card stays half wide.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn plugin_grid() -> Scratch {
    const COLUMNS: usize = 2;
    const GAP: f32 = 16.0;
    let f = ui_fns();
    let shown: Vec<(usize, &Plugin)> = PLUGINS
        .iter()
        .copied()
        .enumerate()
        .filter(|(_, p)| plugins::shown(p, toggles::get(p.enabled)))
        .collect();
    // SAFETY: forwarded.
    unsafe {
        let mut grid = Div::column(f, &CALLER);
        grid.gap(GAP);
        if shown.is_empty() {
            grid.child(&mut text(
                "No plugins meet the search criteria.",
                elements::BODY,
                elements::MUTED,
            ));
        }
        for chunk in shown.chunks(COLUMNS) {
            grid.child(&mut columns(COLUMNS, GAP, |column| {
                let &(n, plugin) = chunk.get(column)?;
                plugin_card(n, plugin)
            }));
        }
        grid.into_any()
    }
}

/// `AddonCard`: 12 pixel padding, the name, the cog (settings) or info icon
/// and the switch on one line, then two lines of description; under the
/// pointer it rises a pixel onto a soft shadow, its edge a little brighter.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn plugin_card(n: usize, plugin: &'static Plugin) -> Option<Scratch> {
    let f = ui_fns();
    let state = toggles::state(plugin.enabled)?;
    let info = if plugin.settings.is_empty() {
        "CircleInformation"
    } else {
        "Settings"
    };
    // SAFETY: forwarded.
    unsafe {
        let mut name = Div::column(f, &CALLER);
        name.grow();
        name.clip();
        name.child(&mut styled(plugin.name, elements::words(), 16.0, 700.0, 20.0));

        let mut toggle = Div::row(f, &CALLER);
        toggle.child(&mut toggle_hit_area(plugin.enabled, &state));
        toggle.child(&mut switch_control(state.position));

        // `.vc-addon-header`: `gap: 8px`, the info button's own 8 pixel margin
        // before the switch.
        let mut header = Div::row(f, &CALLER);
        header.align_center();
        header.gap(8.0);
        header.child(&mut name.into_any());
        if let Some(mut cog) = icon_button(format_id(n), info, 32.0, 24.0) {
            let mut spaced = Div::row(f, &CALLER);
            spaced.padding([0.0, 4.0, 0.0, 0.0]);
            spaced.child(&mut cog);
            header.child(&mut spaced.into_any());
        }
        header.child(&mut toggle.into_any());

        let mut note = Div::column(f, &CALLER);
        note.height(36.0);
        note.clip();
        note.child(&mut styled(
            plugin.short(),
            elements::NOTE,
            14.0,
            400.0,
            18.0,
        ));

        let mut card = Div::column(f, &CALLER);
        card.gap(8.0);
        card.padding([12.0; 4]);
        card.radius(8.0);
        card.background(elements::card());
        card.border(elements::card_line());
        card.hover_with(
            Paint::Solid(elements::card_hover()),
            1.0,
            Some(elements::card_line_hover()),
        );
        card.child(&mut header.into_any());
        // Who made it on its own line, so a long list never squeezes the name.
        card.child(&mut authors(plugin.authors, 20.0, 12.0, 300.0));
        card.child(&mut note.into_any());

        let mut raised = Div::column(f, &CALLER);
        for mut layer in shadow(8.0, false) {
            raised.child(&mut layer);
        }
        raised.child(&mut card.into_any());
        Some(raised.into_any())
    }
}

/// Cards two a row, 16 pixels apart, as the plugin grid lays them out.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn columns_grid<F: FnOnce() -> Option<Scratch>>(cards: impl Iterator<Item = F>) -> Scratch {
    const COLUMNS: usize = 2;
    const GAP: f32 = 16.0;
    let f = ui_fns();
    let mut cards: Vec<Option<F>> = cards.map(Some).collect();
    // SAFETY: forwarded.
    unsafe {
        let mut grid = Div::column(f, &CALLER);
        grid.gap(GAP);
        for chunk in cards.chunks_mut(COLUMNS) {
            grid.child(&mut columns(COLUMNS, GAP, |column| {
                chunk.get_mut(column)?.take()?()
            }));
        }
        grid.into_any()
    }
}

/// Who made an add-on, as Vencord shows them: their pictures side by side,
/// then their names, `size` and `words` pixels. When pictures and names do
/// not fit in `room` pixels side by side, the names go under the pictures.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn authors(
    who: &'static [crate::pages::Author],
    size: f32,
    words: f32,
    room: f32,
) -> Scratch {
    let f = ui_fns();
    let names: &'static str = {
        use std::collections::HashMap;
        use std::sync::Mutex;
        static JOINED: Mutex<Option<HashMap<usize, &'static str>>> = Mutex::new(None);
        let key = who.as_ptr() as usize;
        let mut cache = JOINED.lock().unwrap_or_else(|e| e.into_inner());
        cache
            .get_or_insert_with(HashMap::new)
            .entry(key)
            .or_insert_with(|| {
                let joined: Vec<&str> = who.iter().map(|a| a.name).collect();
                Box::leak(joined.join(", ").into_boxed_str())
            })
    };
    // SAFETY: forwarded.
    unsafe {
        let mut pictures = Div::row(f, &CALLER);
        pictures.align_center();
        pictures.gap(2.0);
        for a in who {
            let mut frame = Div::row(f, &CALLER);
            frame.size(size, size);
            frame.center();
            if a.id == 0 {
                // No known Discord id, so no picture: their first letter on
                // a grey circle instead.
                frame.radius(size / 2.0);
                frame.background(elements::BUTTON_EDGE);
                frame.child(&mut styled(
                    &a.name[..1],
                    elements::words(),
                    size * 0.55,
                    700.0,
                    size,
                ));
            } else {
                frame.child(&mut elements::avatar(
                    f,
                    a.avatar,
                    elements::avatar_size(size),
                ));
            }
            pictures.child(&mut frame.into_any());
        }
        // Phoenix's text does not wrap inside a row, so a long list of names
        // gets a line of its own. Names average about 0.55 em a character.
        let wide = who.len() as f32 * (size + 2.0)
            + 6.0
            + names.chars().count() as f32 * words * 0.55;
        let mut row = if wide > room {
            let mut column = Div::column(f, &CALLER);
            column.gap(4.0);
            column
        } else {
            let mut row = Div::row(f, &CALLER);
            row.align_center();
            row.gap(6.0);
            row
        };
        row.child(&mut pictures.into_any());
        if !names.is_empty() {
            row.child(&mut styled(
                names,
                elements::words_muted(),
                words,
                500.0,
                words + 4.0,
            ));
        }
        row.into_any()
    }
}

/// Vencord's `ThemeCard`: the name, who made it and its switch on one line,
/// then the description; outlined like the plugin cards.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn theme_card(card: &'static crate::pages::ThemeCard) -> Option<Scratch> {
    let f = ui_fns();
    let state = toggles::state(card.id)?;
    // SAFETY: forwarded.
    unsafe {
        let mut name = Div::column(f, &CALLER);
        name.grow();
        name.clip();
        name.child(&mut styled(card.name, elements::words(), 16.0, 700.0, 20.0));

        let mut toggle = Div::row(f, &CALLER);
        toggle.child(&mut toggle_hit_area(card.id, &state));
        toggle.child(&mut switch_control(state.position));

        let mut header = Div::row(f, &CALLER);
        header.align_center();
        header.gap(8.0);
        header.child(&mut name.into_any());
        header.child(&mut authors(card.authors, 20.0, 12.0, 300.0));
        header.child(&mut toggle.into_any());

        let mut note = Div::column(f, &CALLER);
        note.height(36.0);
        note.clip();
        note.child(&mut styled(
            card.description,
            elements::NOTE,
            14.0,
            400.0,
            18.0,
        ));

        let mut face = Div::column(f, &CALLER);
        face.gap(8.0);
        face.padding([12.0; 4]);
        face.radius(8.0);
        face.background(elements::card());
        face.border(elements::card_line());
        face.hover_with(
            Paint::Solid(elements::card_hover()),
            1.0,
            Some(elements::card_line_hover()),
        );
        face.child(&mut header.into_any());
        face.child(&mut note.into_any());

        let mut raised = Div::column(f, &CALLER);
        for mut layer in shadow(8.0, false) {
            raised.child(&mut layer);
        }
        raised.child(&mut face.into_any());
        Some(raised.into_any())
    }
}

/// Whether any theme card's switch is on.
fn any_theme_on() -> bool {
    crate::pages::theme_cards()
        .iter()
        .any(|c| toggles::get(c.id))
}

/// The id of plugin `n`'s settings button.
fn format_id(n: usize) -> &'static str {
    match n {
        0 => "rc-plugin-0",
        1 => "rc-plugin-1",
        2 => "rc-plugin-2",
        3 => "rc-plugin-3",
        _ => "",
    }
}

// --- Popups -----------------------------------------------------------------------

/// How far past the page's box a popup's scrim reaches.
const REACH: f32 = 4000.0;
/// A popup's panel takes its own clicks over up to 40 bands of 24 pixels.
const PANEL_ROWS: usize = 40;
/// The panel's gap under the page's top.
const POPUP_TOP: f32 = 24.0;
/// How large the panel starts, about its centre.
const POPUP_FROM: f32 = 0.96;

/// The popup over the whole page: the window dimmed behind it (a click
/// there closes it) and a centred panel. It fades in while its card grows
/// from 96% about its centre; its contents never move, so a click as it
/// opens lands where it is aimed. Closed, it fades out.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn popup() -> Option<Scratch> {
    let f = ui_fns();
    let (open, t, live) = modal::shown()?;
    // SAFETY: forwarded.
    unsafe {
        // The card behind the contents: inset by the scale still to come, as
        // a fraction of the panel each way, so it grows about its centre.
        let inset = (1.0 - (POPUP_FROM + (1.0 - POPUP_FROM) * t)) / 2.0;
        let mut card = Div::new(f, &CALLER);
        card.inset_fraction([inset; 4]);
        card.radius(14.0);
        card.background(elements::panel());
        card.border(elements::panel_line());

        let mut contents = Div::column(f, &CALLER);
        contents.padding([22.0, 24.0, 24.0, 24.0]);
        contents.gap(6.0);
        match open {
            Modal::Restart => restart_popup(&mut contents),
            Modal::Plugin(n) => plugin_popup(&mut contents, PLUGINS.get(n)?),
            Modal::NotificationLog => log_popup(&mut contents),
            Modal::NotifySettings => notify_settings_popup(&mut contents),
        }

        let mut panel = Div::column(f, &CALLER);
        // 25% wider than Vencord's 440 pixel modal.
        panel.width(550.0);
        panel.opacity(t);
        panel.child(&mut card.into_any());
        if live
            && let Some(mut catch) =
                actions::find("rc-popup-panel").and_then(|a| catch_bands(a, PANEL_ROWS))
        {
            panel.child(&mut catch);
        }
        panel.child(&mut contents.into_any());

        // The page keeps its size: the scrim is out of flow and reaches far
        // past the page's own box, so everything behind dims (the window's
        // edges clip it) rather than only the column of blocks.
        let mut scrim = Div::column(f, &CALLER);
        scrim.inset([-REACH, -REACH, -REACH, -REACH]);
        let mut dim = elements::SCRIM;
        dim[3] *= t;
        scrim.background(dim);
        // A click on the dimmed page closes the popup: `modal`'s mouse hook
        // sees every click, and this one reached none of the panel's.

        // From the page's top, not its centre: the page's box is only as
        // tall as its contents, and a tall panel centred in a short page
        // reached up under Discord's title bar.
        let mut layer = Div::column(f, &CALLER);
        layer.cover();
        layer.align_center();
        layer.padding([POPUP_TOP, 0.0, 0.0, 0.0]);
        layer.child(&mut scrim.into_any());
        layer.child(&mut panel.into_any());
        Some(layer.into_any())
    }
}

/// A popup's title with its X at the right.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn popup_title(panel: &mut Div<'_>, title: &'static str, close: &str) {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        let mut words = Div::column(f, &CALLER);
        words.grow();
        words.child(&mut styled(title, elements::words(), 20.0, 700.0, 26.0));
        let mut row = Div::row(f, &CALLER);
        row.align_center();
        row.child(&mut words.into_any());
        if let Some(mut x) = icon_button(close, "XLarge", 32.0, 20.0) {
            row.child(&mut x);
        }
        panel.child(&mut row.into_any());
    }
}

/// Vencord's "Restart Required": a line, then Later! and Restart now.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn restart_popup(panel: &mut Div<'_>) {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        popup_title(panel, "Restart Required", "rc-restart-close");
        panel.child(&mut styled(
            "A restart is required to apply this change",
            elements::words_muted(),
            16.0,
            400.0,
            22.0,
        ));
        let mut row = Div::row(f, &CALLER);
        row.gap(8.0);
        row.padding([18.0, 0.0, 0.0, 0.0]);
        for (id, look) in [
            (
                "rc-restart-later",
                Look {
                    wide: true,
                    height: 44.0,
                    ..secondary()
                },
            ),
            (
                "rc-restart-now",
                Look {
                    height: 44.0,
                    wide: true,
                    ..filled(
                        elements::accent(),
                        elements::accent_hover(),
                        elements::accent_text(),
                    )
                },
            ),
        ] {
            let mut half = Div::column(f, &CALLER);
            half.share(0.5);
            if let Some(mut b) = actions::find(id).and_then(|a| button(a, look)) {
                half.child(&mut b);
            }
            row.child(&mut half.into_any());
        }
        panel.child(&mut row.into_any());
    }
}

/// Vencord's `PluginModal`: the name and X, the description, then each
/// setting: a choice as a select whose options unfold under it, a switch as a
/// `FormSwitch`.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn plugin_popup(panel: &mut Div<'_>, plugin: &'static Plugin) {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        popup_title(panel, plugin.name, "rc-popup-close");
        panel.child(&mut styled(
            plugin.description,
            elements::words_muted(),
            14.0,
            400.0,
            18.0,
        ));
        // Vencord's plugin modal: "Authors", then each with their picture.
        if !plugin.authors.is_empty() {
            let mut made = Div::column(f, &CALLER);
            made.padding([16.0, 0.0, 0.0, 0.0]);
            made.gap(8.0);
            made.child(&mut styled("Authors", elements::words(), 16.0, 600.0, 20.0));
            made.child(&mut authors(plugin.authors, 24.0, 14.0, 500.0));
            panel.child(&mut made.into_any());
        }
        let mut settings = Div::column(f, &CALLER);
        settings.padding([18.0, 0.0, 0.0, 0.0]);
        settings.gap(18.0);
        // Built backwards and laid out bottom to top, so each setting paints
        // over those below it and an unfolded choice floats over the rest.
        settings.reverse();
        let mut items = Vec::new();
        for setting in plugin.settings {
            let item = match setting {
                Setting::Choice {
                    key,
                    title,
                    description,
                    options,
                } => choice(key, title, description, options),
                Setting::Switch {
                    key,
                    title,
                    description,
                } => switch_row(key, title, Some(description)),
                Setting::Button {
                    action,
                    title,
                    description,
                } => Some(button_row(action, title, description)),
            };
            items.extend(item);
        }
        for item in items.iter_mut().rev() {
            settings.child(item);
        }
        settings.child(&mut heading("Settings"));
        panel.child(&mut settings.into_any());
    }
}

/// The share of the track the moving bar takes, and how long one sweep is.
const BAR: f32 = 0.32;
const SWEEP_MS: u64 = 1300;

/// What the updater is doing or found: the words, and while it works an
/// accent bar sweeping along a track; once an update is in, Restart Discord.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn update_status() -> Option<Scratch> {
    use crate::updater::Status;
    let f = ui_fns();
    let (line, colour, busy, restart) = match crate::updater::status() {
        Status::Idle => ("", elements::words_muted(), false, false),
        Status::Busy(w) => (w, elements::words(), true, false),
        Status::Done(w) => (w, elements::words_muted(), false, false),
        Status::Restart(w) => (w, elements::words(), false, true),
        Status::Failed(w) => (w, elements::accent(), false, false),
    };
    // SAFETY: forwarded.
    unsafe {
        let mut column = Div::column(f, &CALLER);
        column.gap(10.0);
        if !line.is_empty() {
            column.child(&mut styled(line, colour, 14.0, 500.0, 18.0));
        }
        if busy {
            // Keep the bar moving while there is work.
            crate::anim::run(200);
            let t = (crate::anim::now() % SWEEP_MS) as f32 / SWEEP_MS as f32;
            let left = -BAR + t * (1.0 + BAR);
            let mut bar = Div::new(f, &CALLER);
            bar.inset_fraction([0.0, (1.0 - left - BAR).max(0.0), 0.0, left.max(0.0)]);
            bar.radius(3.0);
            bar.background(elements::accent());
            let mut track = Div::new(f, &CALLER);
            track.height(6.0);
            track.radius(3.0);
            track.clip();
            track.background(elements::LINE);
            track.child(&mut bar.into_any());
            column.child(&mut track.into_any());
        }
        if restart {
            column.child(&mut buttons(&["rc-update-restart"]));
        }
        // What's new in the newest release, from its GitHub notes.
        if let Some((version, lines)) = crate::updater::notes()
            && !lines.is_empty()
        {
            let mut notes = Div::column(f, &CALLER);
            notes.gap(6.0);
            notes.padding([14.0, 16.0, 14.0, 16.0]);
            notes.radius(8.0);
            notes.background(elements::card());
            notes.border(elements::card_line());
            notes.child(&mut styled(
                whats_new(version),
                elements::words(),
                16.0,
                700.0,
                22.0,
            ));
            for line in lines {
                notes.child(&mut styled(line, elements::words_muted(), 14.0, 400.0, 19.0));
            }
            column.child(&mut notes.into_any());
        }
        Some(column.into_any())
    }
}

/// "What's new in Rustcord <version>", made once per version.
fn whats_new(version: &'static str) -> &'static str {
    use std::sync::Mutex;
    static MADE: Mutex<Option<(&'static str, &'static str)>> = Mutex::new(None);
    let mut made = MADE.lock().unwrap_or_else(|e| e.into_inner());
    match *made {
        Some((v, title)) if v == version => title,
        _ => {
            let title: &'static str =
                Box::leak(format!("What's new in Rustcord {version}").into_boxed_str());
            *made = Some((version, title));
            title
        }
    }
}

/// How many notifications the log popup lists.
const LOG_SHOWN: usize = 6;

/// The Notification Log: the newest notifications, each with its title,
/// words and when, then Clear Log.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn log_popup(panel: &mut Div<'_>) {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        popup_title(panel, "Notification Log", "rc-popup-close");
        let entries = crate::notify::entries();
        let mut list = Div::column(f, &CALLER);
        list.padding([10.0, 0.0, 6.0, 0.0]);
        list.gap(12.0);
        if entries.is_empty() {
            list.child(&mut styled(
                "No notifications yet.",
                elements::words_muted(),
                14.0,
                400.0,
                18.0,
            ));
        }
        for entry in entries.iter().take(LOG_SHOWN) {
            let mut item = Div::column(f, &CALLER);
            item.gap(2.0);
            let mut top = Div::row(f, &CALLER);
            top.align_center();
            let mut title = Div::column(f, &CALLER);
            title.grow();
            title.child(&mut styled(entry.title, elements::words(), 15.0, 600.0, 20.0));
            top.child(&mut title.into_any());
            top.child(&mut styled(entry.when, elements::NOTE, 12.0, 400.0, 16.0));
            item.child(&mut top.into_any());
            if !entry.body.is_empty() {
                item.child(&mut styled(
                    entry.body,
                    elements::words_muted(),
                    14.0,
                    400.0,
                    18.0,
                ));
            }
            list.child(&mut item.into_any());
        }
        panel.child(&mut list.into_any());
        if !entries.is_empty() {
            panel.child(&mut buttons(&["rc-log-clear"]));
        }
    }
}

/// Notification Settings: whether Rustcord's notifications show, and
/// whether they are kept in the log.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn notify_settings_popup(panel: &mut Div<'_>) {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        popup_title(panel, "Notification Settings", "rc-popup-close");
        let mut settings = Div::column(f, &CALLER);
        settings.padding([12.0, 0.0, 0.0, 0.0]);
        settings.gap(18.0);
        for (key, title, description) in &toggles::NOTIFY_SWITCHES {
            if let Some(mut row) = switch_row(key, title, Some(description)) {
                settings.child(&mut row);
            }
        }
        panel.child(&mut settings.into_any());
    }
}

/// A select: title, description, the box with the chosen option, and while
/// unfolded the two options under it, the chosen one marked.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn choice(
    key: &'static str,
    title: &'static str,
    description: &'static str,
    options: &'static [&'static str; 2],
) -> Option<Scratch> {
    let f = ui_fns();
    let chosen = toggles::get(key);
    // SAFETY: forwarded.
    unsafe {
        let mut column = Div::column(f, &CALLER);
        column.gap(8.0);
        column.child(&mut heading(title));
        column.child(&mut text(description, elements::SMALL, elements::MUTED));
        // The box, and while unfolded its options floating just under it,
        // over whatever follows, so the popup keeps its size.
        let mut select = Div::column(f, &CALLER);
        select.child(&mut field(
            "rc-popup-unfold",
            options[usize::from(chosen)],
            false,
            true,
        )?);
        if modal::choosing() {
            let options = [false, true]
                .into_iter()
                .zip(options)
                .filter_map(|(option, label)| {
                    Some((actions::choose(key, option)?, *label, option == chosen))
                });
            select.child(&mut option_list(options));
        }
        column.child(&mut select.into_any());
        Some(column.into_any())
    }
}

// --- Banner -------------------------------------------------------------------

/// `SpecialCard` "Support the Project": `1em 1.5em` padding, words and Donate
/// at the left, the picture at the right in a full circle, and a few big,
/// soft shapes a shade lighter than the dark red behind both.
///
/// # Safety
/// Phoenix's UI thread, during a render.
unsafe fn banner() -> Scratch {
    let f = ui_fns();
    // SAFETY: forwarded.
    unsafe {
        let mut banner = Div::row(f, &CALLER);
        banner.padding([16.0, 24.0, 16.0, 24.0]);
        banner.gap(16.0);
        banner.radius(8.0);
        banner.align_center();
        banner.clip();
        banner.background(elements::banner());

        for shape in shapes() {
            banner.child(&mut shape.element());
        }

        let mut words = Div::column(f, &CALLER);
        words.grow();
        words.child(&mut styled(
            "Support the Project",
            elements::BANNER_TEXT,
            16.0,
            500.0,
            20.0,
        ));
        let mut description = Div::column(f, &CALLER);
        description.padding([12.0, 0.0, 16.0, 0.0]);
        description.child(&mut styled(
            "Please consider supporting the development of Rustcord by donating!",
            elements::BANNER_TEXT,
            16.0,
            400.0,
            20.0,
        ));
        words.child(&mut description.into_any());
        // A row, so the button keeps its own width.
        let mut actions = Div::row(f, &CALLER);
        if let Some(mut donate) = actions::find("rc-donate").and_then(|a| {
            button(
                a,
                Look {
                    fill: elements::DONATE,
                    hover: elements::DONATE_HOVER,
                    words: elements::DONATE_TEXT,
                    edge: None,
                    icon: Some(elements::HEART),
                    height: 38.0,
                    wide: false,
                },
            )
        }) {
            actions.child(&mut donate);
        }
        words.child(&mut actions.into_any());
        banner.child(&mut words.into_any());

        // Vencord's 100 pixel disc, as the picture itself: no white ring.
        let mut picture = Div::row(f, &CALLER);
        picture.size(96.0, 96.0);
        picture.center();
        picture.child(&mut elements::avatar(f, PICTURE, elements::AVATAR_96));
        banner.child(&mut picture.into_any());

        banner.into_any()
    }
}

/// One shape behind the banner's words.
struct Shape {
    left: f32,
    top: f32,
    width: f32,
    height: f32,
    radius: f32,
}

impl Shape {
    /// # Safety
    /// Phoenix's UI thread, during a render.
    unsafe fn element(&self) -> Scratch {
        let f = ui_fns();
        // SAFETY: forwarded.
        unsafe {
            let mut shape = Div::new(f, &CALLER);
            shape.place(self.left, self.top);
            shape.size(self.width, self.height);
            shape.radius(self.radius);
            shape.background(elements::banner_shape());
            shape.into_any()
        }
    }
}

/// The banner's shapes, laid out once per run: three or four big, soft forms
/// (a long pill, a rounded slab, a huge disc, a leaning capsule) mostly
/// hanging off the edges, all in the one slightly lighter red, so they read
/// as a faint pattern rather than pictures.
fn shapes() -> &'static [Shape] {
    static SHAPES: OnceLock<Vec<Shape>> = OnceLock::new();
    SHAPES.get_or_init(|| {
        let seed = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map_or(0x5275_7374, |d| d.as_nanos() as u64)
            ^ u64::from(std::process::id()).rotate_left(32);
        let mut rng = Rng(seed | 1);
        // The banner is about 680 by 140 pixels.
        let mut shapes = vec![
            // A huge disc rising from the bottom right, behind the picture.
            {
                let d = rng.range(220.0, 280.0);
                Shape {
                    left: rng.range(430.0, 520.0),
                    top: rng.range(40.0, 80.0),
                    width: d,
                    height: d,
                    radius: d / 2.0,
                }
            },
            // A long pill across the top, running off one side.
            {
                let w = rng.range(260.0, 360.0);
                let h = rng.range(46.0, 60.0);
                Shape {
                    left: rng.range(-120.0, 260.0),
                    top: rng.range(-34.0, -18.0),
                    width: w,
                    height: h,
                    radius: h / 2.0,
                }
            },
            // A rounded slab low on the left.
            {
                let w = rng.range(170.0, 230.0);
                let h = rng.range(90.0, 120.0);
                Shape {
                    left: rng.range(-90.0, -40.0),
                    top: rng.range(80.0, 110.0),
                    width: w,
                    height: h,
                    radius: 28.0,
                }
            },
        ];
        // Sometimes a fourth: a smaller disc in the middle.
        if rng.next() < 0.6 {
            let d = rng.range(90.0, 130.0);
            shapes.push(Shape {
                left: rng.range(240.0, 380.0),
                top: rng.range(70.0, 100.0),
                width: d,
                height: d,
                radius: d / 2.0,
            });
        }
        shapes
    })
}

/// xorshift64*: enough to vary the shapes.
struct Rng(u64);

impl Rng {
    fn next(&mut self) -> f32 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        let bits = self.0.wrapping_mul(0x2545_F491_4F6C_DD1D) >> 40;
        bits as f32 / (1u64 << 24) as f32
    }

    fn range(&mut self, low: f32, high: f32) -> f32 {
        low + (high - low) * self.next()
    }
}
