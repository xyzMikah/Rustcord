//! `rustcord sigs`: inspect a Phoenix binary and run the locators.

use std::ffi::OsString;
use std::path::PathBuf;
use std::process::ExitCode;
use std::time::Instant;

use iced_x86::{Formatter, IntelFormatter};
use rustcord_sigs::Index;

const HELP: &str = "\
rustcord sigs [--exe <path>] <query>

QUERIES:
    stats                 Sections, function and reference counts
    scan                  Run every locator and report hits and misses
    strings <text>        Where <text> occurs in data, and who loads it
    source <suffix>       Functions whose panic locations name a source file
    func <rva>            Disassemble the function containing <rva> (hex)
    callers <rva>         Functions that call the function at <rva>
    pointers <rva>        Data slots holding an absolute pointer to <rva>
    loads <rva>           Strings and data the function at <rva> loads
    at <rva> <count>      Disassemble <count> instructions at <rva> (hex), no function needed
    dump <rva> <len>      Data as 8-byte words, pointers resolved (hex)

Defaults to the installed Phoenix Discord.exe.";

pub fn run(args: &[OsString]) -> ExitCode {
    let mut args: Vec<String> = args
        .iter()
        .map(|a| a.to_string_lossy().into_owned())
        .collect();
    if args.is_empty() || args.iter().any(|a| a == "-h" || a == "--help") {
        println!("{HELP}");
        return ExitCode::SUCCESS;
    }
    let exe = match args.iter().position(|a| a == "--exe") {
        Some(i) if i + 1 < args.len() => {
            let p = PathBuf::from(args.remove(i + 1));
            args.remove(i);
            p
        }
        Some(_) => return fail("--exe needs a path"),
        None => match rustcord_launcher::find_install() {
            Ok(install) => install.exe,
            Err(e) => return fail(&format!("no Phoenix install: {e}")),
        },
    };

    let t = Instant::now();
    let ix = match Index::open(&exe) {
        Ok(ix) => ix,
        Err(e) => return fail(&e.to_string()),
    };
    eprintln!("indexed {} in {:.1?}", exe.display(), t.elapsed());

    let arg = |n: usize| args.get(n).map(String::as_str);
    let rva = |n: usize| arg(n).and_then(parse_hex);
    match arg(0) {
        Some("stats") => stats(&ix),
        Some("scan") => scan(&ix),
        Some("strings") => match arg(1) {
            Some(text) => strings(&ix, text),
            None => return fail("strings needs text"),
        },
        Some("source") => match arg(1) {
            Some(suffix) => source(&ix, suffix),
            None => return fail("source needs a path suffix"),
        },
        Some("func") => match rva(1) {
            Some(r) => func(&ix, r),
            None => return fail("func needs a hex rva"),
        },
        Some("callers") => match rva(1) {
            Some(r) => callers(&ix, r),
            None => return fail("callers needs a hex rva"),
        },
        Some("pointers") => match rva(1) {
            Some(r) => pointers(&ix, r),
            None => return fail("pointers needs a hex rva"),
        },
        Some("loads") => match rva(1) {
            Some(r) => loads(&ix, r),
            None => return fail("loads needs a hex rva"),
        },
        Some("at") => match (rva(1), rva(2)) {
            (Some(r), Some(n)) => disasm_at(&ix, r, n as usize),
            _ => return fail("at needs a hex rva and a hex count"),
        },
        Some("dump") => match (rva(1), rva(2)) {
            (Some(r), Some(n)) => dump(&ix, r, n),
            _ => return fail("dump needs a hex rva and a hex length"),
        },
        Some(other) => return fail(&format!("unknown query: {other}")),
        None => return fail("missing query"),
    }
    ExitCode::SUCCESS
}

fn scan(ix: &Index) {
    use rustcord_sigs::locate::settings;

    fn report<T>(name: &str, r: &Result<T, rustcord_sigs::Error>, ok: impl Fn(&T) -> String) {
        match r {
            Ok(v) => println!("ok    {name:<28} {}", ok(v)),
            Err(e) => println!("MISS  {name:<28} {e}"),
        }
    }

    let pages = settings::page_names(ix);
    report("settings.page_names", &pages, |p| {
        format!(
            "fn {:#x}, table {:#x}, {} pages, literal text {:#x}",
            p.func.start,
            p.table,
            p.pages.len(),
            p.literal_text
        )
    });
    if let Ok(p) = &pages {
        for page in &p.pages {
            println!("        page {:>2}  {}", page.index, page.name);
        }
    }

    let t = Instant::now();
    let guards = settings::visibility_guards(ix, 9);
    let took = t.elapsed();
    report("settings.visibility_guards", &guards, |g| {
        format!("{} copies in {took:.1?}", g.len())
    });
    for g in guards.iter().flatten() {
        println!(
            "        cmp {:#x} in fn {:#x}, span {}, last gated page {}",
            g.cmp,
            g.func.start,
            g.span,
            g.last_gated()
        );
    }

    let fn_at = |f: &rustcord_sigs::Func| format!("fn {:#x}", f.start);
    report("settings.layer", &settings::settings_layer(ix), fn_at);
    let guards = guards.unwrap_or_default();
    let sidebar = settings::sidebar_render(ix, &guards);
    report("settings.sidebar_render", &sidebar, fn_at);

    let section = settings::section(ix);
    report("settings.section", &section, |s| {
        format!("fn {:#x}, page byte at +{:#x}", s.func.start, s.page_offset)
    });
    let Ok(section) = section else { return };
    if let Ok(sidebar) = sidebar {
        let group = settings::sidebar_group(ix, sidebar);
        report("settings.sidebar_group", &group, |g| {
            format!(
                "heading {:#x}, Experience descriptor {:#x}, kind {}, filter {:#x}",
                g.heading, g.after, g.kind, g.filter
            )
        });
        if let Ok(g) = &group {
            report(
                "settings.separator_tag",
                &settings::separator_tag(ix, sidebar, g),
                |t| format!("{t}"),
            );
            let rows = settings::sidebar_rows(ix, sidebar, &section, g);
            report("settings.sidebar_rows", &rows, |r| {
            format!(
                "row {:#x}, grow {:#x}, list at +{:#x}, entry {:#x} bytes, click vtable {:#x} at +{:#x}, icon {:#x}, selected {:#x}",
                r.row,
                r.grow,
                r.list,
                r.entry_size,
                r.click_vtable,
                r.click_offset,
                r.logout_icon,
                r.selected
            )
            });
        }
    }
    let t = Instant::now();
    let select = settings::page_select(ix, &section);
    let took = t.elapsed();
    report("settings.page_select", &select, |p| {
        format!(
            "setter {:#x}, select {:#x}, changed {:#x} ({took:.1?})",
            p.setter, p.select, p.changed
        )
    });

    let t = Instant::now();
    let g = rustcord_sigs::locate::gpui::gpui(ix);
    let took = t.elapsed();
    report("gpui", &g, |g| {
        format!(
            "div_new {:#x}, flex {:#x}, flex_col {:#x}, child {:#x}, div_into_any {:#x}, str_into_any {:#x}, div {:#x} bytes ({took:.1?})",
            g.div_new,
            g.div_flex,
            g.div_flex_col,
            g.div_child,
            g.div_into_any,
            g.str_into_any,
            g.div_size
        )
    });
    if let Ok(b) = rustcord_sigs::locate::gpui::gpui(ix) {
        report(
            "ui",
            &rustcord_sigs::locate::ui::ui(ix, b.div_flex, b.div_flex_col),
            |u| {
                format!(
                    "button new {:#x}, into_any {:#x}, {:#x} bytes (variant +{:#x}, click +{:#x}); \
                 text new {:#x}, into_any {:#x}, {:#x} bytes (colour +{:#x}); style at +{:#x}",
                    u.button_new,
                    u.button_into_any,
                    u.button_size,
                    u.button_variant,
                    u.button_click,
                    u.text_new,
                    u.text_into_any,
                    u.text_size,
                    u.text_color,
                    u.style_box
                )
            },
        );
    }
    report(
        "ui.tokens",
        &rustcord_sigs::locate::ui::tokens(ix),
        |(start, len)| format!("{len} colour tokens from {start:#x}"),
    );
    report(
        "ui.palette",
        &rustcord_sigs::locate::ui::palette(ix),
        |(start, len)| format!("{len} colours from {start:#x}"),
    );
    report(
        "ui.pictures",
        &rustcord_sigs::locate::ui::pictures(ix),
        |p| {
            format!(
                "avatar new {:#x}, into_any {:#x}, {:#x} bytes (shape +{:#x}), picture {:#x}, set {:#x}; icon into_any {:#x}, paint {:#x}",
                p.avatar_new,
                p.avatar_into_any,
                p.avatar_size,
                p.avatar_shape,
                p.avatar_media,
                p.avatar_set_media,
                p.icon_into_any,
                p.icon_paint
            )
        },
    );
    report(
        "window",
        &rustcord_sigs::locate::window::window_proc(ix),
        |w| {
            format!(
                "wndproc {:#x}, validation at +{:#x}, redraw message {:#x}",
                w.wndproc, w.validation, w.redraw
            )
        },
    );
    report(
        "window.clear_white",
        &rustcord_sigs::locate::window::clear_white(ix),
        |at| format!("je to the white clear at {at:#x}"),
    );
    let found = rustcord_sigs::locate::dms::dms(ix);
    for (name, value) in [
        ("dms.menu", found.dms.menu),
        ("dms.row", found.dms.row),
        ("dms.section", found.dms.section),
        ("dms.state", found.dms.state),
        ("dms.list", found.dms.list),
        ("dms.store", found.dms.store),
    ] {
        match value {
            Some(rva) => println!("ok    {name:<28} fn {rva:#x}"),
            None => println!("MISS  {name:<28} no match"),
        }
    }
    for (name, e) in &found.misses {
        println!("      {name:<28} {e}");
    }
    let t = Instant::now();
    let found = rustcord_sigs::locate::plugins::plugins(ix);
    let took = t.elapsed();
    let missed = found.misses.len();
    println!(
        "{}  plugins                      {missed} missing ({took:.1?})",
        if missed == 0 { "ok  " } else { "MISS" }
    );
    let text = rustcord_shared::anchors::Anchors {
        plugins: found.plugins,
        ..Default::default()
    }
    .to_text();
    for line in text.lines().filter(|l| l.starts_with("plugins.")) {
        println!("        {line}");
    }
    for (name, e) in &found.misses {
        println!("MISS  {name:<28} {e}");
    }
    let logout = settings::sidebar_render(ix, &guards_or_empty(ix))
        .ok()
        .and_then(|sb| {
            let group = settings::sidebar_group(ix, sb).ok()?;
            settings::sidebar_rows(ix, sb, &section, &group).ok()
        })
        .map(|r| r.logout_icon);
    report(
        "icons",
        &rustcord_sigs::locate::icons::icons(ix, logout),
        |t| {
            let ids: Vec<String> = rustcord_sigs::resolve::ICONS
                .iter()
                .map(|n| {
                    format!(
                        "{n}={}",
                        t.id(n).map_or("MISSING".into(), |i| format!("{i:#x}"))
                    )
                })
                .collect();
            format!(
                "{} icons at {:#x}, stride {:#x}: {}",
                t.names.len(),
                t.table,
                t.stride,
                ids.join(" ")
            )
        },
    );
}

fn guards_or_empty(ix: &Index) -> Vec<rustcord_sigs::locate::settings::VisibilityGuard> {
    rustcord_sigs::locate::settings::visibility_guards(ix, 9).unwrap_or_default()
}

fn fail(msg: &str) -> ExitCode {
    eprintln!("rustcord sigs: {msg}\n\n{HELP}");
    ExitCode::FAILURE
}

fn parse_hex(s: &str) -> Option<u32> {
    u32::from_str_radix(s.trim_start_matches("0x"), 16).ok()
}

fn stats(ix: &Index) {
    println!("image base {:#x}", ix.image.base);
    for s in &ix.image.sections {
        println!(
            "  {:<8} rva {:#010x} vsize {:#010x} raw {:#010x}{}",
            s.name,
            s.rva,
            s.vsize,
            s.raw_size,
            if s.executable() { " exec" } else { "" }
        );
    }
    println!("functions  {}", ix.funcs.len());
    println!("references {}", ix.ref_count());
    println!("calls      {}", ix.call_count());
}

/// A printable preview of data at `rva`.
fn preview(ix: &Index, rva: u32, len: usize) -> String {
    let bytes = ix.image.read(rva, len).unwrap_or_default();
    bytes
        .iter()
        .map(|&b| {
            if (0x20..0x7f).contains(&b) {
                b as char
            } else {
                '.'
            }
        })
        .collect()
}

fn strings(ix: &Index, text: &str) {
    for at in ix.find_data(text.as_bytes()) {
        println!("{at:#x}  \"{}\"", preview(ix, at, 48));
        // A reference may land on the literal itself or a few bytes into a
        // packed run that contains it.
        for back in 0..=64u32 {
            let Some(start) = at.checked_sub(back) else {
                break;
            };
            for f in ix.loaders(start) {
                println!(
                    "    {}loaded by fn {:#x}..{:#x}",
                    if back == 0 {
                        String::new()
                    } else {
                        format!("(-{back}) ")
                    },
                    f.start,
                    f.end
                );
            }
        }
    }
}

fn source(ix: &Index, suffix: &str) {
    for f in ix.source(suffix) {
        println!(
            "  fn {:#x}..{:#x} ({} bytes)",
            f.start,
            f.end,
            f.end - f.start
        );
    }
}

fn disasm_at(ix: &Index, rva: u32, count: usize) {
    print_code(ix, &ix.decode_range(rva, rva + 16 * count as u32), count);
}

fn print_code(ix: &Index, code: &[iced_x86::Instruction], count: usize) {
    let mut fmt = IntelFormatter::new();
    let mut text = String::new();
    for i in code.iter().take(count) {
        text.clear();
        fmt.format(i, &mut text);
        let note = match (
            rustcord_sigs::index::ip_rel_target(i),
            rustcord_sigs::index::direct_call(i),
        ) {
            (Some(t), _) if !ix.image.is_exec(t) => format!("    ; \"{}\"", preview(ix, t, 32)),
            (_, Some(t)) => format!("    ; callers={}", ix.callers(t).len()),
            _ => String::new(),
        };
        println!("  {:#010x}  {text}{note}", i.ip());
    }
}

fn func(ix: &Index, rva: u32) {
    let Some(f) = ix.func_at(rva) else {
        println!("no function at {rva:#x}");
        return;
    };
    println!(
        "fn {:#x}..{:#x} ({} bytes)",
        f.start,
        f.end,
        f.end - f.start
    );
    let mut fmt = IntelFormatter::new();
    let mut text = String::new();
    for i in ix.decode(f) {
        text.clear();
        fmt.format(&i, &mut text);
        let note = match (
            rustcord_sigs::index::ip_rel_target(&i),
            rustcord_sigs::index::direct_call(&i),
        ) {
            (Some(t), _) if !ix.image.is_exec(t) => format!("    ; \"{}\"", preview(ix, t, 32)),
            (_, Some(t)) => format!("    ; callers={}", ix.callers(t).len()),
            _ => String::new(),
        };
        println!("  {:#010x}  {text}{note}", i.ip());
    }
}

fn pointers(ix: &Index, rva: u32) {
    for slot in ix.pointers_to(rva) {
        let near = ix
            .read_pointer(slot.wrapping_sub(8))
            .filter(|&t| ix.image.is_exec(t))
            .map_or(String::new(), |t| format!("  prev code {t:#x}"));
        println!("  {slot:#010x}{near}");
    }
}

fn callers(ix: &Index, rva: u32) {
    for &(_, at) in ix.calls_to(rva) {
        let f = ix.func_at(at);
        println!(
            "  call at {at:#x} in {}",
            f.map_or("?".into(), |f| format!("fn {:#x}..{:#x}", f.start, f.end))
        );
    }
}

fn loads(ix: &Index, rva: u32) {
    let Some(f) = ix.func_at(rva) else {
        println!("no function at {rva:#x}");
        return;
    };
    for t in ix.loads_of(f) {
        let kind = if ix.image.is_exec(t) { "code" } else { "data" };
        println!("  {t:#x} {kind} \"{}\"", preview(ix, t, 40));
    }
}

fn dump(ix: &Index, rva: u32, len: u32) {
    for at in (rva..rva + len).step_by(8) {
        let Some(raw) = ix.image.read(at, 8) else {
            break;
        };
        let word = u64::from_le_bytes(raw.try_into().unwrap());
        let note = ix
            .read_pointer(at)
            .filter(|&t| ix.image.section_of(t).is_some())
            .map(|t| {
                if ix.image.is_exec(t) {
                    format!("-> code {t:#x}")
                } else {
                    format!("-> {t:#x} \"{}\"", preview(ix, t, 32))
                }
            })
            .unwrap_or_default();
        println!("  {at:#010x}  {word:#018x}  {note}");
    }
}
