//! Locators against the Phoenix build installed on this machine.
//!
//! Ignored by default: it needs `%LOCALAPPDATA%\Discord\phoenix-*`. Run with
//! `RUSTCORD_PHOENIX_EXE=<path> cargo test -p rustcord-sigs -- --ignored`, or
//! without the variable to use the newest installed build.

use std::path::PathBuf;

use rustcord_sigs::Index;
use rustcord_sigs::locate::settings;

fn installed_exe() -> PathBuf {
    if let Some(p) = std::env::var_os("RUSTCORD_PHOENIX_EXE") {
        return p.into();
    }
    let root =
        PathBuf::from(std::env::var_os("LOCALAPPDATA").expect("LOCALAPPDATA")).join("Discord");
    let mut builds: Vec<PathBuf> = std::fs::read_dir(&root)
        .expect("Discord folder")
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| {
            p.file_name()
                .and_then(|n| n.to_str())
                .is_some_and(|n| n.starts_with("phoenix-"))
                && p.join("Discord.exe").is_file()
        })
        .collect();
    builds.sort();
    builds.pop().expect("a phoenix-* build").join("Discord.exe")
}

#[test]
#[ignore = "needs an installed Phoenix build"]
fn settings_anchors_resolve() {
    let ix = Index::open(&installed_exe()).expect("index");

    let pages = settings::page_names(&ix).expect("page names");
    let dev = pages
        .named("Phoenix Dev")
        .or_else(|| pages.named("Phoenix"));
    assert!(dev.is_some(), "no Phoenix page among {:?}", pages.pages);

    let guards = settings::visibility_guards(&ix, 9).expect("visibility guard");
    assert!(
        guards.iter().all(|g| g.span == guards[0].span),
        "guard copies disagree: {guards:?}"
    );
    // The guard's last gated page is the Phoenix page the runtime reveals.
    assert_eq!(Some(guards[0].last_gated()), pages.named("Phoenix Dev"));

    settings::settings_layer(&ix).expect("settings layer");
    settings::sidebar_render(&ix, &guards).expect("sidebar render");
}

#[test]
#[ignore = "needs an installed Phoenix build"]
fn resolve_finds_every_settings_anchor() {
    let ix = Index::open(&installed_exe()).expect("index");
    let a = rustcord_sigs::resolve(&ix, "test", 0, 0);
    // The `dms.*` anchors are for a plugin that does not exist yet.
    let misses: Vec<_> = a
        .misses
        .iter()
        .filter(|(name, _)| !name.starts_with("dms."))
        .collect();
    assert!(misses.is_empty(), "misses: {misses:?}");
    assert!(!a.settings.guards.is_empty());
    assert!(a.window.redraw.is_some());
}

/// On 2.0.101321 the addresses and layouts were first found by hand and used
/// in releases, so the locators must agree with them. Point
/// `RUSTCORD_PHOENIX_EXE` at that build; any other is skipped.
#[test]
#[ignore = "needs Phoenix 2.0.101321"]
fn agrees_with_the_known_build() {
    let exe = installed_exe();
    if !exe.to_string_lossy().contains("2.0.101321") {
        return;
    }
    let ix = Index::open(&exe).expect("index");
    let a = rustcord_sigs::resolve(&ix, "test", 0, 0);
    let g = &a.gpui;
    assert_eq!(
        (g.button_size, g.button_variant, g.button_click),
        (Some(0x330), Some(0x32c), Some(0x2c0))
    );
    assert_eq!(
        (g.text_size, g.text_color, g.style_box),
        (Some(0x310), Some(0x2d8), Some(0x410))
    );
    assert_eq!((g.style_size, g.hover_style), (Some(0x280), Some(0x460)));
    let p = &a.plugins;
    for (name, found, known) in [
        ("create", p.create, 0xc74_0220),
        ("delete", p.delete, 0xc74_63e0),
        ("update", p.update, 0xc74_a300),
        ("typing", p.typing, 0xb84_4330),
        ("submit", p.submit, 0xf13_49a4),
        ("badges", p.badges, 0xb76_2db0),
        ("own_delete", p.own_delete, 0xb6f_deb0),
        ("router", p.router, 0xc5a_1d30),
        ("cache", p.cache, 0xe65_6ba0),
        ("row", p.row, 0xc02_fcd0),
        ("row_id", p.row_id, 0x7d0),
        ("body_child", p.body_child, 0x9a4_32b0),
        ("body_site", p.body_site, 0xe47_16b9),
        ("mark", p.mark, 0x643_3e6c),
        ("rail", p.rail, 0x2a4_ce1b),
        ("rail_view", p.rail_view, 0x2a1_fd70),
        ("rail_rows", p.rail_rows, 0x348),
        ("rail_entries", p.rail_entries, 0x360),
        ("rail_dms", p.rail_dms, 0x3a8),
        ("guild_id", p.guild_id, 0xd8),
        ("handle", p.handle, 0x20),
        ("menu", p.menu, 0x6d8_1985),
        ("menu_channel", p.menu_channel, 0x80),
        ("menu_message", p.menu_message, 0x88),
        ("menu_sections", p.menu_sections, 0x6b8_38ff),
        ("item_size", p.item_size, 0x210),
        ("item_id", p.item_id, 0x6aa_f818),
        ("item_icon", p.item_icon, 0x72a_97d4),
        ("item_variant", p.item_variant, 0x72a_97f6),
    ] {
        assert_eq!(found, Some(known), "{name}");
    }
}
