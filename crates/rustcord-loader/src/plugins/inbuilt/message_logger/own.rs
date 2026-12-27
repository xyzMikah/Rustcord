//! Your own deletes. "Delete Message" (`client\ops\messages.rs`) first takes
//! the message out of the cache itself, before the request: a function
//! `(client, a, b, &mut slot) -> (removed, saved)` in rax:rdx. When the
//! server answers, Phoenix finishes or undoes it with that pair. Its "nothing removed" answer is `(0, _)`, after dropping
//! `slot`, which the op always passes empty (-1).
//!
//! For a logged message, nothing is removed here: the message stays, and the
//! gateway's MESSAGE_DELETE then marks it as anyone else's.
//!
//! The pair comes back in rax:rdx, so the hook is a small stub that asks
//! `rc_ml_keep_local` and either answers `(0, 0)` or jumps to the original.

use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use rustcord_shared::anchors::Anchors;
use rustcord_shared::log as rlog;

use crate::health;

#[unsafe(no_mangle)]
static RC_ML_LOCAL_NEXT: AtomicUsize = AtomicUsize::new(0);

core::arch::global_asm!(
    ".globl rc_ml_local_stub",
    "rc_ml_local_stub:",
    "push rcx",
    "push rdx",
    "push r8",
    "push r9",
    "sub rsp, 0x28",
    "mov rcx, rdx",
    "mov rdx, r8",
    "call rc_ml_keep_local",
    "add rsp, 0x28",
    "pop r9",
    "pop r8",
    "pop rdx",
    "pop rcx",
    "test al, al",
    "jnz 2f",
    "jmp qword ptr [rip + RC_ML_LOCAL_NEXT]",
    "2:",
    "xor eax, eax",
    "xor edx, edx",
    "ret",
);

unsafe extern "C" {
    fn rc_ml_local_stub();
}

pub fn install(base: usize, a: &Anchors) {
    const NAME: &str = "MessageLogger (your own deletes)";
    const WHAT: &str = "own message delete";
    let Some(rva) = health::need(NAME, WHAT, a.plugins.own_delete) else {
        return;
    };
    // SAFETY: the function's start, found in this exact file; Phoenix is
    // suspended.
    let next = unsafe { health::hook(NAME, WHAT, base + rva, rc_ml_local_stub as *const () as usize) };
    if let Some(next) = next {
        RC_ML_LOCAL_NEXT.store(next, Relaxed);
        rlog::append_loader("event=messagelogger.own_ok");
    }
}

/// Whether to keep the message: the stub's question, with the op's second
/// and third arguments (the channel and the message, in some order).
#[unsafe(no_mangle)]
extern "C" fn rc_ml_keep_local(a: u64, b: u64) -> bool {
    super::guarded(|| {
        super::keeps_own(a) || super::keeps_own(b)
    })
    .unwrap_or(false)
}
