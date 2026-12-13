//! Discord's built-in Mana icons, by name.
//!
//! The icon set is a static table of fixed-size records whose second word is
//! the icon's name as `(ptr, len)`, for example `DoorExit` next to
//! `icons/DoorExit.svg`. A sidebar row takes an icon as the record's index.

use crate::error::{Error, Result};
use crate::index::Index;
use crate::locate::text_at;

const ANCHOR: &str = "DoorExit";
const LONGEST_NAME: u64 = 64;

#[derive(Clone, Debug)]
pub struct Icons {
    pub table: u32,
    pub stride: u32,
    pub names: Vec<String>,
}

impl Icons {
    #[must_use]
    pub fn id(&self, name: &str) -> Option<u16> {
        self.names
            .iter()
            .position(|n| n == name)
            .and_then(|i| u16::try_from(i).ok())
    }
}

/// The name in the record whose name slot is `slot`.
fn name_at(ix: &Index, slot: u32) -> Option<String> {
    let ptr = ix.read_pointer(slot)?;
    let len = u64::from_le_bytes(ix.image.read(slot + 8, 8)?.try_into().ok()?);
    if len == 0 || len > LONGEST_NAME {
        return None;
    }
    let text = text_at(ix, ptr, len as usize)?;
    text.bytes()
        .all(|b| b.is_ascii_alphanumeric())
        .then_some(text)
}

/// Finds the table through the `DoorExit` record and checks that its index is
/// `logout_icon`, the icon Log Out's row passes.
pub fn icons(ix: &Index, logout_icon: Option<u16>) -> Result<Icons> {
    let mut tables = Vec::new();
    for at in ix.find_data(ANCHOR.as_bytes()) {
        for slot in ix.pointers_to(at) {
            if name_at(ix, slot).as_deref() != Some(ANCHOR) {
                continue;
            }
            let Some(stride) = (0x18..=0x100)
                .step_by(8)
                .find(|&s| name_at(ix, slot - s).is_some() && name_at(ix, slot + s).is_some())
            else {
                continue;
            };
            let mut first = slot;
            while first >= stride && name_at(ix, first - stride).is_some() {
                first -= stride;
            }
            let mut names = Vec::new();
            let mut s = first;
            while let Some(n) = name_at(ix, s) {
                names.push(n);
                s += stride;
            }
            let index = (slot - first) / stride;
            if logout_icon.is_none_or(|id| u32::from(id) == index) {
                tables.push(Icons {
                    table: first - 8,
                    stride,
                    names,
                });
            }
        }
    }
    match tables.len() {
        1 => Ok(tables.remove(0)),
        0 => Err(Error::Missing {
            what: "Mana icon table",
        }),
        count => Err(Error::Ambiguous {
            what: "Mana icon table",
            count,
        }),
    }
}
