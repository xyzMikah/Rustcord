//! Discord's switch, read off the Developer Mode row in `host::section`.
//!
//! The row builds, in order:
//!
//! - `new(out: *mut Switch, id, id_len, checked: bool)`, called right after
//!   the `set-devmode` id is loaded;
//! - `label(out, switch, text: *mut SharedString)`;
//! - `description(out, switch, text: *mut String)`;
//! - a change handler, stored as an `Rc<dyn Fn(bool, &mut Window, &mut App)>`
//!   inside the switch;
//! - `row(out: *mut Div, switch) -> *mut Div`: the switch with its spacing.

use iced_x86::{Code, Instruction, OpKind, Register};

use super::settings::loaders_of_text;
use crate::error::{Error, Result};
use crate::image::Func;
use crate::index::{Index, direct_call, ip_rel_target};

#[derive(Clone, Copy, Debug)]
pub struct Switch {
    pub new: u32,
    pub label: u32,
    pub description: u32,
    pub row: u32,
    /// Offset of the handler's `Rc` pointer; its vtable follows.
    pub handler: u32,
}

/// Bytes of a `Switch` value, and of the part its builders copy separately.
const SIZE: u32 = 0x258;
const INNER: u32 = 0x1E8;
/// Calls looked at after `new`.
const REACH: usize = 20;

pub fn switch(ix: &Index, section: Func) -> Result<Switch> {
    const WHAT: &str = "switch in the Developer Mode row";
    if !loaders_of_text(ix, "set-devmode").contains(&section) {
        return Err(Error::Missing { what: WHAT });
    }
    let ids = ix.find_data(b"set-devmode");
    let code = ix.decode(section);
    let anchor = code
        .iter()
        .position(|i| ip_rel_target(i).is_some_and(|t| ids.contains(&t)))
        .ok_or(Error::Missing { what: WHAT })?;
    let mut calls = code[anchor..].iter().filter_map(direct_call).take(REACH);
    let new = calls.next().ok_or(Error::Missing { what: WHAT })?;

    let mut builders = Vec::new();
    let mut handler = None;
    let mut row = None;
    for callee in calls {
        let body = ix
            .func_starting(callee)
            .map(|f| ix.decode(f))
            .unwrap_or_default();
        if copies(&body, INNER) && copies(&body, SIZE) {
            builders.push(callee);
        } else if handler.is_none() {
            handler = stored_pair(&body, u64::from(INNER)..u64::from(SIZE));
        } else if copies(&body, SIZE) {
            row = Some(callee);
            break;
        }
    }
    match (builders.as_slice(), handler, row) {
        (&[label, description], Some(handler), Some(row)) => Ok(Switch {
            new,
            label,
            description,
            row,
            handler,
        }),
        ([_, _], None, _) => Err(Error::Missing {
            what: "switch change handler",
        }),
        ([_, _], _, None) => Err(Error::Missing { what: "switch row" }),
        _ => Err(Error::Ambiguous {
            what: "switch label and description",
            count: builders.len(),
        }),
    }
}

/// `mov ecx, size`: the count of a `rep movsb`.
fn copies(code: &[Instruction], size: u32) -> bool {
    code.iter().any(|i| {
        i.code() == Code::Mov_r32_imm32
            && i.op0_register() == Register::ECX
            && i.immediate32() == size
    })
}

/// The offset, within `fields`, of two adjacent 8-byte stores into a value,
/// the second of a static address: an `Rc` and its vtable.
pub(super) fn stored_pair(code: &[Instruction], fields: std::ops::Range<u64>) -> Option<u32> {
    let store = |i: &Instruction| {
        (i.code() == Code::Mov_rm64_r64
            && i.op0_kind() == OpKind::Memory
            && i.memory_base() != Register::RSP
            && i.memory_base() != Register::RBP
            && fields.contains(&i.memory_displacement64()))
        .then(|| (i.memory_base(), i.memory_displacement64() as u32))
    };
    code.windows(3).find_map(|w| {
        let (base, at) = store(&w[0])?;
        let lea = w[1].code() == Code::Lea_r64_m && w[1].is_ip_rel_memory_operand();
        (lea && store(&w[2]) == Some((base, at + 8))).then_some(at)
    })
}
