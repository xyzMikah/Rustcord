//! Your own deletes. "Delete Message" (`client\ops\messages.rs`, the op at
//! 0x6899485) first takes the message out of the cache itself, before the
//! request: 0xb6fdeb0 `(client, a, b, &mut slot) -> (removed, saved)` in
//! rax:rdx. When the server answers, 0xa06a354 finishes or undoes it with
//! that pair. Its "nothing removed" answer is `(0, _)`, after dropping
//! `slot`, which the op always passes empty (-1).
//!
//! For a logged message, nothing is removed here: the message stays, and the
//! gateway's MESSAGE_DELETE then marks it as anyone else's.
//!
//! The pair comes back in rax:rdx, so the hook is a small stub that asks
//! `rc_ml_keep_local` and either answers `(0, 0)` or jumps to the original.

use core::sync::atomic::{AtomicUsize, Ordering::Relaxed};

use rustcord_hook::Detour;
use rustcord_shared::log as rlog;

const LOCAL_DELETE: (usize, &[u8]) = (
    0xb6fdeb0,
    &[
        0x55, 0x41, 0x57, 0x41, 0x56, 0x41, 0x55, 0x41, 0x54, 0x56, 0x57, 0x53, 0x48, 0x81, 0xec,
        0x28, 0x0a, 0x00, 0x00,
    ],
);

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

pub fn install(base: usize) {
    let (rva, head) = LOCAL_DELETE;
    // SAFETY: inside the image's code section.
    let found = unsafe { core::slice::from_raw_parts((base + rva) as *const u8, head.len()) };
    if found != head {
        rlog::append_loader("event=messagelogger.own_skip reason=bytes");
        return;
    }
    // SAFETY: a function start, checked above; Phoenix is suspended.
    match unsafe { Detour::install(base + rva, rc_ml_local_stub as *const () as usize) } {
        Ok(d) => {
            RC_ML_LOCAL_NEXT.store(d.trampoline, Relaxed);
            core::mem::forget(d);
            rlog::append_loader("event=messagelogger.own_ok");
        }
        Err(e) => rlog::append_loader(&format!("event=messagelogger.own_fail error={e}")),
    }
}

/// Whether to keep the message: the stub's question, with the op's second
/// and third arguments (the channel and the message, in some order).
#[unsafe(no_mangle)]
extern "C" fn rc_ml_keep_local(a: u64, b: u64) -> bool {
    super::guarded(|| {
        let keep = super::keeps_own(a) || super::keeps_own(b);
        rlog::append_loader(&format!("event=messagelogger.own a={a} b={b} keep={keep}"));
        keep
    })
    .unwrap_or(false)
}
