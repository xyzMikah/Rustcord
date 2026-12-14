//! What each Rustcord page shows, after Vencord 1.15.22's settings tabs
//! (`src/components/settings/tabs`, GPL-3.0-or-later) with "Vencord" renamed
//! to "Rustcord". `ui` draws these blocks.
//!
//! Left out, because Phoenix has no web page for them: online themes, React
//! Developer Tools, Electron's background throttling, Cloud and Patch Helper.
//! Drawn but not yet typed into, because Phoenix's text input is not
//! reverse-engineered: the plugin search field. Still to come: the window
//! material dropdown and the tags filter.

/// One Rustcord tab: row id, title, the built-in icon it borrows, content.
pub struct Tab {
    pub id: &'static str,
    pub title: &'static str,
    pub icon: &'static str,
    pub blocks: &'static [Block],
}

pub enum Block {
    /// Vencord's `SpecialCard` "Support the Project", in red and black.
    Banner,
    /// Vencord's `Heading`.
    Heading(&'static str),
    /// Vencord's `Heading` at `h4`: 16 pixels, semibold.
    HeadingStrong(&'static str),
    /// Vencord's `Paragraph`, a line each.
    Text(&'static [&'static str]),
    /// Vencord's `Paragraph` at `md`: 16 pixels, a line each.
    TextLarge(&'static [&'static str]),
    /// Vencord's `Card`: a title and lines.
    Card(Tone, &'static str, &'static [&'static str]),
    /// Vencord's `FormSwitch`.
    Switch(Switch),
    /// Vencord's `QuickActionCard`. Buttons are named by their id in
    /// `actions::ACTIONS`.
    QuickActions(&'static [&'static str]),
    /// Discord's buttons side by side, as Vencord's `Flex` of `Button`s.
    Buttons(&'static [&'static str]),
    Divider,
    /// Plugins: the Plugin Management card, or in its place "Restart
    /// required!" with one Restart button while a plugin that needs a
    /// restart differs from how Discord started.
    PluginsHeader,
    /// Plugins: the search field and the filter dropdown.
    Filters,
    /// Plugins: the two-column grid of plugin cards.
    PluginGrid,
    /// Updater: what Check for Updates is doing or found, with a moving bar
    /// while it works.
    UpdateStatus,
    /// A first-time hint, gone once a theme is switched on.
    UntilThemeOn(&'static Block),
    /// Themes: a card for each theme file in the themes folder, two a row.
    ThemeGrid,
}

#[derive(Clone, Copy)]
pub enum Tone {
    Plain,
    Warning,
}

/// `core::panic::Location`, which GPUI's constructors take as their caller.
#[repr(C)]
pub struct Location {
    file: *const u8,
    len: usize,
    line: u32,
    col: u32,
}
// SAFETY: points at a `'static` literal.
unsafe impl Sync for Location {}

const FILE: &str = "rustcord-loader/src/ui.rs";
pub static CALLER: Location = Location {
    file: FILE.as_ptr(),
    len: FILE.len(),
    line: 1,
    col: 1,
};

/// Vencord's `ThemeCard`: a theme file in the themes folder, its name,
/// author and description, and the switch that turns it on.
pub struct ThemeCard {
    /// The switch's key: `themes.` and the file's name without `.toml`.
    pub id: &'static str,
    pub name: &'static str,
    pub authors: &'static [Author],
    pub description: &'static str,
}

/// Rustcord's own theme, as its card shows it.
static RUSTCORD_RED: ThemeCard = ThemeCard {
    id: "themes.rustcord-red",
    name: "Rustcord Red",
    authors: &[MK],
    description: "Wine-dark red, a crimson accent, violet links.",
};

/// Rustcord's blue theme.
static RUSTCORD_BLUE: ThemeCard = ThemeCard {
    id: "themes.rustcord-blue",
    name: "Rustcord Blue",
    authors: &[MK],
    description: "Deep navy, an azure accent, cyan links.",
};

/// The themes folder's cards, as last read.
static THEME_CARDS: std::sync::Mutex<&'static [&'static ThemeCard]> =
    std::sync::Mutex::new(&[&RUSTCORD_RED]);

/// A card for every theme file in the themes folder.
pub fn theme_cards() -> &'static [&'static ThemeCard] {
    *THEME_CARDS.lock().unwrap_or_else(|e| e.into_inner())
}

/// Whether the Themes page has a card, and so a switch, for theme `id`.
pub fn has_theme(id: &str) -> bool {
    theme_cards().iter().any(|c| c.id == id)
}

/// Reads the themes folder again for the Themes page: `.toml` and `.css`
/// files, named by their `name` or `@name`, or else their file name.
pub fn read_theme_cards(dir: &std::path::Path) {
    let mut files: Vec<_> = std::fs::read_dir(dir)
        .into_iter()
        .flatten()
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.extension().is_some_and(|x| x == "toml" || x == "css"))
        .collect();
    files.sort();
    let mut cards: Vec<&'static ThemeCard> = Vec::new();
    for path in files {
        let Some(stem) = path.file_stem().and_then(|s| s.to_str()) else {
            continue;
        };
        let stem = stem.strip_suffix(".theme").unwrap_or(stem);
        let id = format!("themes.{stem}");
        if id == RUSTCORD_RED.id {
            cards.insert(0, &RUSTCORD_RED);
            continue;
        }
        if id == RUSTCORD_BLUE.id {
            let at = usize::from(cards.first().is_some_and(|c| c.id == RUSTCORD_RED.id));
            cards.insert(at, &RUSTCORD_BLUE);
            continue;
        }
        if cards.iter().any(|c| c.id == id) {
            continue;
        }
        let text = std::fs::read_to_string(&path).unwrap_or_default();
        let (name, description) = theme_meta(&text, path.extension().is_some_and(|x| x == "css"));
        let leak = |s: String| -> &'static str { Box::leak(s.into_boxed_str()) };
        cards.push(Box::leak(Box::new(ThemeCard {
            id: leak(id),
            name: leak(name.unwrap_or_else(|| stem.replace(['-', '_'], " "))),
            authors: &[],
            description: leak(
                description.unwrap_or_else(|| "A theme from your themes folder.".into()),
            ),
        })));
    }
    let cards: &'static [&'static ThemeCard] = Box::leak(cards.into_boxed_slice());
    *THEME_CARDS.lock().unwrap_or_else(|e| e.into_inner()) = cards;
}

/// A theme's name and description: `name = ".."`/`description = ".."` in a
/// `.toml`, or `@name`/`@description` in a `.css` file's first comment.
fn theme_meta(text: &str, css: bool) -> (Option<String>, Option<String>) {
    let mut name = None;
    let mut description = None;
    if css {
        let head = text.split("*/").next().unwrap_or("");
        for line in head.lines() {
            let line = line.trim().trim_start_matches('*').trim();
            if let Some(v) = line.strip_prefix("@name") {
                name = Some(v.trim().to_string());
            } else if let Some(v) = line.strip_prefix("@description") {
                description = Some(v.trim().to_string());
            }
        }
    } else if let Ok(table) = text.parse::<toml::Table>() {
        let get = |k: &str| table.get(k).and_then(|v| v.as_str()).map(str::to_string);
        name = get("name");
        description = get("description");
    }
    let clean = |v: Option<String>| v.filter(|s| !s.is_empty());
    (clean(name), clean(description))
}

/// Who made a theme or plugin, as Vencord's `Devs`: a name, a Discord id
/// and the picture shown beside the name.
pub struct Author {
    pub name: &'static str,
    /// Their Discord user id, as Vencord's `Devs` keep it.
    #[allow(dead_code)]
    pub id: u64,
    pub avatar: &'static str,
}

/// Rustcord's owner.
/// kemo, who made Vencord's ReadAllNotificationsButton.
pub const KEMO: Author = Author {
    name: "kemo",
    id: 715_746_190_813_298_788,
    avatar: "https://cdn.discordapp.com/avatars/715746190813298788/278261a89de6092706585b13b3adab0c.png?size=64",
};

/// V (Vendicated), rini and Im_Banana, who made Vencord's SilentTyping.
pub const VEN: Author = Author {
    name: "V",
    id: 343_383_572_805_058_560,
    avatar: "https://cdn.discordapp.com/avatars/343383572805058560/ea3b9a58203ab265051c2304466ef302.png?size=64",
};

/// Vencord lists no Discord id for rini.
pub const RINI: Author = Author {
    name: "rini",
    id: 0,
    avatar: "https://cdn.discordapp.com/embed/avatars/0.png",
};

pub const IM_BANANA: Author = Author {
    name: "Im_Banana",
    id: 635_250_116_688_871_425,
    avatar: "https://cdn.discordapp.com/avatars/635250116688871425/f8280377e0abaaee4db19842eb9ce818.png?size=64",
};

/// adryd and thororen, who made Vencord's ClearURLs, which CleanURLs
/// follows. Vencord lists no
/// Discord id for adryd.
pub const ADRYD: Author = Author {
    name: "adryd",
    id: 0,
    avatar: "",
};

pub const THOROREN: Author = Author {
    name: "thororen",
    id: 848_339_671_629_299_742,
    avatar: "https://cdn.discordapp.com/avatars/848339671629299742/a_108d712bbf072bdfeaf0f9d303d74045.png?size=64",
};

/// The authors of Vencord's MessageLogger, which MessageLogger follows.
pub const RUSHII: Author = Author {
    name: "rushii",
    id: 295_190_422_244_950_017,
    avatar: "https://cdn.discordapp.com/avatars/295190422244950017/a04d99c3328ace50ea5011e30499f563.png?size=64",
};

pub const AUTUMNVN: Author = Author {
    name: "AutumnVN",
    id: 393_694_671_383_166_998,
    avatar: "https://cdn.discordapp.com/avatars/393694671383166998/8ddfd82717b90fb4b8b2674fb69a7905.png?size=64",
};

pub const NICKYUX: Author = Author {
    name: "Nickyux",
    id: 427_146_305_651_998_721,
    avatar: "https://cdn.discordapp.com/avatars/427146305651998721/a_809ed1daaeb78c3b62af7a82d1d9b956.png?size=64",
};

pub const KYUUHACHI: Author = Author {
    name: "Kyuuhachi",
    id: 236_588_665_420_251_137,
    avatar: "https://cdn.discordapp.com/avatars/236588665420251137/b858716d04e2c7e5004df94f41194496.png?size=64",
};

pub const SADAN: Author = Author {
    name: "sadan",
    id: 521_819_891_141_967_883,
    avatar: "https://cdn.discordapp.com/avatars/521819891141967883/a7bba9d4e388ba54742a5ad286ac2d7b.png?size=64",
};

pub const F3TCH: Author = Author {
    name: "f3tch",
    id: 1_016_388_460_929_626_174,
    avatar: "https://cdn.discordapp.com/avatars/1016388460929626174/f0e666258d9a3024678dce53cd024f3c.png?size=64",
};

pub const MK: Author = Author {
    name: "Mk",
    id: 1_339_266_314_161_750_089,
    avatar: "https://cdn.discordapp.com/avatars/1339266314161750089/f3ad68cdf18a9d4526ed20a54d27df17.png?size=64",
};

pub struct Switch {
    /// Also the key in the settings file.
    pub id: &'static str,
    pub title: &'static str,
    pub description: Option<&'static str>,
    /// Vencord's `restartRequired`.
    pub restart: bool,
}

const fn switch(
    id: &'static str,
    title: &'static str,
    description: &'static str,
    restart: bool,
) -> Block {
    Block::Switch(Switch {
        id,
        title,
        description: if description.is_empty() {
            None
        } else {
            Some(description)
        },
        restart,
    })
}

use Block::{
    Banner, Buttons, Card, Divider, Filters, Heading, HeadingStrong, PluginGrid, PluginsHeader,
    QuickActions, Text, TextLarge,
};

pub const TAB_COUNT: usize = 5;

pub static TABS: [Tab; TAB_COUNT] = [
    Tab {
        id: "rc-home",
        title: "Rustcord",
        icon: "Settings",
        blocks: HOME,
    },
    Tab {
        id: "rc-plugins",
        title: "Plugins",
        icon: "PuzzlePiece",
        blocks: PLUGINS,
    },
    Tab {
        id: "rc-themes",
        title: "Themes",
        icon: "PaintbrushThick",
        blocks: THEMES,
    },
    Tab {
        id: "rc-updater",
        title: "Updater",
        icon: "Download",
        blocks: UPDATER,
    },
    Tab {
        id: "rc-backup-restore",
        title: "Backup & Restore",
        icon: "Refresh",
        blocks: BACKUP,
    },
];

/// `tabs/vencord/index.tsx`.
const HOME: &[Block] = &[
    Banner,
    Heading("Quick Actions"),
    QuickActions(&[
        "rc-qa-log",
        "rc-qa-quickcss",
        "rc-qa-relaunch",
        "rc-qa-folder",
        "rc-qa-source",
    ]),
    Divider,
    Heading("Settings"),
    switch(
        "rc.quickCss",
        "Enable Custom CSS",
        "Apply your configured QuickCSS",
        false,
    ),
    switch(
        "rc.disableAnalytics",
        "Block Discord Analytics",
        "Block Discord's tracking analytics",
        false,
    ),
    switch(
        "rc.nativeTitleBar",
        "Enable the system's title bar in addition to Discord's custom one",
        "",
        false,
    ),
    switch(
        "rc.transparent",
        "Enable window transparency",
        "A theme that supports transparency is required or this will do nothing",
        false,
    ),
    switch(
        "rc.disableMinSize",
        "Disable minimum window size",
        "Allows you to resize the window to any size, even smaller than Discord's minimum size",
        false,
    ),
    switch(
        "rc.winCtrlQ",
        "Register Ctrl+Q as shortcut to close Discord (Alternative to Alt+F4)",
        "",
        false,
    ),
    // `NotificationSettings.tsx`.
    Heading("Notifications"),
    Text(&[
        "Settings for Notifications sent by Rustcord. This does NOT include Discord notifications (messages, etc)",
    ]),
    Buttons(&["rc-notify-settings", "rc-notify-log"]),
];

/// `tabs/plugins/index.tsx`.
const PLUGINS: &[Block] = &[
    PluginsHeader,
    HeadingStrong("Filters"),
    Filters,
    HeadingStrong("Plugins"),
    PluginGrid,
];

/// `tabs/themes/LocalThemesTab.tsx`.
const THEMES: &[Block] = &[
    Block::UntilThemeOn(&Card(
        Tone::Warning,
        "Theme Performance",
        &[
            "Themes have the potential to cause lag! If you experience performance issues, try disabling your themes to see if they're the cause.",
        ],
    )),
    Block::UntilThemeOn(&Card(
        Tone::Plain,
        "Find Themes:",
        &["Rustcord themes are .toml files. Place them into your themes folder."],
    )),
    Heading("Local Themes"),
    QuickActions(&["rc-themes-folder", "rc-themes-reload", "rc-themes-quickcss"]),
    Block::ThemeGrid,
];

/// `tabs/updater/index.tsx`.
const UPDATER: &[Block] = &[
    switch(
        "rc.autoUpdate",
        "Automatically update",
        "Automatically update Rustcord without confirmation prompt",
        false,
    ),
    switch(
        "rc.updateNotify",
        "Get notified when an automatic update completes",
        "Show a notification when Rustcord automatically updates",
        false,
    ),
    Heading("Repo"),
    Buttons(&["rc-update-repo"]),
    Divider,
    Heading("Updates"),
    Text(&[concat!("Installed version ", env!("CARGO_PKG_VERSION"))]),
    Buttons(&["rc-update-check"]),
    Block::UpdateStatus,
];

/// `tabs/sync/BackupAndRestoreTab.tsx`.
const BACKUP: &[Block] = &[
    Card(
        Tone::Warning,
        "Warning",
        &["Importing a settings file will overwrite your current settings."],
    ),
    TextLarge(&[
        "You can import and export your Rustcord settings as a JSON file. This allows you to easily transfer your settings to another device, or recover your settings after reinstalling Rustcord or Discord.",
    ]),
    HeadingStrong("Settings Export contains:"),
    TextLarge(&[
        "\u{2014} Custom QuickCSS",
        "\u{2014} Theme Files",
        "\u{2014} Plugin Settings",
    ]),
    Buttons(&["rc-backup-import", "rc-backup-export"]),
];
