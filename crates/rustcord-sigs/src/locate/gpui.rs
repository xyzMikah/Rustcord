//! GPUI element builders Discord's settings pages call, which the Rustcord
//! pages reuse to build their own elements.
//!
//! Every builder here moves values: `fn(out: *mut T, input: *mut U, ..) -> *mut T`.
//! A `Div` is a fixed-size value (`div_size` bytes) and an `AnyElement` is 32
//! bytes.

use std::collections::HashMap;

use iced_x86::{Code, FlowControl, Instruction, Mnemonic, OpKind, Register};

use super::settings::loaders_of_text;
use crate::error::{Error, Result};
use crate::image::Func;
use crate::index::{Index, direct_call, ip_rel_target};

#[derive(Clone, Copy, Debug)]
pub struct Gpui {
    /// `fn(out: *mut Div, caller: &'static Location) -> *mut Div`.
    pub div_new: u32,
    /// `fn(out: *mut Div, div: *mut Div) -> *mut Div`: `display: flex`.
    pub div_flex: u32,
    /// As `div_flex`: `flex-direction: column`.
    pub div_flex_col: u32,
    /// `fn(out: *mut Div, div: *mut Div, child: *mut AnyElement) -> *mut Div`.
    pub div_child: u32,
    /// `fn(out: *mut AnyElement, div: *mut Div) -> *mut AnyElement`.
    pub div_into_any: u32,
    /// `fn(out: *mut AnyElement, text: *mut SharedString) -> *mut AnyElement`.
    pub str_into_any: u32,
    pub div_size: u32,
}

/// The builders, read off the Developer Mode row in `host::section` and off
/// how `Div::child` is fed.
///
/// - `Div::new` is `#[track_caller]`: the last call before the row's
///   `set-devmode` id that is passed a `Location` (`lea rdx, [loc]`). The two
///   calls after it are `flex` and `flex_col`, each copying `div_size` bytes.
/// - `Div::child` takes the `Div` and an `AnyElement` through a 32-byte
///   identity move, copies `div_size` bytes and is called hundreds of times.
/// - Its children come from two common converters: `Div::into_any_element`
///   (copies `div_size` bytes) and `SharedString::into_any_element` (drops
///   its string, comparing the tag with `0xff` (none) and `0x19` (`Arc`)).
pub fn gpui(ix: &Index, section: Func) -> Result<Gpui> {
    let (div_new, div_flex, div_flex_col) = div_chain(ix, section)?;
    let div_size = copy_size(ix, div_flex)
        .filter(|&s| copy_size(ix, div_flex_col) == Some(s))
        .ok_or(Error::Missing {
            what: "Div size (flex copies)",
        })?;
    let div_child = div_child(ix, div_size)?;
    let (div_into_any, str_into_any) = converters(ix, div_child, div_size)?;
    Ok(Gpui {
        div_new,
        div_flex,
        div_flex_col,
        div_child,
        div_into_any,
        str_into_any,
        div_size,
    })
}

fn div_chain(ix: &Index, section: Func) -> Result<(u32, u32, u32)> {
    const WHAT: &str = "Div::new before the Developer Mode row";
    let row = loaders_of_text(ix, "set-devmode");
    if !row.contains(&section) {
        return Err(Error::Missing {
            what: "Developer Mode row in host::section",
        });
    }
    let ids = ix.find_data(b"set-devmode");
    let code = ix.decode(section);
    let anchor = code
        .iter()
        .position(|i| ip_rel_target(i).is_some_and(|t| ids.contains(&t)))
        .ok_or(Error::Missing { what: WHAT })?;
    let calls: Vec<usize> = (0..anchor)
        .filter(|&n| direct_call(&code[n]).is_some())
        .collect();
    let new_at = calls
        .iter()
        .rposition(|&n| {
            code[n.saturating_sub(4)..n].iter().any(|i| {
                i.code() == Code::Lea_r64_m
                    && i.op0_register() == Register::RDX
                    && ip_rel_target(i).is_some_and(|t| is_location(ix, t))
            })
        })
        .ok_or(Error::Missing { what: WHAT })?;
    let pick = |k: usize| calls.get(new_at + k).and_then(|&n| direct_call(&code[n]));
    match (pick(0), pick(1), pick(2)) {
        (Some(a), Some(b), Some(c)) => Ok((a, b, c)),
        _ => Err(Error::Missing {
            what: "Div flex column after Div::new",
        }),
    }
}

/// A `core::panic::Location`: a `.rs` path `(ptr, len)`, then line and column.
fn is_location(ix: &Index, at: u32) -> bool {
    let Some(file) = ix.read_pointer(at) else {
        return false;
    };
    let Some(raw) = ix.image.read(at + 8, 16) else {
        return false;
    };
    let len = u64::from_le_bytes(raw[..8].try_into().unwrap());
    let line = u32::from_le_bytes(raw[8..12].try_into().unwrap());
    len > 3
        && len < 512
        && line > 0
        && ix
            .image
            .read(file + len as u32 - 3, 3)
            .is_some_and(|tail| tail == b".rs")
}

/// Follows `jmp target` thunks.
fn through_thunks(ix: &Index, mut rva: u32) -> u32 {
    for _ in 0..4 {
        let code = ix.decode_range(rva, rva + 16);
        match code.first() {
            Some(i)
                if i.flow_control() == FlowControl::UnconditionalBranch
                    && matches!(i.op0_kind(), OpKind::NearBranch64 | OpKind::NearBranch32) =>
            {
                rva = i.near_branch_target() as u32;
            }
            _ => break,
        }
    }
    rva
}

fn body(ix: &Index, rva: u32) -> Vec<Instruction> {
    let rva = through_thunks(ix, rva);
    ix.func_starting(rva)
        .map(|f| ix.decode(f))
        .unwrap_or_default()
}

/// The `r8d` length of the function's first `memcpy`-shaped call with a fixed
/// size (`mov r8d, imm; ... call`).
fn copy_size(ix: &Index, rva: u32) -> Option<u32> {
    let code = body(ix, rva);
    code.windows(3).find_map(|w| {
        let size = (w[0].code() == Code::Mov_r32_imm32 && w[0].op0_register() == Register::R8D)
            .then(|| w[0].immediate32())?;
        (size >= 0x40 && w[1..].iter().any(|i| direct_call(i).is_some())).then_some(size)
    })
}

/// `mov rax, rcx; movups xmm0,[rdx]; movups xmm1,[rdx+16]; movups ..; movups ..; ret`.
fn is_move32(ix: &Index, rva: u32) -> bool {
    let code = ix.decode_range(rva, rva + 24);
    code.len() >= 6
        && matches!(code[0].code(), Code::Mov_r64_rm64 | Code::Mov_rm64_r64)
        && code[0].op0_kind() == OpKind::Register
        && code[0].op0_register() == Register::RAX
        && code[0].op1_register() == Register::RCX
        && code[1..5].iter().all(|i| i.mnemonic() == Mnemonic::Movups)
        && code[5].mnemonic() == Mnemonic::Ret
}

fn div_child(ix: &Index, div_size: u32) -> Result<u32> {
    const SMALL: u32 = 0x80;
    let mut found = Vec::new();
    for &f in ix.funcs.iter().filter(|f| f.end - f.start <= SMALL) {
        let code = ix.decode(f);
        let callees: Vec<u32> = code.iter().filter_map(direct_call).collect();
        if callees.len() != 3 || !is_move32(ix, callees[0]) {
            continue;
        }
        let copies = code.iter().any(|i| {
            i.code() == Code::Mov_r32_imm32
                && i.op0_register() == Register::R8D
                && i.immediate32() == div_size
        });
        if copies {
            found.push(f.start);
        }
    }
    // Monomorphic copies differ in how many places use them; the generic
    // `child(impl IntoElement)` for `AnyElement` is by far the most used.
    found.sort_by_key(|&f| std::cmp::Reverse(ix.calls_to(f).len()));
    match found.as_slice() {
        [] => Err(Error::Missing { what: "Div::child" }),
        [only] => Ok(*only),
        [a, b, ..] if ix.calls_to(*a).len() >= 4 * ix.calls_to(*b).len() => Ok(*a),
        _ => Err(Error::Ambiguous {
            what: "Div::child",
            count: found.len(),
        }),
    }
}

/// The call writing to the slot passed as `r8` to `div_child` at `call`.
fn producer_of_r8(code: &[Instruction], call: usize) -> Option<u32> {
    const REACH: usize = 40;
    let r8 = code[call.saturating_sub(8)..call]
        .iter()
        .rev()
        .find(|i| i.op0_kind() == OpKind::Register && i.op0_register() == Register::R8)?;
    if r8.code() != Code::Lea_r64_m {
        return None;
    }
    let slot = (r8.memory_base(), r8.memory_displacement64());
    for k in (call.saturating_sub(REACH)..call).rev() {
        let Some(callee) = direct_call(&code[k]) else {
            continue;
        };
        let rcx = code[k.saturating_sub(8)..k]
            .iter()
            .rev()
            .find(|i| i.op0_kind() == OpKind::Register && i.op0_register() == Register::RCX)?;
        return (rcx.code() == Code::Lea_r64_m
            && (rcx.memory_base(), rcx.memory_displacement64()) == slot)
            .then_some(callee);
    }
    None
}

fn drops_shared_string(code: &[Instruction]) -> bool {
    let cmp8 = |v: u8| {
        code.iter().any(|i| {
            i.mnemonic() == Mnemonic::Cmp
                && i.op1_kind() == OpKind::Immediate8
                && i.immediate8() == v
        })
    };
    cmp8(0xFF) && cmp8(0x19)
}

fn converters(ix: &Index, div_child: u32, div_size: u32) -> Result<(u32, u32)> {
    let mut tally: HashMap<u32, usize> = HashMap::new();
    for f in ix.callers(div_child) {
        let code = ix.decode(f);
        for (n, _) in code
            .iter()
            .enumerate()
            .filter(|(_, i)| direct_call(i) == Some(div_child))
        {
            if let Some(p) = producer_of_r8(&code, n) {
                *tally.entry(p).or_default() += 1;
            }
        }
    }
    let mut ranked: Vec<(u32, usize)> = tally.into_iter().collect();
    ranked.sort_by_key(|&(f, n)| (std::cmp::Reverse(n), f));

    let mut div_into_any = ranked
        .iter()
        .map(|&(f, _)| f)
        .filter(|&f| copy_size(ix, f) == Some(div_size) && !drops_shared_string(&body(ix, f)));
    let mut str_into_any = ranked
        .iter()
        .map(|&(f, _)| f)
        .filter(|&f| drops_shared_string(&body(ix, f)) && copy_size(ix, f).is_none());
    let div_into_any = div_into_any.next().ok_or(Error::Missing {
        what: "Div::into_any_element",
    })?;
    let str_into_any = str_into_any.next().ok_or(Error::Missing {
        what: "SharedString::into_any_element",
    })?;
    Ok((div_into_any, str_into_any))
}
