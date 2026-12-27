//! GPUI's Windows window procedure, for redrawing Phoenix on demand.
//!
//! GPUI's `Zed::Window` procedure accepts its private messages from
//! `WM_USER + 1` up only when `wParam` equals a value stored in the window's
//! state. The state is `*GetWindowLongPtrW(hwnd, GWLP_USERDATA)`, and the
//! value sits at a fixed offset in it. Which number asks for a redraw
//! (`WM_GPUI_FORCE_UPDATE_WINDOW`) changes between builds: `0x405` on
//! 2.0.101321, `0x404` on 2.0.102170.

use iced_x86::{Code, Instruction, Mnemonic, OpKind, Register};

use crate::error::{Error, Result, one};
use crate::index::{Index, direct_call, ip_rel_target};

/// GPUI's first private message, `WM_USER + 1`.
const FIRST_MESSAGE: u32 = 0x401;

#[derive(Clone, Copy, Debug)]
pub struct WindowProc {
    pub wndproc: u32,
    /// Offset of the message validation value in the window state.
    pub validation: u32,
    /// The message that redraws the window at once.
    pub redraw: u32,
}

/// The procedure is the code address stored 0x38 bytes below the class name
/// in the `WNDCLASSW` the registering function builds on its stack
/// (`lpfnWndProc` at 8, `lpszClassName` at 0x40).
pub fn window_proc(ix: &Index) -> Result<WindowProc> {
    let name: Vec<u8> = "Zed::Window\0"
        .encode_utf16()
        .flat_map(u16::to_le_bytes)
        .collect();
    let names = ix.find_data(&name);
    let mut procs = Vec::new();
    for &at in &names {
        for f in ix.loaders(at) {
            let code = ix.decode(f);
            procs.extend(class_proc(ix, &code, at));
        }
    }
    procs.sort_unstable();
    procs.dedup();
    let wndproc = one(procs, "Zed::Window procedure")?;
    let f = ix.func_starting(wndproc).ok_or(Error::Missing {
        what: "Zed::Window procedure body",
    })?;
    let code = ix.decode(f);
    let (validation, redraw) = messages(ix, &code)?;
    Ok(WindowProc {
        wndproc,
        validation,
        redraw,
    })
}

/// `lea r, [name]; mov [rsp+n], r` and `lea r, [code]; mov [rsp+n-0x38], r`.
fn class_proc(ix: &Index, code: &[Instruction], name: u32) -> Vec<u32> {
    let stores = |pred: &dyn Fn(u32) -> bool| -> Vec<(u32, u64)> {
        code.windows(2)
            .filter_map(|w| {
                let t = ip_rel_target(&w[0])?;
                let ok = w[0].code() == Code::Lea_r64_m
                    && w[1].code() == Code::Mov_rm64_r64
                    && w[1].op1_register() == w[0].op0_register()
                    && w[1].memory_base() == Register::RSP
                    && pred(t);
                ok.then(|| (t, w[1].memory_displacement64()))
            })
            .collect()
    };
    let name_slots = stores(&|t| t == name);
    let code_slots = stores(&|t| ix.image.is_exec(t));
    let mut out = Vec::new();
    for &(_, n) in &name_slots {
        out.extend(
            code_slots
                .iter()
                .filter(|&&(_, c)| c + 0x38 == n)
                .map(|&(t, _)| t),
        );
    }
    out
}

/// The validation offset and the redraw message.
///
/// Private messages are handled in the window procedure itself, or (from
/// 2.0.101989) in a function it hands `state + 0x10` to. Both switch on
/// `msg - 0x401` through a jump table and compare `wParam` with the value.
fn messages(ix: &Index, wndproc: &[Instruction]) -> Result<(u32, u32)> {
    const WHAT: &str = "window message validation offset";
    let mut found = Vec::new();
    for n in biased(wndproc) {
        let window = &wndproc[n + 1..wndproc.len().min(n + 32)];
        if let (Some(at), Some(m)) = (validation(window), redraw_message(ix, window)) {
            found.push((at, m));
            continue;
        }
        // `add rcx, 10h; ...; call handler`
        let Some(call) = window.iter().position(|i| direct_call(i).is_some()) else {
            continue;
        };
        let Some(add) = window[..call].iter().find_map(|i| {
            (i.code() == Code::Add_rm64_imm8 && i.op0_register() == Register::RCX)
                .then(|| i.immediate8to64() as u32)
        }) else {
            continue;
        };
        let Some(handler) = direct_call(&window[call]).and_then(|c| ix.func_starting(c)) else {
            continue;
        };
        let code = ix.decode(handler);
        for n in biased(&code) {
            let after = &code[n + 1..code.len().min(n + 32)];
            if let (Some(at), Some(m)) = (validation(&code[..n]), redraw_message(ix, after)) {
                found.push((at + add, m));
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    one(found, WHAT)
}

/// Where the code has `lea e, [msg-0x401]`.
fn biased(code: &[Instruction]) -> impl Iterator<Item = usize> + '_ {
    code.iter().enumerate().filter_map(|(n, i)| {
        (i.code() == Code::Lea_r32_m
            && i.memory_displacement64() as i64 == -i64::from(FIRST_MESSAGE)
            && i.memory_index() == Register::None)
            .then_some(n)
    })
}

/// `cmp wparam, [state+disp]`.
fn validation(code: &[Instruction]) -> Option<u32> {
    code.iter().find_map(|j| {
        let cmp_mem = j.mnemonic() == Mnemonic::Cmp
            && j.op0_kind() == OpKind::Register
            && j.op1_kind() == OpKind::Memory
            && j.memory_index() == Register::None
            && j.memory_size().size() == 8;
        let d = j.memory_displacement64();
        (cmp_mem && (0x400..0x4000).contains(&d)).then_some(d as u32)
    })
}

/// The one message whose case is `draw_window(state, hwnd, force: true)`:
/// it sets `r8b` to 1 and calls, with nothing but moves before.
fn redraw_message(ix: &Index, code: &[Instruction]) -> Option<u32> {
    const MESSAGES: u32 = 0x14;
    let table = code.windows(2).find_map(|w| {
        (w[0].code() == Code::Lea_r64_m && w[1].code() == Code::Movsxd_r64_rm32)
            .then(|| ip_rel_target(&w[0]))
            .flatten()
    })?;
    let mut found = (0..MESSAGES).filter(|n| {
        let Some(raw) = ix.image.read(table + n * 4, 4) else {
            return false;
        };
        let rel = i32::from_le_bytes(raw.try_into().unwrap_or_default());
        let case = table.wrapping_add_signed(rel);
        if !ix.image.is_exec(case) {
            return false;
        }
        let case = ix.decode_range(case, case + 40);
        let Some(call) = case.iter().position(|i| direct_call(i).is_some()) else {
            return false;
        };
        let moves = &case[..call];
        !moves.is_empty()
            && moves.iter().all(|i| i.mnemonic() == Mnemonic::Mov)
            && moves.iter().any(|i| {
                i.code() == Code::Mov_r8_imm8
                    && i.op0_register() == Register::R8L
                    && i.immediate8() == 1
            })
    });
    match (found.next(), found.next()) {
        (Some(n), None) => Some(FIRST_MESSAGE + n),
        _ => None,
    }
}

/// GPUI's DirectX renderer clears each frame before drawing it: to
/// transparent for a see-through window, to opaque white otherwise
/// (`ClearRenderTargetView`, vtable slot `0x190`, with `[1.0; 4]`).
/// Phoenix's window is opaque, so a theme's see-through colours show white
/// behind them. This finds the `je` that takes the white path: six bytes,
/// `0F 84 rel32`, right after `cmp byte [rbp+x], 0` and before the
/// transparent path's `xorps xmm0, xmm0; movaps [rbp+y], xmm0`. Its target
/// loads `[1.0; 4]` into the same `[rbp+y]`.
pub fn clear_white(ix: &Index) -> Result<u32> {
    const ONE: [u8; 4] = 0x3F80_0000u32.to_le_bytes();
    let mut found = Vec::new();
    for s in ix.image.sections.iter().filter(|s| s.executable()) {
        let bytes = ix.image.section_bytes(s);
        for at in memchr::memmem::find_iter(bytes, b"\x0f\x57\xc0\x0f\x29\x85") {
            // cmp byte [rbp+disp32], 0 (7 bytes), je rel32 (6 bytes).
            let Some(cmp) = at.checked_sub(13) else {
                continue;
            };
            let head = &bytes[cmp..at];
            if head[0] != 0x80
                || head[1] != 0xBD
                || head[6] != 0
                || head[7] != 0x0F
                || head[8] != 0x84
            {
                continue;
            }
            let Some(slot) = bytes.get(at + 6..at + 10) else {
                continue;
            };
            let je = s.rva + cmp as u32 + 7;
            let rel = i32::from_le_bytes(head[9..13].try_into().unwrap_or_default());
            let target = (je as i64 + 6 + i64::from(rel)) as u32;
            // movaps xmm0, [rip+c]; movaps [rbp+y], xmm0
            let Some(white) = ix.image.read(target, 14) else {
                continue;
            };
            if white[..3] != [0x0F, 0x28, 0x05]
                || white[7..10] != [0x0F, 0x29, 0x85]
                || &white[10..14] != slot
            {
                continue;
            }
            let c = (target as i64
                + 7
                + i64::from(i32::from_le_bytes(
                    white[3..7].try_into().unwrap_or_default(),
                ))) as u32;
            if ix
                .image
                .read(c, 16)
                .is_none_or(|v| v.chunks(4).any(|f| f != ONE))
            {
                continue;
            }
            // The clear itself follows: mov rax, [rax+0x190].
            let after = ix.image.read(target + 14, 0x80).unwrap_or_default();
            if memchr::memmem::find(after, b"\x48\x8b\x80\x90\x01\x00\x00").is_none() {
                continue;
            }
            found.push(je);
        }
    }
    match found.as_slice() {
        [one] => Ok(*one),
        _ => Err(Error::Missing {
            what: "clear_white",
        }),
    }
}
