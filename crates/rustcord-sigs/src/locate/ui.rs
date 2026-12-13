//! Discord's button and text components and the style fields of a `Div`.
//!
//! - Each component has a small converter that copies the value and names its
//!   type (`mana_gpui::components::button::Button`, `…text::Text`).
//! - `Button::new(out, id, id_len, label: *SharedString)` is the call after the
//!   "Cancel request" button's id (`data-harvest-cancel`) is loaded. That page
//!   then sets the style variant and the click handler.
//! - `Text::new(out, variant: u16, text: *SharedString, &Location)` is the most
//!   called function with the converter's callers that stores the variant.
//! - `Div::flex` and `Div::flex_col` show where a `Div` keeps its boxed style,
//!   and confirm the field layout the loader writes to.

use std::collections::BTreeSet;

use iced_x86::{Code, Instruction, OpKind, Register};

use super::controls::stored_pair;
use super::settings::loaders_of_text;
use crate::error::{Error, Result};
use crate::image::Func;
use crate::index::{Index, direct_call, ip_rel_target};

#[derive(Clone, Copy, Debug)]
pub struct Ui {
    pub button_new: u32,
    pub button_into_any: u32,
    pub button_size: u32,
    /// The leading icon's id, a `u16`.
    pub button_icon: u32,
    /// The style variant, a byte.
    pub button_variant: u32,
    /// The click handler's `Rc` pointer; its vtable follows.
    pub button_click: u32,
    pub text_new: u32,
    pub text_into_any: u32,
    pub text_size: u32,
    /// The colour override, a `u32`.
    pub text_color: u32,
    /// Where a `Div`'s interactivity keeps the pointer to its style.
    pub style_box: u32,
}

#[derive(Clone, Copy, Debug)]
pub struct Pictures {
    /// `fn(out: *mut Avatar)`: an avatar with no picture.
    pub avatar_new: u32,
    pub avatar_into_any: u32,
    pub avatar_size: u32,
    /// The byte before the avatar's size index: `0xFF`, then 3, when new.
    pub avatar_shape: u32,
    /// `fn(url: *mut String) -> Media`: a remote picture. Consumes `url`.
    pub avatar_media: u32,
    /// `fn(out: *mut Avatar, avatar, media)`.
    pub avatar_set_media: u32,
    /// `fn(out: *mut AnyElement, art: *IconArt)`.
    pub icon_into_any: u32,
    /// The icon's paint, `(out, art, theme, …)`: the third argument is the
    /// live theme, a flat struct of `0xRRGGBBAA` colours.
    pub icon_paint: u32,
}

/// Where `Div::flex` and `Div::flex_col` write. The loader's other style
/// offsets are only valid for the layout these two confirm.
const DISPLAY: u64 = 0x277;
const DIRECTION: u64 = 0x278;

/// The longest converter seen is under this.
const CONVERTER: u32 = 0x100;

pub fn ui(ix: &Index, div_flex: u32, div_flex_col: u32) -> Result<Ui> {
    let (button_into_any, button_size) = converter(
        ix,
        "mana_gpui::components::button::Button",
        "button converter",
    )?;
    let (text_into_any, text_size) =
        converter(ix, "mana_gpui::components::text::Text", "text converter")?;
    let button = button(ix, button_size)?;
    let (text_new, text_color) = text(ix, text_into_any, text_size)?;
    let style_box = style_box(ix, div_flex, DISPLAY)?;
    if style_box_at(ix, div_flex_col, DIRECTION) != Some(style_box) {
        return Err(Error::Missing {
            what: "Div style layout",
        });
    }
    Ok(Ui {
        button_new: button.0,
        button_into_any,
        button_size,
        button_icon: button.1,
        button_variant: button.2,
        button_click: button.3,
        text_new,
        text_into_any,
        text_size,
        text_color,
        style_box,
    })
}

/// The avatar and the icon.
///
/// The avatar's constructor is the callee of the example avatar's function
/// that writes `0x3FF` over its shape and size bytes. The icon's
/// converter is the only small function naming `IconArt`; its value is `0x78`
/// bytes with the icon's id at `+0x70`.
pub fn pictures(ix: &Index) -> Result<Pictures> {
    let (avatar_into_any, avatar_size) = converter(
        ix,
        "mana_gpui::components::avatar::Avatar",
        "avatar converter",
    )?;
    // Several copies of the constructor exist, with different arguments. Take
    // the one the Appearance page's example avatar is built with: it is given
    // an empty id as `(pointer, length)`.
    let shape = |callee: u32| {
        let body = ix.decode(ix.func_starting(callee)?);
        body.iter()
            .find(|i| i.code() == Code::Mov_rm16_imm16 && i.immediate16() == 0x3FF)
            .and_then(field)
            .filter(|&d| d < u64::from(avatar_size))
            .map(|d| d as u32)
    };
    let new: BTreeSet<(u32, u32)> = loaders_of_text(ix, "Example avatar")
        .into_iter()
        .flat_map(|example| ix.callees_of(example))
        .filter_map(|callee| Some((callee, shape(callee)?)))
        .collect();
    let mut new = new.into_iter();
    let (Some((avatar_new, avatar_shape)), None) = (new.next(), new.next()) else {
        return Err(Error::Missing {
            what: "avatar constructor",
        });
    };

    // The same function then builds the picture from a `String` and hands it
    // to the avatar.
    let in_example: BTreeSet<u32> = loaders_of_text(ix, "Example avatar")
        .into_iter()
        .flat_map(|example| ix.callees_of(example))
        .collect();
    let only = |what: &'static str, matches: &dyn Fn(&[Instruction]) -> bool| {
        let mut found = in_example.iter().copied().filter(|&callee| {
            ix.func_starting(callee)
                .is_some_and(|f| matches(&ix.decode(f)))
        });
        match (found.next(), found.next()) {
            (Some(one), None) => Ok(one),
            _ => Err(Error::Missing { what }),
        }
    };
    // Small, and tags its argument as variant 5 of the picture's source.
    let avatar_media = only("avatar picture", &|body| {
        body.len() < 20
            && body
                .iter()
                .any(|i| i.code() == Code::Mov_rm64_imm32 && i.immediate32() == 5)
    })?;
    // Stores the picture at `+0x108` and copies the avatar out.
    let avatar_set_media = only("avatar picture setter", &|body| {
        body.iter().any(|i| {
            i.code() == Code::Mov_r32_imm32
                && i.op0_register() == Register::R8D
                && i.immediate32() == avatar_size
        }) && body
            .iter()
            .any(|i| i.code() == Code::Mov_rm64_r64 && field(i) == Some(0x108))
    })?;

    let mut icons = BTreeSet::new();
    for at in ix.find_data(b"mana_gpui::components::icon::IconArt") {
        for f in ix.loaders(at) {
            let reads_id = f.end - f.start < CONVERTER
                && ix
                    .decode(f)
                    .iter()
                    .any(|i| i.memory_base() == Register::RDX && i.memory_displacement64() == 0x70);
            if reads_id {
                icons.insert(f.start);
            }
        }
    }
    let mut icons = icons.into_iter();
    let (Some(icon_into_any), None) = (icons.next(), icons.next()) else {
        return Err(Error::Missing {
            what: "icon converter",
        });
    };
    let icon_paint = icon_paint(ix)?;
    Ok(Pictures {
        avatar_new,
        avatar_into_any,
        avatar_size,
        avatar_shape,
        avatar_media,
        avatar_set_media,
        icon_into_any,
        icon_paint,
    })
}

/// The icon's paint: of the functions Mana's `components\icon.rs` panics
/// from, the one that reads the art's icon id (a word at `+0x70`) and its
/// scale (at `+0x68`).
fn icon_paint(ix: &Index) -> Result<u32> {
    let mut found = BTreeSet::new();
    for f in ix.source("mana-gpui/src\\components\\icon.rs") {
        let body = ix.decode(f);
        let id = body
            .iter()
            .any(|i| i.code() == Code::Movzx_r32_rm16 && i.memory_displacement64() == 0x70);
        let scale = body.iter().any(|i| i.memory_displacement64() == 0x68);
        if id && scale {
            found.insert(f.start);
        }
    }
    let mut found = found.into_iter();
    match (found.next(), found.next()) {
        (Some(paint), None) => Ok(paint),
        _ => Err(Error::Missing { what: "icon paint" }),
    }
}

/// The small function that names `type_name` and copies the whole value with
/// a fixed length.
fn converter(ix: &Index, type_name: &str, what: &'static str) -> Result<(u32, u32)> {
    let mut found = BTreeSet::new();
    for at in ix.find_data(type_name.as_bytes()) {
        for f in ix.loaders(at) {
            if f.end - f.start >= CONVERTER {
                continue;
            }
            let size = ix.decode(f).iter().find_map(|i| {
                (i.code() == Code::Mov_r32_imm32 && i.op0_register() == Register::R8D)
                    .then(|| i.immediate32())
            });
            if let Some(size) = size {
                found.insert((f.start, size));
            }
        }
    }
    let mut found = found.into_iter();
    match (found.next(), found.next()) {
        (Some(one), None) => Ok(one),
        (None, _) => Err(Error::Missing { what }),
        (Some(_), Some(_)) => Err(Error::Ambiguous {
            what,
            count: 2 + found.count(),
        }),
    }
}

/// A store's memory operand, when it is not on the stack.
fn field(i: &Instruction) -> Option<u64> {
    (i.op0_kind() == OpKind::Memory
        && i.memory_base() != Register::RSP
        && i.memory_base() != Register::RBP)
        .then(|| i.memory_displacement64())
}

/// `(new, icon offset, variant offset, click offset)`.
fn button(ix: &Index, size: u32) -> Result<(u32, u32, u32, u32)> {
    const ID: &str = "data-harvest-cancel";
    let what = "button in the data request page";
    let ids = ix.find_data(ID.as_bytes());
    for page in loaders_of_text(ix, ID) {
        let code = ix.decode(page);
        let Some(at) = code
            .iter()
            .position(|i| ip_rel_target(i).is_some_and(|t| ids.contains(&t)))
        else {
            continue;
        };
        let mut after = code[at..].iter();
        let Some(new) = after.find_map(direct_call) else {
            continue;
        };
        let body = ix
            .func_starting(new)
            .map(|f| ix.decode(f))
            .unwrap_or_default();
        // The two icon slots start empty: `or word [out+X], -1`.
        let icon = body
            .iter()
            .filter(|i| i.code() == Code::Or_rm16_imm8)
            .filter_map(field)
            .filter(|&d| d < u64::from(size))
            .max();
        let variant = after.clone().take(8).find_map(|i| {
            (i.code() == Code::Mov_rm8_r8)
                .then(|| field(i))
                .flatten()
                .filter(|&d| d > 0x300 && d < u64::from(size))
        });
        let click = after.filter_map(direct_call).take(4).find_map(|callee| {
            let body = ix.func_starting(callee).map(|f| ix.decode(f))?;
            stored_pair(&body, 0x200..u64::from(size))
        });
        if let (Some(icon), Some(variant), Some(click)) = (icon, variant, click) {
            return Ok((new, icon as u32, variant as u32, click));
        }
    }
    Err(Error::Missing { what })
}

/// `(new, colour offset)`.
fn text(ix: &Index, into_any: u32, size: u32) -> Result<(u32, u32)> {
    let mut callees = BTreeSet::new();
    for user in ix.callers(into_any) {
        callees.extend(ix.callees_of(user));
    }
    let mut ranked: Vec<u32> = callees.into_iter().collect();
    ranked.sort_by_key(|&c| std::cmp::Reverse(ix.calls_to(c).len()));
    for callee in ranked {
        let Some(f) = ix.func_starting(callee) else {
            continue;
        };
        let body = ix.decode(f);
        // It moves a font list of this size into the value with `memcpy`.
        let copies = body.iter().any(|i| {
            i.code() == Code::Mov_r32_imm32
                && i.op0_register() == Register::R8D
                && i.immediate32() < size
                && i.immediate32() > 0x200
        });
        let variant = body
            .iter()
            .any(|i| i.code() == Code::Mov_rm16_r16 && field(i).is_some());
        let color = body.iter().find_map(|i| {
            (i.code() == Code::Mov_rm32_imm32 && i.immediate32() == 0)
                .then(|| field(i))
                .flatten()
                .filter(|&d| d > 0x200 && d < u64::from(size))
        });
        if let (true, true, Some(color)) = (copies, variant, color) {
            return Ok((callee, color as u32));
        }
    }
    Err(Error::Missing {
        what: "text constructor",
    })
}

/// What a `Div` needs for a hover style.
#[derive(Clone, Copy, Debug)]
pub struct Styles {
    /// `__rust_alloc(size, align) -> *mut u8`: GPUI frees the boxes it drops
    /// with the matching `__rust_dealloc`.
    pub alloc: u32,
    /// A `StyleRefinement`, as `Interactivity::default` boxes it.
    pub style_size: u32,
    /// `Option<Box<StyleRefinement>>` in an `Interactivity`.
    pub hover_style: u32,
}

/// The allocator, the style size and the hover slot.
///
/// - `Div::new` boxes its `Interactivity` with `mov ecx,size; mov edx,8;
///   call __rust_alloc`, then calls `Interactivity::default` on it.
/// - That boxes the base style the same way and stores it at `style_box`.
/// - `Interactivity`'s drop glue frees its boxed styles in GPUI's declaration
///   order: `base_style`, `focus_style`, `in_focus_style`,
///   `focus_visible_style`, `hover_style`, `group_hover_style` (whose box lies
///   elsewhere), `active_style`. The four optional boxes after the base sit
///   side by side; `active_style` follows the hover slot.
pub fn styles(ix: &Index, div_new: u32, style_box: u32) -> Result<Styles> {
    let new = ix.decode(ix.func_starting(div_new).ok_or(Error::Missing {
        what: "Div::new body",
    })?);
    let (alloc, _, at) = boxed(&new, None).ok_or(Error::Missing {
        what: "Div::new allocation",
    })?;
    let default = new[at + 1..]
        .iter()
        .find_map(direct_call)
        .ok_or(Error::Missing {
            what: "Interactivity::default",
        })?;
    let default = ix.decode(ix.func_starting(default).ok_or(Error::Missing {
        what: "Interactivity::default body",
    })?);
    let (_, style_size, _) = boxed(&default, Some(alloc)).ok_or(Error::Missing {
        what: "StyleRefinement allocation",
    })?;
    let stores_base = default
        .iter()
        .any(|i| i.code() == Code::Mov_rm64_r64 && field(i) == Some(u64::from(style_box)));
    if !stores_base {
        return Err(Error::Missing {
            what: "Interactivity base style store",
        });
    }

    // The boxed-style drop: what the style setters call on the old box
    // before storing a new one.
    let mut drops = BTreeSet::new();
    for f in ix.callers(alloc) {
        let code = ix.decode(f);
        let Some((_, size, at)) = boxed(&code, Some(alloc)) else {
            continue;
        };
        if size != style_size {
            continue;
        }
        if let Some((_, callee)) = freed(&code[at..]).next() {
            drops.insert(callee);
        }
    }

    let mut found = BTreeSet::new();
    for drop in drops {
        for f in ix.callers(drop) {
            let code = ix.decode(f);
            let slots: Vec<u64> = freed(&code)
                .filter(|&(_, callee)| callee == drop)
                .map(|(slot, _)| slot)
                .collect();
            let Some(base) = slots.iter().position(|&s| s == u64::from(style_box)) else {
                continue;
            };
            let s = &slots[base..];
            let side_by_side = s.len() >= 7
                && (1..4).all(|k| s[k + 1] == s[k] + 8)
                && s[1] > s[0]
                && s[5] != s[4] + 8
                && s[6] == s[4] + 8;
            if side_by_side {
                found.insert(s[4] as u32);
            }
        }
    }
    let mut found = found.into_iter();
    match (found.next(), found.next()) {
        (Some(hover_style), None) => Ok(Styles {
            alloc,
            style_size,
            hover_style,
        }),
        (None, _) => Err(Error::Missing {
            what: "Interactivity hover style",
        }),
        (Some(_), Some(_)) => Err(Error::Ambiguous {
            what: "Interactivity hover style",
            count: 2 + found.count(),
        }),
    }
}

/// The first `mov ecx,size; mov edx,8; call alloc`: `(alloc, size, index of
/// the call)`. With `alloc` given, only calls to it count.
fn boxed(code: &[Instruction], alloc: Option<u32>) -> Option<(u32, u32, usize)> {
    code.windows(3).enumerate().find_map(|(n, w)| {
        let size = (w[0].code() == Code::Mov_r32_imm32 && w[0].op0_register() == Register::ECX)
            .then(|| w[0].immediate32())?;
        let align = w[1].code() == Code::Mov_r32_imm32
            && w[1].op0_register() == Register::EDX
            && w[1].immediate32() == 8;
        let callee = direct_call(&w[2])?;
        (align && size >= 0x100 && alloc.is_none_or(|a| a == callee)).then_some((
            callee,
            size,
            n + 2,
        ))
    })
}

/// `(slot, callee)` for each call whose `rcx` was just loaded from a field:
/// `mov rcx,[reg+slot]`, an optional null test, then the call.
fn freed(code: &[Instruction]) -> impl Iterator<Item = (u64, u32)> + '_ {
    code.iter().enumerate().filter_map(|(n, i)| {
        let callee = direct_call(i)?;
        let load = code[n.saturating_sub(3)..n].iter().rev().find(|i| {
            i.code() == Code::Mov_r64_rm64
                && i.op0_register() == Register::RCX
                && i.op1_kind() == OpKind::Memory
        })?;
        (load.memory_base() != Register::RSP && load.memory_base() != Register::RBP)
            .then(|| (load.memory_displacement64(), callee))
    })
}

/// The offset `X` in `mov rax,[rax+X]; mov byte [rax+field],1`.
fn style_box_at(ix: &Index, setter: u32, at: u64) -> Option<u32> {
    let f: Func = ix.func_starting(setter)?;
    let code = ix.decode(f);
    code.windows(2).find_map(|w| {
        (w[0].code() == Code::Mov_r64_rm64
            && w[1].code() == Code::Mov_rm8_imm8
            && field(&w[1]) == Some(at))
        .then(|| w[0].memory_displacement64() as u32)
    })
}

fn style_box(ix: &Index, setter: u32, at: u64) -> Result<u32> {
    style_box_at(ix, setter, at).ok_or(Error::Missing {
        what: "Div style layout",
    })
}

/// Discord's palette: a table of `(name: &str, colour: u32)` entries, 0x18
/// bytes each, `NEUTRAL_1` to `YELLOW_NEW_99`. Returns its start and length.
/// Phoenix's built-in themes, embedded as JSON objects of Discord's colour
/// tokens, `"name": "#rrggbbaa"`, in name order: the order of the theme
/// struct's colours. Returns where the first object's first name starts
/// and how many tokens it holds.
pub fn tokens(ix: &Index) -> Result<(u32, u32)> {
    const FIRST: &[u8] = b"\"activity-timebar-progress-background\": \"#";
    const MOST: usize = 0x20000;
    let missing = || Error::Missing { what: "tokens" };
    for at in ix.find_data(FIRST) {
        let mut len = MOST;
        let text = loop {
            if let Some(t) = ix.image.read(at, len) {
                break Some(t);
            }
            len /= 2;
            if len < 0x1000 {
                break None;
            }
        };
        let Some(text) = text else { continue };
        let count = rustcord_shared::tokens::parse(text).len();
        if count >= 500 {
            return Ok((at, count as u32));
        }
    }
    Err(missing())
}

pub fn palette(ix: &Index) -> Result<(u32, u32)> {
    const ENTRY: u32 = 0x18;
    let missing = || Error::Missing { what: "palette" };
    // A name in the table: capitals and underscores, then the step.
    let entry_at = |slot: u32| -> Option<()> {
        let name = ix.read_pointer(slot)?;
        let len = u64::from_le_bytes(ix.image.read(slot + 8, 8)?.try_into().ok()?);
        if !(4..=24).contains(&len) {
            return None;
        }
        let text = ix.image.read(name, len as usize)?;
        let (head, step) = text.split_at(text.iter().rposition(|&b| b == b'_')? + 1);
        let named = head.iter().all(|&b| b.is_ascii_uppercase() || b == b'_');
        (named && !step.is_empty() && step.iter().all(u8::is_ascii_digit)).then_some(())
    };
    let mut found = BTreeSet::new();
    for name in ix.find_data(b"NEUTRAL_1") {
        for slot in ix.pointers_to(name) {
            if entry_at(slot).is_none() {
                continue;
            }
            let mut start = slot;
            while start >= ENTRY && entry_at(start - ENTRY).is_some() {
                start -= ENTRY;
            }
            let mut end = slot;
            while entry_at(end).is_some() {
                end += ENTRY;
            }
            found.insert((start, (end - start) / ENTRY));
        }
    }
    found
        .into_iter()
        .max_by_key(|&(_, len)| len)
        .filter(|&(_, len)| len >= 500)
        .ok_or_else(missing)
}
