//! What the built-in plugins and the badges hook or call.
//!
//! Each is found by what it is (the source file its panics name, the texts
//! and numbers it uses, who calls it), never by address, so a Discord update
//! that only moves code needs no Rustcord update. Field offsets are read off
//! the code that uses them.

use iced_x86::{Code, Instruction, Mnemonic, OpKind, Register};
use rustcord_shared::anchors::Plugins;

use crate::error::{Error, Result, one};
use crate::image::Func;
use crate::index::{Index, direct_call, ip_rel_target};
use crate::locate::text_at;

/// What each locator found; failed fields keep their `None`.
pub struct Found {
    pub plugins: Plugins,
    pub misses: Vec<(&'static str, Error)>,
}

pub fn plugins(ix: &Index) -> Found {
    let mut p = Plugins::default();
    let mut misses = Vec::new();

    macro_rules! take {
        ($name:literal, $found:expr, |$v:ident| $store:block) => {
            match $found {
                Ok($v) => $store,
                Err(e) => misses.push(($name, e)),
            }
        };
    }

    take!("plugins.events", events(ix), |v| {
        p.create = Some(v.create);
        p.delete = Some(v.delete);
        p.update = Some(v.update);
    });
    take!("plugins.typing", typing(ix), |v| { p.typing = Some(v) });
    take!("plugins.submit", submit(ix), |v| { p.submit = Some(v) });
    take!("plugins.badges", badges(ix), |v| { p.badges = Some(v) });
    take!("plugins.own_delete", own_delete(ix), |v| {
        p.own_delete = Some(v);
    });
    take!("plugins.router", router(ix), |v| { p.router = Some(v) });
    take!("plugins.cache", cache(ix), |v| { p.cache = Some(v) });
    take!("plugins.row", message_row(ix), |v| {
        p.row = Some(v.func);
        p.row_id = Some(v.id);
    });
    take!("plugins.body", message_body(ix), |v| {
        p.body_child = Some(v.child);
        p.body_site = Some(v.site);
    });

    take!("plugins.mark", mark_read(ix), |v| { p.mark = Some(v) });
    take!("plugins.dm_click", dm_click(ix), |v| { p.dm_click = Some(v) });
    match rail_item(ix) {
        Ok(rail) => {
            p.rail = Some(rail.start);
            take!("plugins.rail_view", rail_view(ix, rail), |v| {
                p.rail_view = Some(v);
            });
            take!("plugins.rail_model", rail_model(ix, rail), |v| {
                p.rail_rows = Some(v.rows);
                p.rail_entries = Some(v.entries);
                p.rail_dms = Some(v.dms);
            });
        }
        Err(e) => misses.push(("plugins.rail", e)),
    }
    take!("plugins.guild_id", guild_id(ix), |v| { p.guild_id = Some(v) });
    take!("plugins.identity", identity(ix), |v| {
        p.identity = Some(v.func);
        p.handle = Some(v.handle);
    });

    match menu(ix) {
        Ok(menu) => {
            p.menu = Some(menu.start);
            take!("plugins.menu_state", menu_state(ix, menu), |v| {
                p.menu_channel = Some(v.0);
                p.menu_message = Some(v.1);
            });
            take!("plugins.menu_sections", menu_sections(ix, menu), |v| {
                p.menu_sections = Some(v);
            });
            take!("plugins.menu_item", menu_item(ix, menu), |v| {
                p.item_base = Some(v.base);
                p.item_body = Some(v.body);
                p.item_size = Some(v.size);
                p.item_id = Some(v.id);
                p.item_icon = Some(v.icon);
                p.item_variant = Some(v.variant);
            });
        }
        Err(e) => misses.push(("plugins.menu", e)),
    }

    Found { plugins: p, misses }
}

// --- Small helpers ----------------------------------------------------------------

/// Functions that load the address of an occurrence of `text`.
fn loads_text(ix: &Index, text: &str) -> Vec<Func> {
    let mut out: Vec<Func> = ix
        .find_data(text.as_bytes())
        .into_iter()
        .flat_map(|at| ix.loaders(at))
        .collect();
    out.sort_unstable();
    out.dedup();
    out
}

fn size(f: Func) -> u32 {
    f.end - f.start
}

fn uses_number(code: &[Instruction], n: u64) -> bool {
    code.iter()
        .any(|i| i.op_count() > 1 && is_immediate(i, 1) && i.immediate(1) == n)
}

fn is_immediate(i: &Instruction, op: u32) -> bool {
    matches!(
        i.op_kind(op),
        OpKind::Immediate8
            | OpKind::Immediate8to16
            | OpKind::Immediate8to32
            | OpKind::Immediate8to64
            | OpKind::Immediate16
            | OpKind::Immediate32
            | OpKind::Immediate32to64
            | OpKind::Immediate64
    )
}

fn is_load(i: &Instruction) -> bool {
    i.code() == Code::Mov_r64_rm64 && i.op1_kind() == OpKind::Memory
}

/// A read or address of `[base+disp]` with no index.
fn field(i: &Instruction, op: u32) -> Option<(Register, u32)> {
    (i.op_count() > op
        && i.op_kind(op) == OpKind::Memory
        && i.memory_index() == Register::None
        && !matches!(
            i.memory_base(),
            Register::None | Register::RIP | Register::RSP | Register::RBP
        ))
    .then_some(())
    .and_then(|()| {
        Some((
            i.memory_base(),
            u32::try_from(i.memory_displacement64()).ok()?,
        ))
    })
}

/// The registers and stack slots that hold one of the function's arguments,
/// followed in code order.
struct Alias {
    regs: Vec<Register>,
    slots: Vec<(Register, u64)>,
    /// Past `sub rsp`: a call before it is the stack probe, which keeps
    /// every argument.
    framed: bool,
}

impl Alias {
    fn of(arg: Register) -> Self {
        Self {
            regs: vec![arg],
            slots: Vec::new(),
            framed: false,
        }
    }

    fn has(&self, r: Register) -> bool {
        self.regs.contains(&r)
    }

    fn step(&mut self, i: &Instruction) {
        const VOLATILE: [Register; 7] = [
            Register::RAX,
            Register::RCX,
            Register::RDX,
            Register::R8,
            Register::R9,
            Register::R10,
            Register::R11,
        ];
        if i.mnemonic() == Mnemonic::Call {
            if self.framed {
                self.regs.retain(|r| !VOLATILE.contains(r));
            }
            return;
        }
        // An early return's `pop`s: the code after it is another branch.
        if i.mnemonic() == Mnemonic::Pop && !VOLATILE.contains(&i.op0_register()) {
            return;
        }
        self.framed |= i.mnemonic() == Mnemonic::Sub && i.op0_register() == Register::RSP;
        let slot = (i.memory_base(), i.memory_displacement64());
        let stack = matches!(slot.0, Register::RBP | Register::RSP)
            && i.memory_index() == Register::None;
        if i.mnemonic() == Mnemonic::Mov
            && i.op0_kind() == OpKind::Memory
            && stack
            && i.op1_kind() == OpKind::Register
        {
            if self.has(i.op1_register()) {
                self.slots.push(slot);
            } else {
                self.slots.retain(|&s| s != slot);
            }
            return;
        }
        if i.op_count() == 0
            || i.op0_kind() != OpKind::Register
            || matches!(
                i.mnemonic(),
                Mnemonic::Cmp | Mnemonic::Test | Mnemonic::Push | Mnemonic::Bt
            )
        {
            return;
        }
        // `cmov`: it may hold the argument, which is enough here.
        if i.mnemonic() == Mnemonic::Cmove
            && ((i.op1_kind() == OpKind::Register && self.has(i.op1_register()))
                || (i.op1_kind() == OpKind::Memory && stack && self.slots.contains(&slot)))
        {
            self.regs.push(i.op0_register());
            return;
        }
        let from_alias = i.mnemonic() == Mnemonic::Mov
            && ((i.op1_kind() == OpKind::Register && self.has(i.op1_register()))
                || (is_load(i) && stack && self.slots.contains(&slot)));
        let to = i.op0_register().full_register();
        self.regs.retain(|&r| r != to);
        if from_alias {
            self.regs.push(to);
        }
    }
}

// --- Gateway events ---------------------------------------------------------------

struct Events {
    create: u32,
    delete: u32,
    update: u32,
}

/// The message handlers, from `state-core`'s table of
/// `(name ptr, name len, handler)` entries: create, delete, bulk delete and
/// update in a row, the two deletes sharing one handler.
fn events(ix: &Index) -> Result<Events> {
    const WHAT: &str = "gateway message handler table";
    const ENTRY: u32 = 24;
    const BULK: &str = "MESSAGE_DELETE_BULK";
    let entry = |slot: u32| -> Option<(String, u32)> {
        let len = u64::from_le_bytes(ix.image.read(slot + 8, 8)?.try_into().ok()?);
        let name = text_at(ix, ix.read_pointer(slot)?, usize::try_from(len).ok()?.min(64))?;
        let handler = ix.read_pointer(slot + 16)?;
        ix.image.is_exec(handler).then_some((name, handler))
    };
    let mut found: Vec<(u32, u32, u32)> = Vec::new();
    for slot in ix
        .find_data(BULK.as_bytes())
        .into_iter()
        .flat_map(|at| ix.pointers_to(at))
    {
        let around = [
            slot.checked_sub(2 * ENTRY),
            slot.checked_sub(ENTRY),
            Some(slot),
            slot.checked_add(ENTRY),
        ];
        let [Some(c), Some(d), Some(b), Some(u)] = around.map(|s| s.and_then(entry)) else {
            continue;
        };
        if c.0 == "MESSAGE_CREATE"
            && d.0 == "MESSAGE_DELETE"
            && b.0 == BULK
            && u.0 == "MESSAGE_UPDATE"
            && d.1 == b.1
        {
            found.push((c.1, d.1, u.1));
        }
    }
    found.sort_unstable();
    found.dedup();
    let (create, delete, update) = one(found, WHAT)?;
    Ok(Events {
        create,
        delete,
        update,
    })
}

/// Functions that compare an event name with `MESSAGE_DELETE_BULK`: they
/// load its first 16 bytes from a constant.
fn compares_bulk(ix: &Index) -> Vec<Func> {
    loads_text(ix, "MESSAGE_DELETE_B")
}

/// The view router: a listener of its own that only knows the two deletes,
/// with no source path; it copies nothing out of the event.
fn router(ix: &Index) -> Result<u32> {
    let found = compares_bulk(ix)
        .into_iter()
        .filter(|&f| size(f) < 0x800 && !ix.callers(f.start).is_empty())
        .filter(|&f| {
            // "MESSAGE_" and "E_DELETE" as numbers, and no other event's.
            let code = ix.decode(f);
            uses_number(&code, u64::from_le_bytes(*b"MESSAGE_"))
                && !uses_number(&code, u64::from_le_bytes(*b"CHANNEL_"))
        })
        .map(|f| f.start)
        .collect();
    one(found, "message view router")
}

/// The view cache's listener: it also knows channels, threads and guilds,
/// and looks for `"attachments"` in the message.
fn cache(ix: &Index) -> Result<u32> {
    let attachments = loads_text(ix, "\"attachments\"");
    let found = compares_bulk(ix)
        .into_iter()
        .filter(|f| attachments.contains(f) && !ix.callers(f.start).is_empty())
        .filter(|&f| uses_number(&ix.decode(f), u64::from_le_bytes(*b"CHANNEL_")))
        .map(|f| f.start)
        .collect();
    one(found, "message view cache")
}

// --- Client operations -------------------------------------------------------------

/// `ops::typing`'s start: turns a time into milliseconds (the multiplier of
/// a division by 1000) and is called directly.
fn typing(ix: &Index) -> Result<u32> {
    const BY_1000: u64 = 0x20c4_9ba5_e353_f7cf;
    let found = ix
        .source("client/src\\ops\\typing.rs")
        .into_iter()
        .filter(|f| uses_number(&ix.decode(*f), BY_1000) && !ix.callers(f.start).is_empty())
        .map(|f| f.start)
        .collect();
    one(found, "typing start")
}

/// The message box's submit: `(out, client, channel, text, text_len)`, a
/// small wrapper and the only caller of the function in `ops\submit.rs`.
fn submit(ix: &Index) -> Result<u32> {
    let mut found: Vec<u32> = ix
        .source("client/src\\ops\\submit.rs")
        .into_iter()
        .filter_map(|f| match ix.callers(f.start).as_slice() {
            [only] if size(*only) < 0x200 => Some(only.start),
            _ => None,
        })
        .collect();
    found.sort_unstable();
    found.dedup();
    one(found, "message submit")
}

/// `ops\badges.rs`'s profile badge row, which names `UserProfileBadgeList`.
fn badges(ix: &Index) -> Result<u32> {
    let named = loads_text(ix, "UserProfileBadgeList");
    let found = ix
        .source("client/src\\ops\\badges.rs")
        .into_iter()
        .filter(|f| named.contains(f) && size(*f) > 0x200)
        .map(|f| f.start)
        .collect();
    one(found, "profile badge row")
}

/// Your own delete's first step, in `ops\messages.rs`: it takes the message
/// out of the client's cache, whose per-type map it looks up itself, and
/// divides a time by 100.
fn own_delete(ix: &Index) -> Result<u32> {
    const BY_100: u64 = 0x0a3d_70a3_d70a_3d71;
    let typed = loads_text(ix, "one type per extension");
    let locks = ix.source("client/src\\cache_lock.rs");
    let found = ix
        .source("client/src\\ops\\messages.rs")
        .into_iter()
        .filter(|f| typed.contains(f) && locks.contains(f))
        .filter(|f| uses_number(&ix.decode(*f), BY_100) && !ix.callers(f.start).is_empty())
        .map(|f| f.start)
        .collect();
    one(found, "own message delete")
}

// --- The message row ----------------------------------------------------------------

struct Row {
    func: u32,
    /// Where the row's data (second argument) keeps the message id.
    id: u32,
}

fn message_row(ix: &Index) -> Result<Row> {
    let hook = loads_text(ix, "useMessageConversation");
    let found: Vec<Func> = ix
        .source("message_row.rs")
        .into_iter()
        .filter(|f| hook.contains(f) && size(*f) > 0x1000)
        .collect();
    let f = one(found, "message row")?;
    Ok(Row {
        func: f.start,
        id: row_id(ix, f)?,
    })
}

fn row_id(ix: &Index, f: Func) -> Result<u32> {
    // The id is the first far field whose address the row takes: it looks
    // things up by it. The other fields are read first.
    let mut data = Alias::of(Register::RDX);
    for i in &ix.decode(f) {
        let at = if i.code() == Code::Lea_r64_m {
            field(i, 1).filter(|(b, _)| data.has(*b)).map(|(_, at)| at)
        } else if i.mnemonic() == Mnemonic::Add
            && i.op0_kind() == OpKind::Register
            && data.has(i.op0_register())
            && is_immediate(i, 1)
        {
            Some(i.immediate(1) as u32)
        } else {
            None
        };
        if let Some(at) = at.filter(|at| (0x400..0x1000).contains(at)) {
            return Ok(at);
        }
        data.step(i);
    }
    Err(Error::Missing {
        what: "message id in the row's data",
    })
}

struct Body {
    child: u32,
    /// The return address of the `child` call that adds the content.
    site: u32,
}

fn message_body(ix: &Index) -> Result<Body> {
    const WHAT: &str = "message content in its row";
    let f = one(
        loads_text(ix, "chat-visit-{}")
            .into_iter()
            .chain(loads_text(ix, "chat-visit-"))
            .collect::<std::collections::BTreeSet<_>>()
            .into_iter()
            .collect(),
        "message body",
    )?;
    let code = ix.decode(f);
    let mut found = Vec::new();
    for (n, i) in code.iter().enumerate() {
        let Some(child) = direct_call(i) else {
            continue;
        };
        let next: Vec<&Instruction> = code[n + 1..].iter().take(9).collect();
        let Some(getter) = next.iter().position(|i| direct_call(i).is_some()) else {
            continue;
        };
        // `child(..); let c = config(cx); if c.compact {`
        let flagged = next[getter + 1..].iter().take(3).any(|i| {
            i.code() == Code::Cmp_rm8_imm8
                && i.immediate8() == 0
                && i.memory_base() == Register::RAX
                && i.memory_displacement64() > 0x100
        });
        if flagged && crate::locate::gpui::is_child(ix, child) {
            found.push(Body {
                child,
                site: code[n + 1].ip32(),
            });
        }
    }
    one(found, WHAT)
}

// --- The server rail ------------------------------------------------------------------

/// `RailModel::rail_item(out, model, index, ..)`: one row of the rail. It
/// starts by checking `index` against the model's row count.
fn rail_item(ix: &Index) -> Result<Func> {
    let home = loads_text(ix, "conjure");
    let favourites = loads_text(ix, "favorites");
    let found = ix
        .source("guild-rail/src\\rail.rs")
        .into_iter()
        .chain(ix.source("guild-rail/src\\rail\\items.rs"))
        .filter(|f| home.contains(f) && favourites.contains(f) && size(*f) > 0x1000)
        .filter(|f| {
            ix.decode(*f).iter().take(30).any(|i| {
                i.mnemonic() == Mnemonic::Cmp
                    && i.op0_register() == Register::R8
                    && field(i, 1).is_some_and(|(b, _)| b == Register::RDX)
            })
        })
        .collect::<std::collections::BTreeSet<_>>();
    one(found.into_iter().collect(), "server rail item")
}

/// `cx.entity().read(cx)` for the rail's view: its "no such entity" message
/// names the type.
fn rail_view(ix: &Index, rail: Func) -> Result<u32> {
    let named = loads_text(ix, "discord_desktop_guild_rail::rail");
    let mut found: Vec<u32> = ix
        .callees_of(rail)
        .into_iter()
        .filter_map(|c| ix.func_starting(c))
        .filter(|f| named.contains(f) && size(*f) < 0x90)
        .map(|f| f.start)
        .collect();
    found.sort_unstable();
    found.dedup();
    one(found, "server rail view")
}

struct Model {
    rows: u32,
    entries: u32,
    dms: u32,
}

/// The model's lists (its second argument), each a pointer with its length
/// 8 bytes on, by how `rail_item` indexes them.
fn rail_model(ix: &Index, rail: Func) -> Result<Model> {
    let code = ix.decode(rail);
    let mut model = Alias::of(Register::RDX);
    let mut rows = None;
    let mut entries = Vec::new();
    let mut dms = Vec::new();
    // Bounds checks `cmp index,[model+list+8]`: the first is the row's.
    let mut checks: Vec<u32> = Vec::new();
    for (n, i) in code.iter().enumerate() {
        let read = field(i, 1).filter(|(b, _)| model.has(*b));
        if let Some((_, at)) = read {
            if i.mnemonic() == Mnemonic::Cmp && at > 8 {
                rows.get_or_insert(at - 8);
                checks.push(at - 8);
            }
            // `index * 0x48 + entries`.
            let before = &code[n.saturating_sub(4)..n];
            let by_48 = before.iter().any(|p| {
                p.mnemonic() == Mnemonic::Imul && p.op_count() == 3 && p.immediate(2) == 0x48
            }) || before.windows(2).any(|w| {
                w[0].code() == Code::Lea_r64_m
                    && w[0].memory_index_scale() == 8
                    && w[0].memory_index() == w[0].memory_base()
                    && w[1].mnemonic() == Mnemonic::Shl
                    && w[1].immediate8() == 3
            });
            if i.mnemonic() == Mnemonic::Add && by_48 {
                entries.push(at);
            }
            // `[dms + index * 16]`, then the DM's kind byte at +0xd.
            if is_load(i) {
                let to = i.op0_register();
                let after = &code[n + 1..code.len().min(n + 8)];
                let by_16 = after.iter().any(|a| {
                    a.mnemonic() == Mnemonic::Shl && a.op1_kind() == OpKind::Immediate8 && a.immediate8() == 4
                });
                let kind = after.iter().any(|a| {
                    a.op_count() > 1
                        && a.op1_kind() == OpKind::Memory
                        && a.memory_base() == to
                        && a.memory_displacement64() == 0xd
                });
                if by_16 && kind {
                    dms.push(at);
                }
            }
        }
        model.step(i);
    }
    let single = |mut v: Vec<u32>, what| {
        v.retain(|at| checks.contains(at));
        v.sort_unstable();
        v.dedup();
        one(v, what)
    };
    Ok(Model {
        rows: rows.ok_or(Error::Missing { what: "rail rows" })?,
        entries: single(entries, "rail servers")?,
        dms: single(dms, "rail unread DMs")?,
    })
}

/// Where a server keeps its id: a lone server's entry is `-1`, then its
/// `Rc`; what the rail's code reads through that `Rc` right after is the id.
fn guild_id(ix: &Index) -> Result<u32> {
    const WHAT: &str = "server id in the rail";
    let rail: Vec<Func> = ["rail.rs", "rail\\items.rs", "rail\\view.rs", "rail\\menus.rs", "rail\\dnd.rs", "rail\\pending.rs"]
        .iter()
        .flat_map(|f| ix.source(&format!("guild-rail/src\\{f}")))
        .collect();
    let (Some(lo), Some(hi)) = (rail.iter().map(|f| f.start).min(), rail.iter().map(|f| f.end).max())
    else {
        return Err(Error::Missing { what: WHAT });
    };
    let mut found: Vec<u32> = Vec::new();
    for f in ix.funcs.iter().filter(|f| f.start >= lo && f.start < hi) {
        let code = ix.decode(*f);
        for (n, i) in code.iter().enumerate() {
            let lone = i.mnemonic() == Mnemonic::Cmp
                && i.op0_kind() == OpKind::Memory
                && i.memory_displacement64() == 0
                && i.op1_kind() == OpKind::Immediate8to64
                && i.immediate8to64() == -1;
            if !lone {
                continue;
            }
            let entry = i.memory_base();
            for (k, j) in code.iter().enumerate().skip(n + 1).take(40) {
                if !(is_load(j) && j.memory_base() == entry && j.memory_displacement64() == 8) {
                    continue;
                }
                let server = j.op0_register();
                for q in code.iter().skip(k + 1).take(10) {
                    for op in 0..q.op_count().min(2) {
                        if let Some((b, at)) = field(q, op)
                            && b == server
                            && at > 0x20
                        {
                            found.push(at);
                        }
                    }
                    if q.op0_kind() == OpKind::Register && q.op0_register() == server {
                        break;
                    }
                }
            }
        }
    }
    found.sort_unstable();
    found.dedup();
    one(found, WHAT)
}

struct Identity {
    func: u32,
    handle: u32,
}

/// `(account, sign-in)` of a signed-in view, in rax:rdx: the account is a
/// field, the sign-in id comes from the account handle beside it.
/// `mov r,[rcx+account]; add rcx,handle; call; mov rdx,rax; mov rax,r`, or
/// the same split in two: `mov rax,[rcx+account]; lea rdx,[rcx+handle]` and
/// a jump to the rest.
fn identity(ix: &Index) -> Result<Identity> {
    let mut found: Vec<Identity> = Vec::new();
    for &f in ix.funcs.iter().filter(|f| size(**f) < 0x30) {
        let code = ix.decode(f);
        let Some(account) = code
            .iter()
            .find(|i| is_load(i) && i.memory_base() == Register::RCX)
        else {
            continue;
        };
        let keep = account.op0_register();
        let handle = code.iter().find_map(|i| {
            (i.mnemonic() == Mnemonic::Add
                && i.op0_register() == Register::RCX
                && is_immediate(i, 1))
            .then(|| i.immediate(1) as u32)
        });
        let moved = |to, from| {
            code.iter().any(|i| {
                i.mnemonic() == Mnemonic::Mov
                    && i.op1_kind() == OpKind::Register
                    && i.op0_kind() == OpKind::Register
                    && i.op0_register() == to
                    && i.op1_register() == from
            })
        };
        let split = code.iter().find_map(|i| {
            (i.code() == Code::Lea_r64_m
                && i.op0_register() == Register::RDX
                && i.memory_base() == Register::RCX)
                .then(|| i.memory_displacement64() as u32)
        });
        if let Some(handle) = split
            && code.len() == 4
            && code[3].mnemonic() == Mnemonic::Jmp
            && account.memory_displacement64() == u64::from(handle) + 0x10
        {
            found.push(Identity {
                func: f.start,
                handle,
            });
        } else if let Some(handle) = handle
            && moved(Register::RDX, Register::RAX)
            && moved(Register::RAX, keep)
            && code.iter().filter(|i| direct_call(i).is_some()).count() == 1
            && account.memory_displacement64() == u64::from(handle) + 0x10
        {
            found.push(Identity {
                func: f.start,
                handle,
            });
        }
    }
    // Every signed-in view reads its account through it.
    found.sort_by_key(|i| std::cmp::Reverse(ix.calls_to(i.func).len()));
    match found.len() {
        0 => {}
        1 => return Ok(found.remove(0)),
        _ if ix.calls_to(found[0].func).len() >= 10 * ix.calls_to(found[1].func).len() => {
            return Ok(found.remove(0));
        }
        count => {
            return Err(Error::Ambiguous {
                what: "account of a view",
                count,
            });
        }
    }
    Err(Error::Missing {
        what: "account of a view",
    })
}

/// `mark_guilds_read(ids: Vec<GuildId>, source, account, sign_in, cx)`: its
/// only caller is `mark_guild_read`, which boxes one id into the list.
fn mark_read(ix: &Index) -> Result<u32> {
    let found = ix
        .source("discord-desktop/src\\nav\\menus.rs")
        .into_iter()
        .filter(|f| size(*f) < 0x200)
        .filter(|f| {
            let [caller] = ix.callers(f.start)[..] else {
                return false;
            };
            let code = ix.decode(caller);
            let sized = |r| {
                code.iter().any(|i| {
                    (i.op0_kind() == OpKind::Register
                        && i.op0_register().full_register() == r
                        && i.op_count() > 1
                        && is_immediate(i, 1)
                        && i.immediate(1) == 8)
                        || (i.mnemonic() == Mnemonic::Push && is_immediate(i, 0) && i.immediate(0) == 8)
                })
            };
            size(caller) < 0xc0 && sized(Register::RCX) && sized(Register::RDX)
        })
        .map(|f| f.start)
        .collect();
    one(found, "mark servers read")
}

/// The click of a DM's "Mark As Read", in `nav\menus\group_dm.rs`: a closure
/// over 16 bytes (account handle, channel id) that starts one task.
fn dm_click(ix: &Index) -> Result<u32> {
    let found = ix
        .source("friends/src\\nav\\menus\\group_dm.rs")
        .into_iter()
        .filter(|f| size(*f) < 0x200)
        .filter(|f| {
            ix.pointers_to(f.start).into_iter().any(|slot| {
                // drop, size, align, call_once, call_mut, call.
                let word = |at: u32| {
                    Some(u64::from_le_bytes(ix.image.read(at, 8)?.try_into().ok()?))
                };
                slot >= 40 && word(slot - 32) == Some(16) && word(slot - 24) == Some(8)
            })
        })
        .map(|f| f.start)
        .collect();
    one(found, "DM mark as read click")
}

// --- The message menu -------------------------------------------------------------------

/// `chat\context_menu.rs`'s message menu entries.
fn menu(ix: &Index) -> Result<Func> {
    let named = loads_text(ix, "message_context_menu");
    let found = ix
        .source("discord-desktop-chat/src\\chat\\context_menu.rs")
        .into_iter()
        .filter(|f| named.contains(f) && size(*f) > 0x1000)
        .collect();
    one(found, "message menu")
}

/// Where the menu's state (second argument) keeps the channel and the
/// message: read as a pair, the message first, each kept on the stack.
fn menu_state(ix: &Index, menu: Func) -> Result<(u32, u32)> {
    let code = ix.decode(menu);
    let mut state = Alias::of(Register::RDX);
    let mut reads: Vec<(usize, u32)> = Vec::new();
    for (n, i) in code.iter().enumerate().take(120) {
        if is_load(i)
            && let Some((b, at)) = field(i, 1)
            && state.has(b)
        {
            reads.push((n, at));
        }
        state.step(i);
    }
    let found = reads
        .windows(2)
        .filter(|w| w[1].0 == w[0].0 + 2 && w[0].1 == w[1].1 + 8)
        .map(|w| (w[1].1, w[0].1))
        .collect();
    one(found, "message menu state")
}

/// `(out, &mut Vec<Vec<Item>>)`: joins the menu's sections with separators
/// (an item with tag 4), skipping empty ones.
fn menu_sections(ix: &Index, menu: Func) -> Result<u32> {
    let mut callees = ix.callees_of(menu);
    callees.sort_unstable();
    callees.dedup();
    let found = callees
        .into_iter()
        .filter_map(|c| ix.func_starting(c))
        .filter(|f| size(*f) < 0x300)
        .filter(|f| {
            let code = ix.decode(*f);
            let stores = |v: i64| {
                code.iter().any(|i| {
                    i.code() == Code::Mov_rm64_imm32
                        && i.op0_kind() == OpKind::Memory
                        && i.immediate32to64() == v
                })
            };
            let ends = code.iter().any(|i| {
                i.mnemonic() == Mnemonic::Cmp
                    && i.op1_kind() == OpKind::Immediate8to64
                    && i.immediate8to64() == -1
            });
            stores(4) && stores(8) && ends
        })
        .map(|f| f.start)
        .collect();
    one(found, "message menu sections")
}

struct Item {
    /// `(out, label, 0, 0)`: a plain item's body.
    base: u32,
    /// Where the body goes in an item, after its tag and click handler.
    body: u32,
    size: u32,
    id: u32,
    icon: u32,
    variant: u32,
}

/// The menu item's builders, each `(out, item, ..)`, moving the item.
///
/// - `id` takes the literal `copy-native-link` in the message menu.
/// - `icon` is what the message menu mostly calls right after `id`.
/// - `variant` is what "Delete Message" calls with 2 (danger).
/// - `base` makes a labelled item's body. Items with a click handler are
///   tag 2, a zero, the handler as an `Rc<dyn Fn>`, then that body.
fn menu_item(ix: &Index, menu: Func) -> Result<Item> {
    let code = ix.decode(menu);
    let calls: Vec<(usize, u32)> = code
        .iter()
        .enumerate()
        .filter_map(|(n, i)| Some((n, direct_call(i)?)))
        .collect();

    let named = ix.find_data(b"copy-native-link");
    let ids = code
        .iter()
        .enumerate()
        .filter(|(_, i)| {
            i.code() == Code::Lea_r64_m
                && i.op0_register() == Register::R8
                && ip_rel_target(i).is_some_and(|t| named.contains(&t))
        })
        .filter_map(|(n, _)| calls.iter().find(|c| c.0 > n).map(|c| c.1))
        .collect::<std::collections::BTreeSet<_>>();
    let id = one(ids.into_iter().collect(), "menu item id")?;

    let after_id = calls
        .windows(2)
        .filter(|w| w[0].1 == id && w[1].0 - w[0].0 < 12)
        .map(|w| w[1].1)
        .collect();
    let icon = majority(after_id, "menu item icon")?;
    let size = item_size(ix, icon).ok_or(Error::Missing {
        what: "menu item size",
    })?;

    let deletes = loads_text(ix, "Delete MessageDELETE_MESSAGE");
    let mut variants = std::collections::BTreeSet::new();
    for f in deletes {
        let code = ix.decode(f);
        for (n, i) in code.iter().enumerate() {
            let danger = i.code() == Code::Mov_r8_imm8
                && i.op0_register() == Register::R8L
                && i.immediate8() == 2;
            if danger
                && let Some(callee) = code[n + 1..].iter().take(3).find_map(direct_call)
                && item_size(ix, callee) == Some(size)
            {
                variants.insert(callee);
            }
        }
    }
    let variant = one(variants.into_iter().collect(), "menu item variant")?;

    let mut bases = Vec::new();
    let mut bodies = Vec::new();
    for &f in ix.funcs.iter().filter(|f| self::size(**f) < 0x100) {
        let code = ix.decode(f);
        if !uses_number(&code, u64::from(size - 0x30)) {
            continue;
        }
        let tagged = code.iter().any(|i| {
            i.code() == Code::Mov_rm64_imm32
                && i.op0_kind() == OpKind::Memory
                && i.memory_displacement64() == 0
                && i.immediate32to64() == 2
        });
        // Where the click handler goes, then where the body starts.
        let handler = |at| {
            code.iter().any(|i| {
                i.mnemonic() == Mnemonic::Mov
                    && field(i, 0).is_some_and(|(_, d)| d == at)
                    && i.op1_kind() == OpKind::Register
            })
        };
        let body = code.iter().find_map(|i| {
            (i.code() == Code::Lea_r64_m)
                .then(|| field(i, 1))
                .flatten()
                .map(|(_, d)| d)
        });
        if tagged
            && handler(0x10)
            && handler(0x18)
            && let Some(body) = body
            && let Some(base) = code.iter().find_map(direct_call)
        {
            bases.push(base);
            bodies.push(body);
        }
    }
    Ok(Item {
        base: majority(bases, "menu item body")?,
        body: majority(bodies, "menu item body offset")?,
        size,
        id,
        icon,
        variant,
    })
}

/// The size a builder copies its item with, itself or one call down.
fn item_size(ix: &Index, rva: u32) -> Option<u32> {
    let f = ix.func_starting(rva)?;
    let copied = |f: Func| {
        ix.decode(f)
            .iter()
            .filter(|i| i.code() == Code::Mov_r32_imm32)
            .map(Instruction::immediate32)
            .find(|n| (0x180..0x400).contains(n) && n % 8 == 0)
    };
    copied(f).or_else(|| {
        ix.callees_of(f)
            .into_iter()
            .filter_map(|c| ix.func_starting(c))
            .find_map(copied)
    })
}

/// The value seen most, if it is seen more than twice as often as the next.
fn majority(mut seen: Vec<u32>, what: &'static str) -> Result<u32> {
    seen.sort_unstable();
    let mut ranked: Vec<(usize, u32)> = seen
        .chunk_by(|a, b| a == b)
        .map(|c| (c.len(), c[0]))
        .collect();
    ranked.sort_unstable_by(|a, b| b.cmp(a));
    match ranked[..] {
        [] => Err(Error::Missing { what }),
        [(_, only)] => Ok(only),
        [(n, first), (m, _), ..] if n > 2 * m => Ok(first),
        _ => Err(Error::Ambiguous {
            what,
            count: ranked.len(),
        }),
    }
}
