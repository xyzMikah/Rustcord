use rustcord_shared::anchors::{Anchors, Dms, FORMAT, Gpui, Guard, Plugins, Settings, Window};

fn sample() -> Anchors {
    Anchors {
        build: "2.0.101321".into(),
        exe_size: 502_441_400,
        exe_modified: 1_765_500_000,
        settings: Settings {
            page_names: Some(0x83260a5),
            host_page: Some(25),
            guards: vec![Guard {
                cmp: 0x83268c2,
                len: 3,
                span: 16,
            }],
            page_offset: Some(0x65c),
            changed: Some(0x2be243),
            ..Settings::default()
        },
        gpui: Gpui {
            div_new: Some(0x9df0510),
            div_size: Some(0x88),
            ..Gpui::default()
        },
        window: Window {
            wndproc: Some(0xd4361f0),
            validation: Some(0x1ac8),
            redraw: Some(0x405),
            clear_white: Some(0xedcd543),
        },
        dms: Dms::default(),
        plugins: Plugins {
            typing: Some(0xb844330),
            row_id: Some(0x7d0),
            ..Plugins::default()
        },
        icons: vec![("PuzzlePiece".into(), 0x1fa), ("Wrench".into(), 0x2b8)],
        misses: vec![("settings.sidebar_rows".into(), "no match".into())],
    }
}

#[test]
fn round_trips() {
    let a = sample();
    assert_eq!(Anchors::parse(&a.to_text()), Some(a));
}

#[test]
fn rejects_other_format_versions() {
    let current = format!("rustcord-anchors {FORMAT}");
    let text = sample()
        .to_text()
        .replacen(&current, "rustcord-anchors 1", 1);
    assert_eq!(Anchors::parse(&text), None);
}

#[test]
fn rejects_unknown_keys() {
    let text = sample().to_text() + "settings.bogus=0x1\n";
    assert_eq!(Anchors::parse(&text), None);
}

#[test]
fn guard_immediate_is_last_byte_of_cmp() {
    let g = Guard {
        cmp: 0x100,
        len: 3,
        span: 16,
    };
    assert_eq!(g.imm8(), 0x102);
}

#[test]
fn matches_checks_build_size_and_time() {
    let a = sample();
    assert!(a.matches("2.0.101321", 502_441_400, 1_765_500_000));
    assert!(!a.matches("2.0.101321", 502_441_400, 1));
    assert!(!a.matches("2.0.101497", 502_441_400, 1_765_500_000));
}

#[test]
fn rejects_unknown_groups() {
    let text = sample().to_text() + "bogus.thing=0x1\n";
    assert_eq!(Anchors::parse(&text), None);
}
