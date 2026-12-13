//! Resolved anchors for one Phoenix build, cached on disk.
//!
//! The launcher scans `Discord.exe` once per build (`rustcord-sigs`) and writes
//! this file; the loader reads it inside `DllMain` and patches. The format is
//! plain `key=value` lines so the loader needs no parser dependency:
//!
//! ```text
//! rustcord-anchors 1
//! build=2.0.101321
//! exe_size=502441400
//! exe_modified=1765500000
//! settings.page_names=0x83260a5
//! settings.guard=0x83268c2,6,16
//! miss.settings.title=no match
//! ```
//!
//! Every address is an RVA. A missing key means that anchor was not found; the
//! `miss.*` lines say why, for the Patch Helper.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};

/// Bumped whenever a locator or this format changes, so old caches rescan.
pub const FORMAT: u32 = 17;
const MAGIC: &str = "rustcord-anchors";

/// One copy of `is_page_visible`'s range guard.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Guard {
    /// RVA of the `cmp r32, imm8`.
    pub cmp: u32,
    pub len: u8,
    pub span: u8,
}

impl Guard {
    /// RVA of the immediate byte the patch lowers.
    #[must_use]
    pub const fn imm8(&self) -> u32 {
        self.cmp + self.len as u32 - 1
    }
}

/// Everything the Rustcord settings category needs. All RVAs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Settings {
    pub page_names: Option<u32>,
    pub literal_text: Option<u32>,
    /// The last flag-gated page, which Rustcord's pages render through.
    pub host_page: Option<u8>,
    pub guards: Vec<Guard>,
    pub layer: Option<u32>,
    pub sidebar: Option<u32>,
    pub section: Option<u32>,
    pub page_offset: Option<u32>,
    pub row: Option<u32>,
    pub push: Option<u32>,
    pub entry_size: Option<u32>,
    pub click_vtable: Option<u32>,
    pub click_offset: Option<u32>,
    pub logout_icon: Option<u32>,
    pub selected: Option<u32>,
    pub heading: Option<u32>,
    pub after_descriptor: Option<u32>,
    pub category_kind: Option<u32>,
    pub setter: Option<u32>,
    pub select: Option<u32>,
    pub changed: Option<u32>,
    /// `fn(out: *mut Vec<u8>, iter)`: a sidebar category's visible pages.
    pub filter: Option<u32>,
    /// The tag a separator entry carries.
    pub separator_tag: Option<u32>,
}

/// GPUI element builders (see `rustcord_sigs::locate::gpui`). All RVAs.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Gpui {
    pub div_new: Option<u32>,
    pub div_flex: Option<u32>,
    pub div_flex_col: Option<u32>,
    pub div_child: Option<u32>,
    pub div_into_any: Option<u32>,
    pub str_into_any: Option<u32>,
    pub div_size: Option<u32>,
    /// Discord's switch (see `rustcord_sigs::locate::controls`).
    pub switch_new: Option<u32>,
    pub switch_label: Option<u32>,
    pub switch_description: Option<u32>,
    pub switch_row: Option<u32>,
    pub switch_handler: Option<u32>,
    /// Discord's button, text and `Div` style (see `rustcord_sigs::locate::ui`).
    pub button_new: Option<u32>,
    pub button_into_any: Option<u32>,
    pub button_size: Option<u32>,
    pub button_icon: Option<u32>,
    pub button_variant: Option<u32>,
    pub button_click: Option<u32>,
    pub text_new: Option<u32>,
    pub text_into_any: Option<u32>,
    pub text_size: Option<u32>,
    pub text_color: Option<u32>,
    pub style_box: Option<u32>,
    /// GPUI's hover style (see `rustcord_sigs::locate::ui::styles`): the
    /// global allocator, a `StyleRefinement`'s size, and where an
    /// `Interactivity` keeps its boxed `hover_style`.
    pub alloc: Option<u32>,
    pub style_size: Option<u32>,
    pub hover_style: Option<u32>,
    /// Discord's avatar and icon (see `rustcord_sigs::locate::ui`).
    pub avatar_new: Option<u32>,
    pub avatar_into_any: Option<u32>,
    pub avatar_size: Option<u32>,
    pub avatar_shape: Option<u32>,
    pub avatar_media: Option<u32>,
    pub avatar_set_media: Option<u32>,
    pub icon_into_any: Option<u32>,
    /// The icon's paint, whose third argument is the live theme.
    pub icon_paint: Option<u32>,
    /// Discord's palette table, `(&str name, u32 colour)` entries of 0x18
    /// bytes, and how many.
    pub palette: Option<u32>,
    pub palette_len: Option<u32>,
    /// A built-in theme's JSON, Discord's colour tokens in the theme
    /// struct's order, and how many.
    pub tokens: Option<u32>,
    pub tokens_len: Option<u32>,
}

/// GPUI's `Zed::Window` procedure and its message validation offset.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Window {
    pub wndproc: Option<u32>,
    pub validation: Option<u32>,
    /// The renderer's `je` to its opaque white clear (six bytes).
    pub clear_white: Option<u32>,
}

/// The DM sidebar: its context menu, its row view, the list container and the
/// selector state that holds the rows.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Dms {
    /// Builds the context menu for one DM row: `(out, channel, row, …)`.
    pub menu: Option<u32>,
    /// Renders one DM row; it calls `menu`.
    pub row: Option<u32>,
    /// The virtualized list container.
    pub section: Option<u32>,
    /// `(out, state, …)`: copies a cached 0x118-byte DM rows state.
    pub state: Option<u32>,
    /// One DM list row element, by index.
    pub list: Option<u32>,
    /// The DM list store accessor the list calls with `state + 0x4C8`.
    pub store: Option<u32>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Anchors {
    pub build: String,
    pub exe_size: u64,
    pub exe_modified: u64,
    pub settings: Settings,
    pub gpui: Gpui,
    pub window: Window,
    pub dms: Dms,
    /// Built-in icon ids by name, for the names Rustcord asks for.
    pub icons: Vec<(String, u16)>,
    /// `(anchor, reason)` for every locator that failed.
    pub misses: Vec<(String, String)>,
}

/// The scalar settings fields, by key, for writing and reading.
macro_rules! settings_fields {
    ($m:ident, $($arg:tt)*) => {
        $m!($($arg)*; page_names, literal_text, layer, sidebar, section, page_offset, row, push,
            entry_size, click_vtable, click_offset, logout_icon, selected, heading,
            after_descriptor, category_kind, setter, select, changed, filter, separator_tag)
    };
}

macro_rules! gpui_fields {
    ($m:ident, $($arg:tt)*) => {
        $m!($($arg)*; div_new, div_flex, div_flex_col, div_child, div_into_any, str_into_any, div_size,
            switch_new, switch_label, switch_description, switch_row, switch_handler,
            button_new, button_into_any, button_size, button_icon, button_variant, button_click, text_new, text_into_any, text_size, text_color, style_box,
            alloc, style_size, hover_style,
            avatar_new, avatar_into_any, avatar_size, avatar_shape, avatar_media, avatar_set_media, icon_into_any, icon_paint, palette, palette_len, tokens, tokens_len)
    };
}

macro_rules! window_fields {
    ($m:ident, $($arg:tt)*) => {
        $m!($($arg)*; wndproc, validation, clear_white)
    };
}

macro_rules! dms_fields {
    ($m:ident, $($arg:tt)*) => {
        $m!($($arg)*; menu, row, section, state, list, store)
    };
}

impl Anchors {
    /// Whether this cache was made from `exe` as it is now, by this format.
    #[must_use]
    pub fn matches(&self, build: &str, exe_size: u64, exe_modified: u64) -> bool {
        self.build == build && self.exe_size == exe_size && self.exe_modified == exe_modified
    }

    #[must_use]
    pub fn to_text(&self) -> String {
        let mut out = format!("{MAGIC} {FORMAT}\n");
        let _ = writeln!(out, "build={}", self.build);
        let _ = writeln!(out, "exe_size={}", self.exe_size);
        let _ = writeln!(out, "exe_modified={}", self.exe_modified);
        macro_rules! put {
            ($group:literal, $s:expr; $($f:ident),*) => {$(
                if let Some(v) = $s.$f {
                    let _ = writeln!(out, "{}.{}={:#x}", $group, stringify!($f), v);
                }
            )*};
        }
        settings_fields!(put, "settings", self.settings);
        gpui_fields!(put, "gpui", self.gpui);
        window_fields!(put, "window", self.window);
        dms_fields!(put, "dms", self.dms);
        let s = &self.settings;
        for (name, id) in &self.icons {
            let _ = writeln!(out, "icon.{name}={id:#x}");
        }
        if let Some(p) = s.host_page {
            let _ = writeln!(out, "settings.host_page={p}");
        }
        for g in &s.guards {
            let _ = writeln!(out, "settings.guard={:#x},{},{}", g.cmp, g.len, g.span);
        }
        for (name, why) in &self.misses {
            let why = why.replace('\n', " ");
            let _ = writeln!(out, "miss.{name}={why}");
        }
        out
    }

    /// Parses a cache file. `None` for another format version or a damaged
    /// file, which the caller treats as "rescan".
    #[must_use]
    pub fn parse(text: &str) -> Option<Self> {
        let mut lines = text.lines();
        let header = lines.next()?;
        if header != format!("{MAGIC} {FORMAT}") {
            return None;
        }
        let mut a = Self::default();
        for line in lines {
            let (key, value) = line.split_once('=')?;
            if let Some(name) = key.strip_prefix("miss.") {
                a.misses.push((name.to_owned(), value.to_owned()));
                continue;
            }
            match key {
                "build" => a.build = value.to_owned(),
                "exe_size" => a.exe_size = value.parse().ok()?,
                "exe_modified" => a.exe_modified = value.parse().ok()?,
                "settings.host_page" => a.settings.host_page = Some(value.parse().ok()?),
                "settings.guard" => {
                    let mut parts = value.split(',');
                    a.settings.guards.push(Guard {
                        cmp: hex(parts.next()?)?,
                        len: parts.next()?.parse().ok()?,
                        span: parts.next()?.parse().ok()?,
                    });
                }
                other => {
                    let (group, name) = other.split_once('.')?;
                    let v = hex(value)?;
                    macro_rules! get {
                        ($s:expr; $($f:ident),*) => {
                            match name {
                                $(stringify!($f) => $s.$f = Some(v),)*
                                _ => return None,
                            }
                        };
                    }
                    match group {
                        "settings" => settings_fields!(get, a.settings),
                        "gpui" => gpui_fields!(get, a.gpui),
                        "window" => window_fields!(get, a.window),
                        "dms" => dms_fields!(get, a.dms),
                        "icon" => a.icons.push((name.to_owned(), u16::try_from(v).ok()?)),
                        _ => return None,
                    }
                }
            }
        }
        Some(a)
    }
}

fn hex(s: &str) -> Option<u32> {
    u32::from_str_radix(s.strip_prefix("0x")?, 16).ok()
}

/// `%LOCALAPPDATA%\Rustcord\anchors\<build>.txt`.
#[must_use]
pub fn cache_path(build: &str) -> PathBuf {
    crate::paths::data_dir()
        .join("anchors")
        .join(format!("{build}.txt"))
}

/// Reads and parses a cache file; `None` if absent, damaged or outdated.
#[must_use]
pub fn read(path: &Path) -> Option<Anchors> {
    Anchors::parse(&std::fs::read_to_string(path).ok()?)
}

pub fn write(path: &Path, anchors: &Anchors) -> std::io::Result<()> {
    if let Some(parent) = path.parent() {
        std::fs::create_dir_all(parent)?;
    }
    // Write then rename, so a reader never sees half a file.
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, anchors.to_text())?;
    std::fs::rename(tmp, path)
}
