//! Detours and byte patches applied to this test process.
#![cfg(windows)]

use std::hint::black_box;
use std::sync::atomic::{AtomicUsize, Ordering};

use rustcord_hook::{BytePatch, Detour};

#[inline(never)]
extern "C" fn target(a: u64, b: u64) -> u64 {
    // Enough work that the function is well over 5 bytes at any opt level.
    let mut x = black_box(a);
    for _ in 0..black_box(3) {
        x = x.wrapping_mul(31).wrapping_add(black_box(b));
    }
    x
}

static ORIGINAL: AtomicUsize = AtomicUsize::new(0);

extern "C" fn hook(a: u64, b: u64) -> u64 {
    let original: extern "C" fn(u64, u64) -> u64 =
        unsafe { std::mem::transmute(ORIGINAL.load(Ordering::SeqCst)) };
    original(a, b) + 1_000_000
}

fn call(f: extern "C" fn(u64, u64) -> u64, a: u64, b: u64) -> u64 {
    black_box(f)(a, b)
}

#[test]
fn detour_redirects_and_trampoline_calls_original() {
    let expected = call(target, 2, 5);

    type F = extern "C" fn(u64, u64) -> u64;
    let (t, h) = (target as F as usize, hook as F as usize);
    let d = unsafe { Detour::install(t, h) }.expect("install");
    ORIGINAL.store(d.trampoline, Ordering::SeqCst);
    assert_eq!(call(target, 2, 5), expected + 1_000_000, "hook not reached");

    unsafe { d.uninstall() }.expect("uninstall");
    assert_eq!(call(target, 2, 5), expected, "original not restored");
}

#[test]
fn byte_patch_checks_expected_bytes() {
    let buf = Box::leak(Box::new([0x10u8, 0x20, 0x30]));
    let at = buf.as_ptr() as usize;

    let wrong = unsafe { BytePatch::apply(at, &[0x99], &[0x00]) };
    assert!(wrong.is_err());
    assert_eq!(buf[0], 0x10);

    let p = unsafe { BytePatch::apply(at + 1, &[0x20], &[0x1F]) }.expect("patch");
    assert_eq!(buf[1], 0x1F);
    unsafe { p.revert() }.expect("revert");
    assert_eq!(buf[1], 0x20);
}
