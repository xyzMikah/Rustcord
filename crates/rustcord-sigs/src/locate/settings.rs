//! User Settings anchors: page names, page visibility, the settings layer.

use iced_x86::{Code, FlowControl, Instruction, OpKind, Register};

use super::{compares, mov_imm, subtracts, text_at};
use crate::error::{Error, Result, one};
use crate::image::Func;
use crate::index::{Index, ip_rel_target};

/// How far before a literal a reference may land and still count as loading
/// it: some literals are read with wider loads that start a little earlier.
const SLACK: u32 = 8;

/// Functions that load a literal starting with `text`.
#[must_use]
pub fn loaders_of_text(ix: &Index, text: &str) -> Vec<Func> {
    let mut out: Vec<Func> = ix
        .find_data(text.as_bytes())
        .into_iter()
        .flat_map(|at| ix.refs_in(at.saturating_sub(SLACK)..at + 1).to_vec())
        .filter_map(|(_, insn)| ix.func_at(insn))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

/// Whether `f` loads a literal starting with `text`, at most [`SLACK`] bytes
/// after the reference.
#[must_use]
pub fn loads_text(ix: &Index, f: Func, text: &str) -> bool {
    let window = text.len() + SLACK as usize;
    ix.loads_of(f).into_iter().any(|t| {
        ix.image.read(t, window).is_some_and(|bytes| {
            (0..=SLACK as usize).any(|skip| bytes[skip..].starts_with(text.as_bytes()))
        })
    })
}

#[derive(Clone, Debug)]
pub struct Page {
    pub index: u8,
    pub name: String,
}

/// `fn(out, page: u8)`: every User Settings page's display name and id.
#[derive(Clone, Debug)]
pub struct PageNames {
    pub func: Func,
    /// The `i32` jump table indexed by the page byte.
    pub table: u32,
    pub pages: Vec<Page>,
    /// `fn(out: *mut Text, ptr, len, hash) -> *mut Text`: the untranslated
    /// cases' literal constructor (`lea rdx, name; mov r8d, len; mov rcx, out;
    /// call`), which a title hook reuses.
    pub literal_text: u32,
}

impl PageNames {
    #[must_use]
    pub fn named(&self, name: &str) -> Option<u8> {
        self.pages.iter().find(|p| p.name == name).map(|p| p.index)
    }
}

/// The page-name function: the one function that loads both Language &
/// Time's display name and its id, and switches on the page byte through a
/// jump table.
pub fn page_names(ix: &Index) -> Result<PageNames> {
    const WHAT: &str = "settings page names";
    let found: Vec<Func> = loaders_of_text(ix, "LANGUAGE_AND_TIME")
        .into_iter()
        .filter(|&f| loads_text(ix, f, "Language & Time"))
        .collect();
    let func = one(found, WHAT)?;
    let code = ix.decode(func);

    // lea rcx, [table]; movsxd rax, [rcx+rax*4]; add rax, rcx; jmp rax
    let table = code
        .windows(2)
        .find_map(|w| {
            let t = ip_rel_target(&w[0])?;
            (w[0].code() == Code::Lea_r64_m && w[1].code() == Code::Movsxd_r64_rm32).then_some(t)
        })
        .ok_or(Error::Missing { what: WHAT })?;

    let mut pages = Vec::new();
    for index in 0..=u8::MAX {
        let Some(raw) = ix.image.read(table + u32::from(index) * 4, 4) else {
            break;
        };
        let rel = i32::from_le_bytes(raw.try_into().unwrap());
        let target = table.wrapping_add_signed(rel);
        if !(func.start..func.end).contains(&target) {
            break;
        }
        let name = case_name(ix, &code, target).unwrap_or_default();
        pages.push(Page { index, name });
    }
    if pages.is_empty() {
        return Err(Error::Missing { what: WHAT });
    }
    // `lea rdx, name; mov r8d, len; mov rcx, out; call`, back to back. The
    // translate call loads a key hash into `r9` in between instead.
    let mut literal: Vec<u32> = code
        .windows(4)
        .enumerate()
        .filter(|(_, w)| {
            w[0].code() == Code::Lea_r64_m
                && w[0].op0_register() == Register::RDX
                && w[1].code() == Code::Mov_r32_imm32
                && w[1].op0_register() == Register::R8D
                && matches!(w[2].code(), Code::Mov_r64_rm64 | Code::Mov_rm64_r64)
                && w[2].op0_register() == Register::RCX
        })
        .filter_map(|(_, w)| crate::index::direct_call(&w[3]))
        .collect();
    literal.sort_unstable();
    literal.dedup();
    let literal_text = one(literal, "settings literal page name")?;
    Ok(PageNames {
        func,
        table,
        pages,
        literal_text,
    })
}

/// A case's display name: its first data `lea`, sized by the first length
/// store before the case jumps away. Translated pages store the default into
/// a `Text` (`mov qword ptr [reg+8], len`); literal ones pass it in `r8`.
fn case_name(ix: &Index, code: &[Instruction], target: u32) -> Option<String> {
    let start = code.iter().position(|i| i.ip32() == target)?;
    let body: Vec<&Instruction> = code[start..code.len().min(start + 12)]
        .iter()
        .take_while(|i| i.flow_control() != FlowControl::UnconditionalBranch)
        .collect();
    let ptr = body
        .iter()
        .filter_map(|i| ip_rel_target(i))
        .find(|&t| !ix.image.is_exec(t))?;
    let len = body.iter().find_map(|i| {
        let sized = (i.op0_kind() == OpKind::Memory && i.memory_displacement64() == 8)
            || (i.op0_kind() == OpKind::Register && i.op0_register() == Register::R8D);
        sized.then(|| mov_imm(i)).flatten()
    })?;
    text_at(ix, ptr, usize::try_from(len).ok()?)
}

/// One copy of `is_page_visible`'s guard: `page - 9` compared with `span`.
/// Pages outside `9..=9+span` are always visible; pages inside switch on
/// feature flags through a jump table.
#[derive(Clone, Copy, Debug)]
pub struct VisibilityGuard {
    pub func: Func,
    /// The `cmp` instruction.
    pub cmp: u32,
    pub cmp_len: u8,
    pub first_gated: u8,
    pub span: u8,
}

impl VisibilityGuard {
    /// The last flag-gated page.
    #[must_use]
    pub const fn last_gated(&self) -> u8 {
        self.first_gated + self.span
    }
}

/// Every copy of the visibility guard. Inlining leaves several.
///
/// Within a function's first instructions: a subtract of the first gated page
/// (9), a compare of the same register with a span, an unsigned branch, and a
/// table address soon after. Spans 12..=24 cover every build Sunbird lists.
pub fn visibility_guards(ix: &Index, first_gated: u8) -> Result<Vec<VisibilityGuard>> {
    const HEAD: usize = 40;
    const SPANS: std::ops::RangeInclusive<u64> = 12..=24;

    let mut found = Vec::new();
    for &func in &ix.funcs {
        let end = func.end.min(func.start + 200);
        let head = ix.decode_range(func.start, end);
        let head = &head[..head.len().min(HEAD)];
        for at in 1..head.len().saturating_sub(1) {
            let Some((reg, span)) = compares(&head[at]) else {
                continue;
            };
            if !SPANS.contains(&span) {
                continue;
            }
            let branch = &head[at + 1];
            if branch.flow_control() != FlowControl::ConditionalBranch {
                continue;
            }
            let subtracted = head[at.saturating_sub(3)..at]
                .iter()
                .any(|i| subtracts(i) == Some((reg, u64::from(first_gated))));
            let table = head[at + 2..head.len().min(at + 10)]
                .iter()
                .any(|i| i.code() == Code::Lea_r64_m && ip_rel_target(i).is_some());
            if subtracted && table {
                found.push(VisibilityGuard {
                    func,
                    cmp: head[at].ip32(),
                    cmp_len: head[at].len() as u8,
                    first_gated,
                    span: span as u8,
                });
            }
        }
    }
    if found.is_empty() {
        return Err(Error::Missing {
            what: "settings visibility guard",
        });
    }
    Ok(found)
}

/// The Settings layer's render: the one function that loads both the
/// `layer-trap-` focus-trap prefix and `settings-layer`.
pub fn settings_layer(ix: &Index) -> Result<Func> {
    let found = loaders_of_text(ix, "settings-layer")
        .into_iter()
        .filter(|&f| loads_text(ix, f, "layer-trap-"))
        .collect();
    one(found, "settings layer render")
}

/// The User Settings sidebar render: the loader of Log Out's `us-logout` row
/// id that also asks the visibility guard which pages to list.
pub fn sidebar_render(ix: &Index, guards: &[VisibilityGuard]) -> Result<Func> {
    let found = loaders_of_text(ix, "us-logout")
        .into_iter()
        .filter(|&f| {
            guards.iter().any(|g| {
                ix.calls_to(g.func.start)
                    .iter()
                    .any(|&(_, at)| f.start <= at && at < f.end)
            })
        })
        .collect();
    one(found, "settings sidebar render")
}

/// `host::section`: renders the active settings page.
/// `fn(sret, state: &mut HostState, data, vtable, window, cx)`.
#[derive(Clone, Copy, Debug)]
pub struct Section {
    pub func: Func,
    /// Offset of the active page byte in `HostState`.
    pub page_offset: u32,
}

/// The one function that can panic in `host\\section.rs`. The page offset is
/// the first byte it reads off `state` (the second argument, after the return
/// slot) at a plausible field offset.
///
/// Up to 2.0.101652 it also loaded each page's loading id (`privacy-loading`),
/// which later builds moved into the pages.
pub fn section(ix: &Index) -> Result<Section> {
    const WHAT: &str = "settings section render";
    const HEAD: usize = 96;
    let func = one(ix.source("host\\section.rs"), WHAT)?;
    let code = ix.decode(func);
    let page_offset =
        first_byte_field(&code[..code.len().min(HEAD)], Register::RDX).ok_or(Error::Missing {
            what: "settings active page offset",
        })?;
    Ok(Section { func, page_offset })
}

/// The displacement of the first 1-byte read or compare off `this` (followed
/// through register copies) at an offset in `0x100..0x2000`.
fn first_byte_field(code: &[Instruction], this: Register) -> Option<u32> {
    let mut holds = vec![this];
    for i in code {
        let copy = matches!(i.code(), Code::Mov_r64_rm64 | Code::Mov_rm64_r64)
            && i.op0_kind() == OpKind::Register
            && i.op1_kind() == OpKind::Register;
        if copy {
            if holds.contains(&i.op1_register()) {
                holds.push(i.op0_register());
            } else {
                holds.retain(|&r| r != i.op0_register());
            }
            continue;
        }
        let byte = (0..i.op_count()).any(|n| i.op_kind(n) == OpKind::Memory)
            && i.memory_size().size() == 1;
        let disp = i.memory_displacement64();
        if byte
            && holds.contains(&i.memory_base())
            && i.memory_index() == Register::None
            && (0x100..0x2000).contains(&disp)
        {
            return u32::try_from(disp).ok();
        }
    }
    None
}

/// The sidebar's entry list and Log Out's row, which Rustcord's rows copy.
#[derive(Clone, Copy, Debug)]
pub struct SidebarRows {
    pub sidebar: Func,
    /// `fn(out, id_ptr, id_len, &SharedString, icon: u16, selected: bool,
    /// danger: bool, &click_closure)`: Log Out's row constructor.
    pub row: u32,
    /// `fn(&mut Vec<Entry>)`: makes room for one more entry in a full list.
    pub grow: u32,
    pub entry_size: u32,
    /// Where the render keeps the entry list, from its frame register (`rbp`).
    pub list: u32,
    /// Log Out's click vtable and where the row stores it.
    pub click_vtable: u32,
    pub click_offset: u32,
    /// The icon Log Out passes.
    pub logout_icon: u16,
    /// `fn(page: u8) -> u8`: the page whose row shows selected.
    pub selected: u32,
}

/// `Vec::push` on the entry list, inlined into `code`: the call that grows a
/// full list, then `imul r, len, size`. `(grow, entry size)`.
fn inlined_push(code: &[Instruction]) -> Option<(u32, u32)> {
    code.iter().enumerate().find_map(|(n, i)| {
        let sized = matches!(
            i.code(),
            Code::Imul_r64_rm64_imm32 | Code::Imul_r64_rm64_imm8
        );
        let size = sized.then(|| i.immediate32to64() as u32)?;
        let grow = code[n.saturating_sub(3)..n]
            .iter()
            .rev()
            .find_map(crate::index::direct_call)?;
        Some((grow, size))
    })
}

/// The entry list, how it grows and its entry size, read off what follows a
/// category heading's constructor: the heading is pushed onto the list.
///
/// Builds differ in whether that push is a function of its own (2.0.101321)
/// or inlined (from 2.0.101652). Either way the first frame address taken
/// after the heading is the list's, and the list's length is read from memory
/// only after the heading returns. That is what lets Rustcord add its entries
/// from inside the heading's constructor.
fn entry_list(ix: &Index, code: &[Instruction], heading: u32) -> Result<(u32, u32, u32)> {
    const WHAT: &str = "sidebar entry list";
    const REACH: usize = 16;
    let missing = || Error::Missing { what: WHAT };
    let mut found = Vec::new();
    for (n, _) in code
        .iter()
        .enumerate()
        .filter(|(_, i)| crate::index::direct_call(i) == Some(heading))
    {
        let after = &code[n + 1..code.len().min(n + 1 + REACH)];
        let at = after
            .iter()
            .position(|i| {
                i.code() == Code::Lea_r64_m
                    && i.op0_register() == Register::RCX
                    && i.memory_base() == Register::RBP
                    && i.memory_index() == Register::None
            })
            .ok_or_else(missing)?;
        let list = after[at].memory_displacement64();
        let callee = after[at..]
            .iter()
            .find_map(crate::index::direct_call)
            .ok_or_else(missing)?;
        let (grow, size) = match inlined_push(after) {
            // The length must be read after the heading returned.
            Some(push) => {
                let reads_len = after[..at].iter().any(|i| {
                    i.code() == Code::Mov_r64_rm64
                        && i.memory_base() == Register::RBP
                        && i.memory_displacement64() == list + 0x10
                });
                if push.0 != callee || !reads_len {
                    return Err(missing());
                }
                push
            }
            None => ix
                .func_starting(callee)
                .and_then(|f| inlined_push(&ix.decode(f)))
                .ok_or_else(missing)?,
        };
        found.push((list as u32, grow, size));
    }
    found.sort_unstable();
    found.dedup();
    one(found, WHAT)
}

pub fn sidebar_rows(
    ix: &Index,
    sidebar: Func,
    section: &Section,
    group: &SidebarGroup,
) -> Result<SidebarRows> {
    const WHAT: &str = "settings sidebar rows";
    let code = ix.decode(sidebar);
    let id = code
        .iter()
        .position(|i| ip_rel_target(i).is_some_and(|t| ix.image.read(t, 9) == Some(b"us-logout")))
        .ok_or(Error::Missing { what: WHAT })?;
    let row = code[id..]
        .iter()
        .find_map(crate::index::direct_call)
        .ok_or(Error::Missing {
            what: "Log Out row constructor",
        })?;
    let (list, grow, entry_size) = entry_list(ix, &code, group.heading)?;

    // Log Out's icon: the 16-bit stack argument stored before the row call.
    let row_call = code[id..]
        .iter()
        .position(|i| crate::index::direct_call(i) == Some(row))
        .map(|n| id + n)
        .ok_or(Error::Missing { what: WHAT })?;
    let logout_icon = code[id.saturating_sub(16)..row_call]
        .iter()
        .rev()
        .find(|i| i.code() == Code::Mov_rm16_imm16 && i.memory_base() == Register::RSP)
        .map(|i| i.immediate16())
        .ok_or(Error::Missing {
            what: "Log Out icon",
        })?;

    // The row constructor's last code-pointer-table address stored into the
    // entry: the click closure's vtable.
    let row_code = ix
        .func_starting(row)
        .map(|f| ix.decode(f))
        .unwrap_or_default();
    let (click_vtable, click_offset) = row_code
        .windows(2)
        .filter_map(|w| {
            let t = ip_rel_target(&w[0])?;
            let stores = w[0].code() == Code::Lea_r64_m
                && w[1].code() == Code::Mov_rm64_r64
                && w[1].op1_register() == w[0].op0_register()
                && w[1].memory_index() == Register::None
                && w[1].memory_base() != Register::RSP
                && w[1].memory_base() != Register::RBP;
            stores.then(|| (t, w[1].memory_displacement64() as u32))
        })
        .next_back()
        .ok_or(Error::Missing {
            what: "Log Out click vtable",
        })?;
    if click_offset < 8 || click_offset + 8 > entry_size {
        return Err(Error::Missing {
            what: "Log Out click vtable (outside entry)",
        });
    }

    // `selected`: the call right after the page byte is read into its first
    // argument.
    let mut selected: Vec<u32> = code
        .iter()
        .enumerate()
        .filter(|(_, i)| {
            i.memory_displacement64() == u64::from(section.page_offset)
                && i.memory_size().size() == 1
                && i.op0_kind() == OpKind::Register
                && i.op0_register().full_register() == Register::RCX
                && i.memory_base() != Register::RSP
                && i.memory_base() != Register::RBP
        })
        .filter_map(|(n, _)| {
            code.get(n + 1..n + 4)?
                .iter()
                .find_map(crate::index::direct_call)
        })
        .collect();
    selected.sort_unstable();
    selected.dedup();
    let selected = one(selected, "sidebar selected-page map")?;

    Ok(SidebarRows {
        sidebar,
        row,
        grow,
        entry_size,
        list,
        click_vtable,
        click_offset,
        logout_icon,
        selected,
    })
}

/// Discord's page setter, its select, and the page-changed handler.
#[derive(Clone, Copy, Debug)]
pub struct PageSelect {
    /// `fn(state: &mut HostState, page: u8, cx)`: stores the page and runs
    /// `changed`.
    pub setter: u32,
    /// `fn(state, page: u8, cx) -> u8`: every row click runs it first and
    /// calls `setter` only on its answer.
    pub select: u32,
    /// `fn(state, cx)`: settings' page-changed handler (`host\load.rs`).
    pub changed: u32,
}

/// The setter stores the page itself, or (from 2.0.102170) calls a function
/// that does; the handler is a `host\load.rs` function it calls; the select is
/// the call its callers make and branch on right before it.
pub fn page_select(ix: &Index, section: &Section) -> Result<PageSelect> {
    const HEAD: usize = 24;
    const REACH: usize = 12;
    let handlers = ix.source("host\\load.rs");
    let writes_page = |i: &Instruction| {
        i.code() == Code::Mov_rm8_r8
            && !matches!(i.memory_base(), Register::RSP | Register::RBP)
            && i.memory_displacement64() == u64::from(section.page_offset)
    };
    let stores_page = |i: &Instruction| {
        writes_page(i) || {
            crate::index::direct_call(i)
                .and_then(|callee| ix.func_starting(callee))
                .is_some_and(|f| ix.decode(f).iter().any(writes_page))
        }
    };

    let mut candidates = Vec::new();
    for &h in &handlers {
        // The function that stores the page is in the same file.
        if ix.decode(h).iter().any(writes_page) {
            continue;
        }
        for setter in ix.callers(h.start) {
            let code = ix.decode(setter);
            // Up to the first change of `edx`: the page stored must be the
            // one passed in.
            let own_page = code.iter().take(HEAD).take_while(|i| {
                i.op0_kind() != OpKind::Register
                    || i.op0_register().full_register() != Register::RDX
                    || i.code() == Code::Push_r64
            });
            if own_page.into_iter().any(stores_page) {
                candidates.push((setter.start, h.start));
            }
        }
    }
    candidates.sort_unstable();
    candidates.dedup();

    let mut gated = Vec::new();
    for &(setter, changed) in &candidates {
        let mut selects = Vec::new();
        for caller in ix.callers(setter) {
            let code = ix.decode(caller);
            for (at, _) in code
                .iter()
                .enumerate()
                .filter(|(_, i)| crate::index::direct_call(i) == Some(setter))
            {
                let from = at.saturating_sub(REACH);
                let Some(call) = code[from..at]
                    .iter()
                    .rposition(|i| crate::index::direct_call(i).is_some())
                    .map(|n| from + n)
                else {
                    continue;
                };
                let between = &code[call + 1..at];
                let compared = between.iter().any(|i| {
                    matches!(
                        i.mnemonic(),
                        iced_x86::Mnemonic::Cmp | iced_x86::Mnemonic::Test
                    )
                });
                let branched = between
                    .iter()
                    .any(|i| i.flow_control() == FlowControl::ConditionalBranch);
                if compared && branched {
                    selects.extend(crate::index::direct_call(&code[call]));
                }
            }
        }
        selects.sort_unstable();
        selects.dedup();
        if !selects.is_empty() {
            gated.push((setter, changed, selects));
        }
    }
    let (setter, changed, selects) = one(gated, "settings page setter")?;
    let select = one(selects, "settings page select")?;
    Ok(PageSelect {
        setter,
        select,
        changed,
    })
}

/// The sidebar's native category heading, used for the Rustcord category.
#[derive(Clone, Copy, Debug)]
pub struct SidebarGroup {
    /// The heading constructor the render calls with a category descriptor.
    pub heading: u32,
    /// The Experience category's descriptor, which Rustcord's follows.
    pub after: u32,
    /// The descriptor's kind word (copied into Rustcord's descriptor).
    pub kind: u64,
    /// `fn(out: *mut Vec<u8>, iter) -> *mut Vec<u8>`: a category's visible
    /// pages, in order.
    pub filter: u32,
}

/// A static category descriptor: `{ kind: usize (0|1), key: &'static str }`.
fn category_kind(ix: &Index, at: u32, key: &[u8]) -> Option<u64> {
    let kind = u64::from_le_bytes(ix.image.read(at, 8)?.try_into().ok()?);
    let text = ix.read_pointer(at + 8)?;
    let len = u64::from_le_bytes(ix.image.read(at + 16, 8)?.try_into().ok()?);
    (kind <= 1 && len == key.len() as u64 && ix.image.read(text, key.len()) == Some(key))
        .then_some(kind)
}

/// The render loads the first (User) and last (Utility) category descriptors
/// of a table; Experience sits between them. The heading constructor is the
/// first call after the Utility descriptor's address is taken.
pub fn sidebar_group(ix: &Index, sidebar: Func) -> Result<SidebarGroup> {
    let code = ix.decode(sidebar);
    let find = |key: &[u8]| {
        code.iter().enumerate().find_map(|(n, i)| {
            let t = ip_rel_target(i)?;
            category_kind(ix, t, key).map(|_| (n, t))
        })
    };
    let (at, last) = find(b"USER_SETTINGS_UTILITY_SECTION").ok_or(Error::Missing {
        what: "sidebar Utility category",
    })?;
    let (_, first) = find(b"USER_SETTINGS_USER_SECTION").ok_or(Error::Missing {
        what: "sidebar User category",
    })?;
    let (lo, hi) = (first.min(last), first.max(last));
    if hi - lo > 4096 {
        return Err(Error::Missing {
            what: "sidebar category table bounds",
        });
    }
    let (after, kind) = (lo..=hi)
        .step_by(8)
        .find_map(|a| category_kind(ix, a, b"USER_SETTINGS_EXPERIENCE_SECTION").map(|k| (a, k)))
        .ok_or(Error::Missing {
            what: "sidebar Experience category",
        })?;
    let heading = code[at + 1..]
        .iter()
        .take(8)
        .find_map(crate::index::direct_call)
        .ok_or(Error::Missing {
            what: "sidebar category heading constructor",
        })?;
    // The heading hook works in its caller's frame, so nothing else may call
    // it.
    if ix.callers(heading).iter().any(|f| f.start != sidebar.start) {
        return Err(Error::Missing {
            what: "sidebar category heading constructor (called elsewhere)",
        });
    }

    // The loop reads each descriptor's page list (`[table + i + 0x30]`) and
    // collects the visible ones: the first call after that read.
    let reads_pages = |n: usize| {
        code[n + 1..code.len().min(n + 3)].iter().any(|i| {
            i.memory_displacement64() == 0x30
                && i.memory_index() != Register::None
                && i.op0_kind() == OpKind::Register
        })
    };
    let mut filters: Vec<u32> = (0..code.len())
        .filter(|&n| ip_rel_target(&code[n]) == Some(lo) && reads_pages(n))
        .filter_map(|n| {
            code[n..]
                .iter()
                .take(24)
                .find_map(crate::index::direct_call)
        })
        .collect();
    filters.sort_unstable();
    filters.dedup();
    let filter = one(filters, "sidebar visible-page filter")?;
    Ok(SidebarGroup {
        heading,
        after,
        kind,
        filter,
    })
}

/// The tag of a separator entry: the 32-bit value stored into the heading's
/// scratch entry, which is pushed right before the heading is built in it
/// (other bare entries use other tags).
pub fn separator_tag(ix: &Index, sidebar: Func, group: &SidebarGroup) -> Result<u32> {
    const REACH: usize = 28;
    let code = ix.decode(sidebar);
    let mut tags: Vec<u32> = code
        .iter()
        .enumerate()
        .filter(|(_, i)| crate::index::direct_call(i) == Some(group.heading))
        .filter_map(|(n, _)| {
            code[n.saturating_sub(REACH)..n].iter().rev().find_map(|i| {
                (i.code() == Code::Mov_rm32_imm32 && i.op0_kind() == OpKind::Memory)
                    .then(|| i.immediate32())
            })
        })
        .filter(|&t| (1..16).contains(&t))
        .collect();
    tags.sort_unstable();
    tags.dedup();
    one(tags, "sidebar separator tag")
}
