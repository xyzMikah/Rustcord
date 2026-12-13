//! In-process code patching for the loader: verified byte patches and x64
//! function detours.
//!
//! A detour overwrites the target's first whole instructions (at least 5
//! bytes) with `jmp rel32` to a relay placed within ±2 GiB, which jumps to the
//! hook. The stolen instructions are re-encoded into a trampoline next to the
//! relay (so RIP-relative operands still reach), followed by a jump back. The
//! trampoline is called as the original function.
//!
//! Install hooks only while no other thread can run the target: the loader
//! does this from `DllMain` while Phoenix is still suspended.

#[cfg(windows)]
mod iat;
#[cfg(windows)]
mod mem;
pub mod plan;
#[cfg(windows)]
mod remote;
#[cfg(windows)]
mod win;

#[cfg(windows)]
pub use iat::replace_import;
#[cfg(windows)]
pub use remote::{InjectError, load_library};
#[cfg(windows)]
pub use win::{BytePatch, Detour};

#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error("the target ends before 5 bytes; too short to detour")]
    TooShort,
    #[error("undecodable instruction at {0:#x}")]
    Undecodable(u64),
    #[error("instruction at {0:#x} branches into the patched bytes")]
    BranchIntoPatch(u64),
    #[error("could not relocate the stolen instructions: {0}")]
    Relocate(String),
    #[error("no free memory within ±2 GiB of {0:#x}")]
    NoNearMemory(usize),
    #[error("expected {expected:02x?} at {at:#x}, found {found:02x?}")]
    Mismatch {
        at: usize,
        expected: Vec<u8>,
        found: Vec<u8>,
    },
    #[error("memory protection change failed at {at:#x} (Windows error {code})")]
    Protect { at: usize, code: u32 },
}
