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
    assert!(a.misses.is_empty(), "misses: {:?}", a.misses);
    let s = &a.settings;
    for (name, v) in [
        ("page_names", s.page_names),
        ("literal_text", s.literal_text),
        ("layer", s.layer),
        ("sidebar", s.sidebar),
        ("section", s.section),
        ("page_offset", s.page_offset),
        ("row", s.row),
        ("push", s.push),
        ("entry_size", s.entry_size),
        ("click_vtable", s.click_vtable),
        ("click_offset", s.click_offset),
        ("selected", s.selected),
        ("heading", s.heading),
        ("after_descriptor", s.after_descriptor),
        ("setter", s.setter),
        ("select", s.select),
        ("changed", s.changed),
    ] {
        assert!(v.is_some(), "{name} missing");
    }
    assert!(!s.guards.is_empty());
    assert_eq!(a.gpui.switch_handler, Some(0x240));
    // The layouts the loader writes button, text and style fields into.
    let g = &a.gpui;
    assert_eq!(
        (
            g.button_size,
            g.button_icon,
            g.button_variant,
            g.button_click
        ),
        (Some(0x330), Some(0x312), Some(0x32c), Some(0x2c0))
    );
    assert_eq!(
        (g.text_size, g.text_color, g.style_box),
        (Some(0x310), Some(0x2d8), Some(0x410))
    );
    // Read off `Div::new`, `Interactivity::default` and its drop glue on
    // 2.0.101321.
    assert_eq!((g.style_size, g.hover_style), (Some(0x280), Some(0x460)));
    assert!(g.alloc.is_some());
}
