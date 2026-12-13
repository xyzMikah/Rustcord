//! Per-anchor locators. Each returns one result or an error naming itself, so
//! a report can say exactly which anchors a build broke.
//!
//! Strategies were informed by reading Sunbird (EUPL-1.2) as a reference; no
//! code is shared.

pub mod controls;
pub mod dms;
pub mod gpui;
pub mod icons;
pub mod settings;
pub mod ui;
pub mod window;

use iced_x86::{Code, Instruction, OpKind, Register};

use crate::index::Index;

/// A string literal the code loads: `lea reg, [rip+ptr]` followed (within a
/// few instructions) by a store of its length.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Literal {
    pub rva: u32,
    pub text: String,
}

/// Reads `len` bytes at `rva` as UTF-8.
#[must_use]
pub fn text_at(ix: &Index, rva: u32, len: usize) -> Option<String> {
    let bytes = ix.image.read(rva, len)?;
    std::str::from_utf8(bytes).ok().map(str::to_owned)
}

/// The immediate of a `mov r/m, imm` or `mov r, imm` instruction.
#[must_use]
pub fn mov_imm(i: &Instruction) -> Option<u64> {
    if !matches!(
        i.code(),
        Code::Mov_rm64_imm32 | Code::Mov_rm32_imm32 | Code::Mov_r32_imm32 | Code::Mov_r64_imm64
    ) {
        return None;
    }
    match i.op1_kind() {
        OpKind::Immediate32to64 => Some(i.immediate32to64() as u64),
        OpKind::Immediate32 => Some(u64::from(i.immediate32())),
        OpKind::Immediate64 => Some(i.immediate64()),
        _ => None,
    }
}

/// `sub r32, imm8` / `add r32, -imm8`, as `(register, subtracted value)`.
#[must_use]
pub fn subtracts(i: &Instruction) -> Option<(Register, u64)> {
    if i.op0_kind() != OpKind::Register {
        return None;
    }
    let reg = i.op0_register().full_register();
    match i.code() {
        Code::Sub_rm32_imm8 | Code::Sub_rm64_imm8 | Code::Sub_rm32_imm32 => {
            Some((reg, i.immediate32to64() as u64 & 0xffff_ffff))
        }
        Code::Add_rm32_imm8 | Code::Add_rm64_imm8 => {
            let v = i.immediate32to64();
            (v < 0).then(|| (reg, v.unsigned_abs()))
        }
        // `lea eax, [rcx-9]`
        Code::Lea_r32_m | Code::Lea_r64_m
            if i.memory_index() == Register::None && i.memory_displacement64() as i64 > -256 =>
        {
            let d = i.memory_displacement64() as i64;
            (d < 0).then(|| (reg, d.unsigned_abs()))
        }
        _ => None,
    }
}

/// `cmp r32, imm`, as `(register, value)`.
#[must_use]
pub fn compares(i: &Instruction) -> Option<(Register, u64)> {
    match i.code() {
        Code::Cmp_rm32_imm8
        | Code::Cmp_rm8_imm8
        | Code::Cmp_rm32_imm32
        | Code::Cmp_AL_imm8
        | Code::Cmp_EAX_imm32 => (i.op0_kind() == OpKind::Register).then(|| {
            (
                i.op0_register().full_register(),
                i.immediate(1) & 0xffff_ffff,
            )
        }),
        _ => None,
    }
}
