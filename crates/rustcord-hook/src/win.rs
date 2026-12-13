//! Byte patches and detours applied to the current process.

use crate::plan::{self, JMP_ABS_LEN};
use crate::{Error, mem};

/// A verified in-place byte patch that can be undone.
#[derive(Debug)]
pub struct BytePatch {
    pub at: usize,
    pub original: Vec<u8>,
}

impl BytePatch {
    /// Writes `new` at `at` only if `expected` is there now.
    ///
    /// # Safety
    /// `at` must be mapped code that no thread executes during the write.
    pub unsafe fn apply(at: usize, expected: &[u8], new: &[u8]) -> Result<Self, Error> {
        assert_eq!(expected.len(), new.len(), "patch length mismatch");
        // SAFETY: forwarded from the caller.
        let found = unsafe { mem::read(at, expected.len()) };
        if found != expected {
            return Err(Error::Mismatch {
                at,
                expected: expected.to_vec(),
                found,
            });
        }
        // SAFETY: forwarded from the caller.
        unsafe { mem::write_code(at, new)? };
        Ok(Self {
            at,
            original: found,
        })
    }

    /// Restores the original bytes.
    ///
    /// # Safety
    /// As for [`BytePatch::apply`].
    pub unsafe fn revert(self) -> Result<(), Error> {
        // SAFETY: forwarded from the caller.
        unsafe { mem::write_code(self.at, &self.original) }
    }
}

/// An installed detour.
#[derive(Debug)]
pub struct Detour {
    pub target: usize,
    /// Call this as the original function.
    pub trampoline: usize,
    original: Vec<u8>,
}

/// Relay (14 bytes) then the trampoline, 16-byte aligned.
const BLOCK: usize = 0x100;
const TRAMPOLINE_AT: usize = 16;

impl Detour {
    /// Redirects `target` to `hook`.
    ///
    /// # Safety
    /// `target` must be the start of a function at least 32 bytes readable,
    /// `hook` must have the same ABI, and no thread may run the first bytes of
    /// `target` during the install.
    pub unsafe fn install(target: usize, hook: usize) -> Result<Self, Error> {
        let block = mem::alloc_near(target, BLOCK)?;
        let trampoline = block + TRAMPOLINE_AT;
        // SAFETY: forwarded from the caller.
        let head = unsafe { mem::read(target, 32) };
        let plan = plan::plan(&head, target as u64, trampoline as u64)?;
        if TRAMPOLINE_AT + plan.trampoline.len() > BLOCK {
            return Err(Error::Relocate("trampoline too large".into()));
        }

        // SAFETY: `block` is ours, committed read-write-execute.
        unsafe {
            let relay = plan::jmp_abs(hook as u64);
            core::ptr::copy_nonoverlapping(relay.as_ptr(), block as *mut u8, JMP_ABS_LEN);
            core::ptr::copy_nonoverlapping(
                plan.trampoline.as_ptr(),
                trampoline as *mut u8,
                plan.trampoline.len(),
            );
        }
        mem::seal(block, BLOCK);

        let jump =
            plan::jmp_rel32(target as u64, block as u64).ok_or(Error::NoNearMemory(target))?;
        let mut patch = vec![0xCC; plan.stolen];
        patch[..jump.len()].copy_from_slice(&jump);
        let original = head[..plan.stolen].to_vec();
        // SAFETY: forwarded from the caller.
        unsafe { mem::write_code(target, &patch)? };

        Ok(Self {
            target,
            trampoline,
            original,
        })
    }

    /// Puts the original bytes back. The relay block stays allocated, since a
    /// thread may still be returning through the trampoline.
    ///
    /// # Safety
    /// As for [`Detour::install`].
    pub unsafe fn uninstall(self) -> Result<(), Error> {
        // SAFETY: forwarded from the caller.
        unsafe { mem::write_code(self.target, &self.original) }
    }
}
