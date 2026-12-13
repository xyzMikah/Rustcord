//! Anchors for the private-channels DM sidebar: its context menu, the row
//! view, the virtualized list and the cached row state.
//!
//! Everything is found from the source paths Phoenix embeds in its panic
//! locations, then narrowed by the strings each function loads. The state
//! function is the section render's callee that copies the 0x118-byte cached
//! rows value.

use iced_x86::{Code, OpKind};

use crate::error::{Error, Result, one};
use crate::image::Func;
use crate::index::{Index, direct_call};
use rustcord_shared::anchors::Dms;

/// What each locator found; failed fields keep their `None`.
pub struct Found {
    pub dms: Dms,
    pub misses: Vec<(&'static str, Error)>,
}

pub fn dms(ix: &Index) -> Found {
    let mut out = Dms::default();
    let mut misses = Vec::new();

    let menu = menu(ix);
    let row = match &menu {
        Ok(menu) => row_view(ix, *menu),
        Err(_) => Err(Error::Missing {
            what: "DM row view (needs the menu)",
        }),
    };
    let section = section(ix);
    let state = match &section {
        Ok(section) => state(ix, *section),
        Err(_) => Err(Error::Missing {
            what: "DM rows state (needs the section)",
        }),
    };
    let list = list(ix);
    let store = match &list {
        Ok(list) => store(ix, *list),
        Err(_) => Err(Error::Missing {
            what: "DM store accessor (needs the list)",
        }),
    };

    put("dms.menu", menu, &mut out.menu, &mut misses);
    put("dms.row", row, &mut out.row, &mut misses);
    put("dms.section", section, &mut out.section, &mut misses);
    put("dms.state", state, &mut out.state, &mut misses);
    put("dms.list", list, &mut out.list, &mut misses);
    put("dms.store", store, &mut out.store, &mut misses);
    Found { dms: out, misses }
}

fn put(
    name: &'static str,
    value: Result<u32>,
    slot: &mut Option<u32>,
    misses: &mut Vec<(&'static str, Error)>,
) {
    match value {
        Ok(v) => *slot = Some(v),
        Err(e) => misses.push((name, e)),
    }
}

/// The `dms.rs` function that loads the `dm-close` menu id.
fn menu(ix: &Index) -> Result<u32> {
    let mut found: Vec<u32> = Vec::new();
    for f in ix.source("sidebar\\dms.rs") {
        if loads(ix, f, b"dm-close") {
            found.push(f.start);
        }
    }
    one(found, "DM context menu builder")
}

/// The `dm_row_view.rs` function that calls the menu builder.
fn row_view(ix: &Index, menu: u32) -> Result<u32> {
    let mut found: Vec<u32> = Vec::new();
    for f in ix.source("dm_row_view.rs") {
        if ix.callees_of(f).contains(&menu) {
            found.push(f.start);
        }
    }
    one(found, "DM row view")
}

/// The `dms.rs` function that builds the "Direct Messages" header.
fn section(ix: &Index) -> Result<u32> {
    let mut found: Vec<u32> = Vec::new();
    for f in ix.source("sidebar\\dms.rs") {
        if loads(ix, f, b"dm-header") {
            found.push(f.start);
        }
    }
    one(found, "DM sidebar list")
}

/// The section render's callee that copies the cached 0x118-byte rows state:
/// `mov ecx, 0x118` after `cmp dword [r14], -1`.
fn state(ix: &Index, section: u32) -> Result<u32> {
    let f = ix.func_starting(section).ok_or(Error::Missing {
        what: "DM sidebar list body",
    })?;
    let mut found: Vec<u32> = Vec::new();
    for callee in ix.callees_of(f) {
        let Some(c) = ix.func_starting(callee) else {
            continue;
        };
        let Some(bytes) = ix.image.read(c.start, 0x60) else {
            continue;
        };
        if contains(bytes, &[0xB9, 0x18, 0x01, 0x00, 0x00])
            && contains(bytes, &[0x41, 0x83, 0x3E, 0xFF])
        {
            found.push(c.start);
        }
    }
    found.sort_unstable();
    found.dedup();
    one(found, "DM rows state")
}

/// The `dms.rs` function that renders one DM list row, by index.
fn list(ix: &Index) -> Result<u32> {
    let mut found: Vec<u32> = Vec::new();
    for f in ix.source("sidebar\\dms.rs") {
        if loads(ix, f, b"dm-top-item") {
            found.push(f.start);
        }
    }
    one(found, "DM list row")
}

/// The list's direct callee after `add r, 0x4C8`: the DM store accessor.
fn store(ix: &Index, list: u32) -> Result<u32> {
    let f = ix.func_starting(list).ok_or(Error::Missing {
        what: "DM list row body",
    })?;
    let code = ix.decode(f);
    let mut found: Vec<u32> = Vec::new();
    for (n, i) in code.iter().enumerate() {
        let adds = matches!(
            i.code(),
            Code::Add_rm64_imm8 | Code::Add_rm64_imm32 | Code::Add_rm32_imm8 | Code::Add_rm32_imm32
        );
        if !adds {
            continue;
        }
        let imm = match i.op1_kind() {
            OpKind::Immediate8 => u64::from(i.immediate8()),
            OpKind::Immediate8to32 => i.immediate8to32() as i64 as u64,
            OpKind::Immediate8to64 => i.immediate8to64() as u64,
            OpKind::Immediate32 => u64::from(i.immediate32()),
            OpKind::Immediate32to64 => i.immediate32to64() as u64,
            _ => continue,
        };
        if imm != 0x4C8 {
            continue;
        }
        for j in &code[n + 1..code.len().min(n + 9)] {
            if let Some(target) = direct_call(j) {
                found.push(target);
                break;
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    one(found, "DM store accessor")
}

/// Whether any RIP-relative target of `f` reaches data containing `needle`.
fn loads(ix: &Index, f: Func, needle: &[u8]) -> bool {
    ix.loads_of(f)
        .into_iter()
        .any(|at| ix.image.read(at, 64).is_some_and(|b| contains(b, needle)))
}

fn contains(hay: &[u8], needle: &[u8]) -> bool {
    hay.windows(needle.len()).any(|w| w == needle)
}
