//! Working out a detour without touching memory: which instructions to steal
//! and what the trampoline that replays them looks like.

use iced_x86::{
    BlockEncoder, BlockEncoderOptions, Decoder, DecoderOptions, FlowControl, Instruction,
    InstructionBlock,
};

use crate::Error;

/// `jmp rel32`, written at the target.
pub const JMP_REL32_LEN: usize = 5;
/// `jmp qword ptr [rip+0]` followed by the 8-byte destination.
pub const JMP_ABS_LEN: usize = 14;

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Plan {
    /// Bytes of whole instructions taken from the target (>= 5).
    pub stolen: usize,
    /// The stolen instructions re-encoded for `trampoline_ip`, then a jump back
    /// to `target_ip + stolen`.
    pub trampoline: Vec<u8>,
}

/// Plans a detour of the code at `target_ip` (`code` is its first bytes, at
/// least 32) with a trampoline placed at `trampoline_ip`.
///
/// Refuses targets whose first 5 bytes end the function (a `ret` or `jmp`
/// before the patch is complete), contain undecodable bytes, or branch back
/// into themselves.
pub fn plan(code: &[u8], target_ip: u64, trampoline_ip: u64) -> Result<Plan, Error> {
    let mut decoder = Decoder::with_ip(64, code, target_ip, DecoderOptions::NONE);
    let mut stolen = Vec::new();
    let mut len = 0usize;
    while len < JMP_REL32_LEN {
        if !decoder.can_decode() {
            return Err(Error::TooShort);
        }
        let i = decoder.decode();
        if i.is_invalid() {
            return Err(Error::Undecodable(i.ip()));
        }
        len += i.len();
        let ends = matches!(
            i.flow_control(),
            FlowControl::Return
                | FlowControl::UnconditionalBranch
                | FlowControl::IndirectBranch
                | FlowControl::Interrupt
                | FlowControl::Exception
        );
        stolen.push(i);
        if ends && len < JMP_REL32_LEN {
            return Err(Error::TooShort);
        }
    }

    let end = target_ip + len as u64;
    for i in &stolen {
        if is_near_branch(i) {
            let t = i.near_branch_target();
            if t > target_ip && t < end {
                return Err(Error::BranchIntoPatch(i.ip()));
            }
        }
    }

    let block = InstructionBlock::new(&stolen, trampoline_ip);
    let encoded = BlockEncoder::encode(64, block, BlockEncoderOptions::NONE)
        .map_err(|e| Error::Relocate(e.to_string()))?;
    let mut trampoline = encoded.code_buffer;
    trampoline.extend_from_slice(&jmp_abs(end));

    Ok(Plan {
        stolen: len,
        trampoline,
    })
}

fn is_near_branch(i: &Instruction) -> bool {
    matches!(
        i.flow_control(),
        FlowControl::ConditionalBranch | FlowControl::UnconditionalBranch | FlowControl::Call
    ) && matches!(
        i.op0_kind(),
        iced_x86::OpKind::NearBranch16
            | iced_x86::OpKind::NearBranch32
            | iced_x86::OpKind::NearBranch64
    )
}

/// `jmp qword ptr [rip+0]; dq dest`.
#[must_use]
pub fn jmp_abs(dest: u64) -> [u8; JMP_ABS_LEN] {
    let mut out = [0u8; JMP_ABS_LEN];
    out[..6].copy_from_slice(&[0xFF, 0x25, 0, 0, 0, 0]);
    out[6..].copy_from_slice(&dest.to_le_bytes());
    out
}

/// `jmp rel32` from `from` to `to`, or `None` if out of ±2 GiB.
#[must_use]
pub fn jmp_rel32(from: u64, to: u64) -> Option<[u8; JMP_REL32_LEN]> {
    let rel = i64::try_from(to).ok()? - i64::try_from(from + JMP_REL32_LEN as u64).ok()?;
    let rel = i32::try_from(rel).ok()?;
    let mut out = [0xE9, 0, 0, 0, 0];
    out[1..].copy_from_slice(&rel.to_le_bytes());
    Some(out)
}
