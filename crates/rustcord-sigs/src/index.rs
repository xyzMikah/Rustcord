//! Cross-references over every function in the image.
//!
//! One pass decodes each `.pdata` function and records:
//! - every RIP-relative memory operand (`lea`, `mov`, `cmp` ...), by target;
//! - every direct `call`, by callee.
//!
//! Rust string literals are not NUL-terminated and are packed back to back,
//! so a literal is referenced by the RVA of its first byte.

use std::path::Path;

use iced_x86::{Decoder, DecoderOptions, FlowControl, Instruction, OpKind};

use crate::error::Result;
use crate::image::{Func, Image};

/// `(target, at)`: the instruction at `at` refers to `target`.
pub type Ref = (u32, u32);

pub struct Index {
    pub image: Image,
    pub funcs: Vec<Func>,
    refs: Vec<Ref>,
    calls: Vec<Ref>,
}

impl Index {
    pub fn open(path: &Path) -> Result<Self> {
        Ok(Self::build(Image::open(path)?))
    }

    #[must_use]
    pub fn build(image: Image) -> Self {
        let mut funcs: Vec<Func> = image
            .functions()
            .into_iter()
            .filter(|f| image.is_exec(f.start))
            .collect();

        let (mut refs, mut calls) = scan_all(&image, &funcs);

        // Leaf functions that never touch the stack have no `.pdata` entry.
        // Recover the ones something calls directly: each runs up to the next
        // known start. Functions reached only through pointers stay unknown.
        let leaves = leaf_functions(&image, &funcs, &calls);
        let (leaf_refs, leaf_calls) = scan_all(&image, &leaves);
        refs.extend(leaf_refs);
        calls.extend(leaf_calls);
        funcs.extend(leaves);
        funcs.sort_unstable();
        refs.sort_unstable();
        calls.sort_unstable();

        Self {
            image,
            funcs,
            refs,
            calls,
        }
    }

    #[must_use]
    pub fn ref_count(&self) -> usize {
        self.refs.len()
    }

    #[must_use]
    pub fn call_count(&self) -> usize {
        self.calls.len()
    }
}

/// Call targets outside every known function, each ending at the next known
/// function start or call target, at most 4 KiB on.
fn leaf_functions(image: &Image, funcs: &[Func], calls: &[Ref]) -> Vec<Func> {
    const MAX_LEAF: u32 = 0x1000;
    let covered = |rva: u32| {
        let i = funcs.partition_point(|f| f.start <= rva);
        i > 0 && rva < funcs[i - 1].end
    };
    let mut targets: Vec<u32> = calls
        .iter()
        .map(|&(t, _)| t)
        .filter(|&t| image.is_exec(t) && !covered(t))
        .collect();
    targets.sort_unstable();
    targets.dedup();

    targets
        .iter()
        .enumerate()
        .map(|(n, &start)| {
            let next_func = funcs
                .get(funcs.partition_point(|f| f.start <= start))
                .map_or(u32::MAX, |f| f.start);
            let next_leaf = targets.get(n + 1).copied().unwrap_or(u32::MAX);
            let end = next_func.min(next_leaf).min(start + MAX_LEAF);
            Func { start, end }
        })
        .collect()
}

fn scan_all(image: &Image, funcs: &[Func]) -> (Vec<Ref>, Vec<Ref>) {
    let threads = std::thread::available_parallelism().map_or(4, |n| n.get());
    let chunk = funcs.len().div_ceil(threads).max(1);
    let parts: Vec<(Vec<Ref>, Vec<Ref>)> = std::thread::scope(|scope| {
        let handles: Vec<_> = funcs
            .chunks(chunk)
            .map(|part| {
                scope.spawn(move || {
                    let mut refs = Vec::new();
                    let mut calls = Vec::new();
                    for &f in part {
                        scan(image, f, &mut refs, &mut calls);
                    }
                    (refs, calls)
                })
            })
            .collect();
        handles.into_iter().map(|h| h.join().unwrap()).collect()
    });

    let mut refs = Vec::new();
    let mut calls = Vec::new();
    for (r, c) in parts {
        refs.extend(r);
        calls.extend(c);
    }
    (refs, calls)
}

impl Index {
    /// The function fragment containing `rva`.
    #[must_use]
    pub fn func_at(&self, rva: u32) -> Option<Func> {
        let i = self.funcs.partition_point(|f| f.start <= rva);
        let f = *self.funcs.get(i.checked_sub(1)?)?;
        (rva < f.end).then_some(f)
    }

    /// The function fragment starting exactly at `rva`.
    #[must_use]
    pub fn func_starting(&self, rva: u32) -> Option<Func> {
        self.func_at(rva).filter(|f| f.start == rva)
    }

    /// Every occurrence of `needle` in non-executable sections.
    #[must_use]
    pub fn find_data(&self, needle: &[u8]) -> Vec<u32> {
        let mut out = Vec::new();
        for s in self.image.sections.iter().filter(|s| !s.executable()) {
            let bytes = self.image.section_bytes(s);
            out.extend(memchr::memmem::find_iter(bytes, needle).map(|at| s.rva + at as u32));
        }
        out
    }

    /// Data slots holding an absolute pointer to `rva` (8-byte aligned).
    #[must_use]
    pub fn pointers_to(&self, rva: u32) -> Vec<u32> {
        let va = (self.image.base + u64::from(rva)).to_le_bytes();
        self.find_data(&va)
            .into_iter()
            .filter(|at| at % 8 == 0)
            .collect()
    }

    /// The RVA an absolute pointer stored at `slot` points to.
    #[must_use]
    pub fn read_pointer(&self, slot: u32) -> Option<u32> {
        let raw = self.image.read(slot, 8)?;
        let va = u64::from_le_bytes(raw.try_into().ok()?);
        u32::try_from(va.checked_sub(self.image.base)?).ok()
    }

    /// Functions that can panic in a source file whose path ends with
    /// `suffix`: they load a `core::panic::Location` whose file points at it.
    #[must_use]
    pub fn source(&self, suffix: &str) -> Vec<Func> {
        const LONGEST_PATH: u64 = 512;
        let mut ends: Vec<u64> = self
            .find_data(suffix.as_bytes())
            .into_iter()
            .map(|at| self.image.base + u64::from(at) + suffix.len() as u64)
            .collect();
        ends.sort_unstable();
        if ends.is_empty() {
            return Vec::new();
        }
        let (lo, hi) = (ends[0] - LONGEST_PATH, ends[ends.len() - 1]);

        // One pass: a Location's file is (ptr, len) with ptr + len at a path end.
        let mut slots = Vec::new();
        for s in self.image.sections.iter().filter(|s| !s.executable()) {
            let bytes = self.image.section_bytes(s);
            for (n, pair) in bytes.chunks_exact(8).enumerate().take(bytes.len() / 8 - 1) {
                let ptr = u64::from_le_bytes(pair.try_into().unwrap());
                if !(lo..hi).contains(&ptr) {
                    continue;
                }
                let at = n * 8;
                let len = u64::from_le_bytes(bytes[at + 8..at + 16].try_into().unwrap());
                if len < LONGEST_PATH && ends.binary_search(&(ptr + len)).is_ok() {
                    slots.push(s.rva + at as u32);
                }
            }
        }

        let mut out: Vec<Func> = slots
            .into_iter()
            .flat_map(|slot| self.loaders(slot))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Instructions that refer to an address in `range`.
    #[must_use]
    pub fn refs_in(&self, range: std::ops::Range<u32>) -> &[Ref] {
        let lo = self.refs.partition_point(|r| r.0 < range.start);
        let hi = self.refs.partition_point(|r| r.0 < range.end);
        &self.refs[lo..hi]
    }

    /// Instructions that refer to exactly `rva`.
    #[must_use]
    pub fn refs_to(&self, rva: u32) -> &[Ref] {
        self.refs_in(rva..rva + 1)
    }

    /// Functions that refer to exactly `rva`, deduplicated.
    #[must_use]
    pub fn loaders(&self, rva: u32) -> Vec<Func> {
        let mut out: Vec<Func> = self
            .refs_to(rva)
            .iter()
            .filter_map(|&(_, at)| self.func_at(at))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Direct call sites of `callee`.
    #[must_use]
    pub fn calls_to(&self, callee: u32) -> &[Ref] {
        let lo = self.calls.partition_point(|r| r.0 < callee);
        let hi = self.calls.partition_point(|r| r.0 <= callee);
        &self.calls[lo..hi]
    }

    /// Functions that call `callee` directly, deduplicated.
    #[must_use]
    pub fn callers(&self, callee: u32) -> Vec<Func> {
        let mut out: Vec<Func> = self
            .calls_to(callee)
            .iter()
            .filter_map(|&(_, at)| self.func_at(at))
            .collect();
        out.sort_unstable();
        out.dedup();
        out
    }

    /// Decoded instructions of one function fragment, IPs as RVAs.
    #[must_use]
    pub fn decode(&self, f: Func) -> Vec<Instruction> {
        self.decode_range(f.start, f.end)
    }

    #[must_use]
    pub fn decode_range(&self, start: u32, end: u32) -> Vec<Instruction> {
        let Some(bytes) = self.image.read(start, (end - start) as usize) else {
            return Vec::new();
        };
        let mut d = Decoder::with_ip(64, bytes, u64::from(start), DecoderOptions::NONE);
        let mut out = Vec::new();
        while d.can_decode() {
            out.push(d.decode());
        }
        out
    }

    /// RVAs the function loads through RIP-relative operands, in order.
    #[must_use]
    pub fn loads_of(&self, f: Func) -> Vec<u32> {
        self.decode(f).iter().filter_map(ip_rel_target).collect()
    }

    /// Direct callees of the function, in order.
    #[must_use]
    pub fn callees_of(&self, f: Func) -> Vec<u32> {
        self.decode(f).iter().filter_map(direct_call).collect()
    }
}

/// The RVA a RIP-relative memory operand refers to (IPs are RVAs here).
#[must_use]
pub fn ip_rel_target(i: &Instruction) -> Option<u32> {
    if !i.is_ip_rel_memory_operand() {
        return None;
    }
    u32::try_from(i.ip_rel_memory_address()).ok()
}

/// The callee of a direct near call.
#[must_use]
pub fn direct_call(i: &Instruction) -> Option<u32> {
    if i.flow_control() != FlowControl::Call {
        return None;
    }
    match i.op0_kind() {
        OpKind::NearBranch64 | OpKind::NearBranch32 => u32::try_from(i.near_branch_target()).ok(),
        _ => None,
    }
}

fn scan(image: &Image, f: Func, refs: &mut Vec<Ref>, calls: &mut Vec<Ref>) {
    let Some(bytes) = image.read(f.start, (f.end - f.start) as usize) else {
        return;
    };
    let mut d = Decoder::with_ip(64, bytes, u64::from(f.start), DecoderOptions::NONE);
    let mut i = Instruction::default();
    while d.can_decode() {
        d.decode_out(&mut i);
        let at = i.ip32();
        if let Some(t) = ip_rel_target(&i) {
            refs.push((t, at));
        }
        if let Some(t) = direct_call(&i) {
            calls.push((t, at));
        }
    }
}
