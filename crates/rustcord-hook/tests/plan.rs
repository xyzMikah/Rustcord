use iced_x86::{Decoder, DecoderOptions, Mnemonic};
use rustcord_hook::Error;
use rustcord_hook::plan::{jmp_abs, jmp_rel32, plan};

const TARGET: u64 = 0x1_4000_1000;
const TRAMPOLINE: u64 = 0x1_4001_0010;

fn padded(code: &[u8]) -> Vec<u8> {
    let mut v = code.to_vec();
    v.resize(32, 0xCC);
    v
}

#[test]
fn steals_whole_instructions_and_jumps_back() {
    // push rbp; mov rbp,rsp; sub rsp,20h; ...
    let code = padded(&[0x55, 0x48, 0x89, 0xE5, 0x48, 0x83, 0xEC, 0x20]);
    let p = plan(&code, TARGET, TRAMPOLINE).unwrap();
    assert_eq!(p.stolen, 8);
    assert_eq!(&p.trampoline[..8], &code[..8]);
    assert_eq!(&p.trampoline[8..], &jmp_abs(TARGET + 8));
}

#[test]
fn relocates_rip_relative_operands() {
    // lea rax, [rip+100h]
    let code = padded(&[0x48, 0x8D, 0x05, 0x00, 0x01, 0x00, 0x00]);
    let want = TARGET + 7 + 0x100;
    let p = plan(&code, TARGET, TRAMPOLINE).unwrap();
    assert_eq!(p.stolen, 7);
    let i = Decoder::with_ip(64, &p.trampoline, TRAMPOLINE, DecoderOptions::NONE).decode();
    assert_eq!(i.mnemonic(), Mnemonic::Lea);
    assert_eq!(i.ip_rel_memory_address(), want);
}

#[test]
fn refuses_functions_that_return_early() {
    // xor eax,eax; ret
    let code = padded(&[0x31, 0xC0, 0xC3]);
    assert!(matches!(
        plan(&code, TARGET, TRAMPOLINE),
        Err(Error::TooShort)
    ));
}

#[test]
fn refuses_branches_into_the_patch() {
    // jz +2 (lands at byte 4); nop x4; ret
    let code = padded(&[0x74, 0x02, 0x90, 0x90, 0x90, 0x90, 0xC3]);
    assert!(matches!(
        plan(&code, TARGET, TRAMPOLINE),
        Err(Error::BranchIntoPatch(_))
    ));
}

#[test]
fn rel32_jump_range() {
    let j = jmp_rel32(0x1000, 0x2000).unwrap();
    assert_eq!(j[0], 0xE9);
    assert_eq!(
        i32::from_le_bytes(j[1..].try_into().unwrap()),
        0x2000 - 0x1005
    );
    assert!(jmp_rel32(0, 0x1_0000_0000).is_none());
}
