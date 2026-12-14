//! Runs every locator and fills an [`Anchors`] cache entry.

use rustcord_shared::anchors::{Anchors, Dms, Gpui, Guard, Settings, Window};

use crate::index::Index;
use crate::locate::{controls, dms, gpui, icons, settings, ui, window};

/// The first gated settings page on every build seen.
const FIRST_GATED: u8 = 9;

/// The built-in icons Rustcord's sidebar rows use until custom SVGs load:
/// the closest matches to Vencord's settings icons.
pub const ICONS: [&str; 26] = [
    "Settings",
    "PuzzlePiece",
    "PaintbrushThick",
    "Download",
    "Refresh",
    // The pages' buttons.
    "ListBullets",
    "Folder",
    "LinkExternalMedium",
    "HeartOutline",
    // Plugins: cards, rows, filters and popups.
    "CircleInformation",
    "ChevronSmallRight",
    "ChevronSmallDown",
    "MagnifyingGlass",
    "XLarge",
    "Warning",
    "Pin",
    // A switch knob's tick and cross: the bold kinds have the stroke to
    // size ratio of Vencord's own paths.
    "CheckmarkSmallBold",
    "XSmallBold",
    // Quick actions and Donate: the nearest to Vencord's own icons, which are
    // Discord's (a scroll, a single round arrow, a filled heart).
    "Transcript",
    "TranscriptOutline",
    "Paper",
    "Book",
    "Retry",
    "Heart",
    // MessageLogger's "Toggle Deleted Highlight".
    "Eye",
    "EyeSlash",
];

/// Resolves every anchor in `ix`. Misses are recorded, not fatal.
#[must_use]
pub fn resolve(ix: &Index, build: &str, exe_size: u64, exe_modified: u64) -> Anchors {
    let mut misses = Vec::new();
    let mut s = Settings::default();
    let mut miss = |name: &str, e: crate::Error| misses.push((name.to_owned(), e.to_string()));

    match settings::page_names(ix) {
        Ok(p) => {
            s.page_names = Some(p.func.start);
            s.literal_text = Some(p.literal_text);
        }
        Err(e) => miss("settings.page_names", e),
    }
    let guards = match settings::visibility_guards(ix, FIRST_GATED) {
        Ok(g) if g.iter().all(|x| x.span == g[0].span) => {
            s.host_page = Some(g[0].last_gated());
            s.guards = g
                .iter()
                .map(|g| Guard {
                    cmp: g.cmp,
                    len: g.cmp_len,
                    span: g.span,
                })
                .collect();
            g
        }
        Ok(_) => {
            miss(
                "settings.visibility_guards",
                crate::Error::Ambiguous {
                    what: "visibility guard spans disagree",
                    count: 2,
                },
            );
            Vec::new()
        }
        Err(e) => {
            miss("settings.visibility_guards", e);
            Vec::new()
        }
    };
    match settings::settings_layer(ix) {
        Ok(f) => s.layer = Some(f.start),
        Err(e) => miss("settings.layer", e),
    }
    let sidebar = match settings::sidebar_render(ix, &guards) {
        Ok(f) => {
            s.sidebar = Some(f.start);
            Some(f)
        }
        Err(e) => {
            miss("settings.sidebar_render", e);
            None
        }
    };
    let section = match settings::section(ix) {
        Ok(sec) => {
            s.section = Some(sec.func.start);
            s.page_offset = Some(sec.page_offset);
            Some(sec)
        }
        Err(e) => {
            miss("settings.section", e);
            None
        }
    };
    if let Some(sidebar) = sidebar {
        let group = match settings::sidebar_group(ix, sidebar) {
            Ok(g) => {
                s.heading = Some(g.heading);
                s.filter = Some(g.filter);
                s.after_descriptor = Some(g.after);
                s.category_kind = u32::try_from(g.kind).ok();
                Some(g)
            }
            Err(e) => {
                miss("settings.sidebar_group", e);
                None
            }
        };
        if let Some(section) = &section {
            match settings::sidebar_rows(ix, sidebar, section) {
                Ok(r) => {
                    s.row = Some(r.row);
                    s.push = Some(r.push);
                    s.entry_size = Some(r.entry_size);
                    s.click_vtable = Some(r.click_vtable);
                    s.click_offset = Some(r.click_offset);
                    s.logout_icon = Some(u32::from(r.logout_icon));
                    s.selected = Some(r.selected);
                    if let Some(g) = &group {
                        match settings::separator_tag(ix, sidebar, &r, g) {
                            Ok(t) => s.separator_tag = Some(t),
                            Err(e) => miss("settings.separator_tag", e),
                        }
                    }
                }
                Err(e) => miss("settings.sidebar_rows", e),
            }
        }
    }
    if let Some(section) = &section {
        match settings::page_select(ix, section) {
            Ok(p) => {
                s.setter = Some(p.setter);
                s.select = Some(p.select);
                s.changed = Some(p.changed);
            }
            Err(e) => miss("settings.page_select", e),
        }
    }

    let mut g = Gpui::default();
    if let Some(section) = &section {
        match gpui::gpui(ix, section.func) {
            Ok(b) => {
                g.div_new = Some(b.div_new);
                g.div_flex = Some(b.div_flex);
                g.div_flex_col = Some(b.div_flex_col);
                g.div_child = Some(b.div_child);
                g.div_into_any = Some(b.div_into_any);
                g.str_into_any = Some(b.str_into_any);
                g.div_size = Some(b.div_size);
            }
            Err(e) => miss("gpui", e),
        }
    }

    if let Some(section) = &section {
        match controls::switch(ix, section.func) {
            Ok(s) => {
                g.switch_new = Some(s.new);
                g.switch_label = Some(s.label);
                g.switch_description = Some(s.description);
                g.switch_row = Some(s.row);
                g.switch_handler = Some(s.handler);
            }
            Err(e) => miss("controls.switch", e),
        }
    }

    if let (Some(flex), Some(flex_col)) = (g.div_flex, g.div_flex_col) {
        match ui::ui(ix, flex, flex_col) {
            Ok(u) => {
                g.button_new = Some(u.button_new);
                g.button_into_any = Some(u.button_into_any);
                g.button_size = Some(u.button_size);
                g.button_icon = Some(u.button_icon);
                g.button_variant = Some(u.button_variant);
                g.button_click = Some(u.button_click);
                g.text_new = Some(u.text_new);
                g.text_into_any = Some(u.text_into_any);
                g.text_size = Some(u.text_size);
                g.text_color = Some(u.text_color);
                g.style_box = Some(u.style_box);
            }
            Err(e) => miss("ui", e),
        }
    }

    if let (Some(new), Some(style_box)) = (g.div_new, g.style_box) {
        match ui::styles(ix, new, style_box) {
            Ok(s) => {
                g.alloc = Some(s.alloc);
                g.style_size = Some(s.style_size);
                g.hover_style = Some(s.hover_style);
            }
            Err(e) => miss("ui.styles", e),
        }
    }

    match ui::pictures(ix) {
        Ok(p) => {
            g.avatar_new = Some(p.avatar_new);
            g.avatar_into_any = Some(p.avatar_into_any);
            g.avatar_size = Some(p.avatar_size);
            g.avatar_shape = Some(p.avatar_shape);
            g.avatar_media = Some(p.avatar_media);
            g.avatar_set_media = Some(p.avatar_set_media);
            g.icon_into_any = Some(p.icon_into_any);
            g.icon_paint = Some(p.icon_paint);
        }
        Err(e) => miss("ui.pictures", e),
    }
    match ui::tokens(ix) {
        Ok((start, len)) => {
            g.tokens = Some(start);
            g.tokens_len = Some(len);
        }
        Err(e) => miss("ui.tokens", e),
    }
    match ui::palette(ix) {
        Ok((start, len)) => {
            g.palette = Some(start);
            g.palette_len = Some(len);
        }
        Err(e) => miss("ui.palette", e),
    }

    let mut w = Window::default();
    match window::window_proc(ix) {
        Ok(p) => {
            w.wndproc = Some(p.wndproc);
            w.validation = Some(p.validation);
        }
        Err(e) => miss("window", e),
    }
    match window::clear_white(ix) {
        Ok(at) => w.clear_white = Some(at),
        Err(e) => miss("window.clear_white", e),
    }

    let dm: Dms;
    {
        let found = dms::dms(ix);
        dm = found.dms;
        for (name, e) in found.misses {
            miss(name, e);
        }
    }

    let mut found_icons = Vec::new();
    let logout = s.logout_icon.and_then(|i| u16::try_from(i).ok());
    match icons::icons(ix, logout) {
        Ok(table) => {
            for name in ICONS {
                match table.id(name) {
                    Some(id) => found_icons.push((name.to_owned(), id)),
                    None => miss(
                        &format!("icon.{name}"),
                        crate::Error::Missing { what: "icon name" },
                    ),
                }
            }
        }
        Err(e) => miss("icons", e),
    }

    Anchors {
        build: build.to_owned(),
        exe_size,
        exe_modified,
        settings: s,
        gpui: g,
        window: w,
        dms: dm,
        icons: found_icons,
        misses,
    }
}
