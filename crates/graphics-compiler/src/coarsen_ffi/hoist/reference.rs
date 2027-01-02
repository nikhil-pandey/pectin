//! Original imageblock hoist from mfcs.c. Reinspect live neighbors after
//! each edit, independently of the production pass's immutable edit plan.
use super::{Ctx, Emit, Flow, HoistOps, Instr, Message, Ops, Read, Site};
use crate::coarsen::uniform;
use crate::coarsen_ffi::{Cursor, Fields};
use core::{ffi::CStr, mem::MaybeUninit};

mod condition;

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Pure,
    Barrier,
    Parallel,
    Pending { fixed: bool },
    Phi,
    If,
    Loop,
    Return,
    Other,
}
use Kind::*;

#[derive(Clone, Copy)]
struct Item<'a> {
    site: Site<'a>,
    kind: Kind,
}

impl Item<'_> {
    unsafe fn classify(fields: Fields, control: bool) -> Kind {
        if control {
            return match fields.ty {
                1 => If,
                2 => Loop,
                _ => unreachable!(),
            };
        }
        match fields.ty {
            0 | 5 | 7 => Pure,
            4 => {
                // SAFETY: wg_instruction returns a static Mesa name for
                // each intrinsic and copies the scope and subpass fields.
                let name = unsafe { CStr::from_ptr(fields.name) }.to_bytes();
                match name {
                    b"load_ubo"
                    | b"load_workgroup_id"
                    | b"load_num_workgroups"
                    | b"load_workgroup_size"
                    | b"nop" => Pure,
                    b"barrier" if fields.scope != 0 => Barrier,
                    b"image_store" if fields.dimension == 9 && fields.coherent => Parallel,
                    b"image_store" if fields.dimension == 9 => Pending {
                        fixed: fields.fixed,
                    },
                    _ => Other,
                }
            }
            6 if fields.jump == 0 => Return,
            8 => Phi,
            _ => Other,
        }
    }
}

#[derive(Default)]
struct Branches<'a> {
    collective: bool,
    flushes: Vec<(Instr<'a>, bool)>,
}

struct Reference<'a> {
    ops: &'a Ops<'a>,
    extra: &'a HoistOps<'a>,
    ctx: Ctx<'a>,
    local: [u32; 3],
    shared: u32,
    mailbox: Option<u32>,
}

impl<'a> Reference<'a> {
    fn list(&self, parent: Option<Flow<'a>>, alternate: bool) -> Vec<Item<'a>> {
        let mut result = Vec::new();
        let mut cursor = Cursor::default();
        let mut site = MaybeUninit::uninit();
        let mut fields = MaybeUninit::uninit();
        // SAFETY: The root or attached parent supplies one immutable list.
        // Every successful advance writes both outputs. No block identity
        // survives this cursor, even when a later edit merges blocks.
        unsafe {
            while (self.ops.next_site)(
                self.ctx,
                parent,
                alternate,
                &mut cursor,
                &mut site,
                &mut fields,
            ) {
                let site = site.assume_init_read();
                let kind = Item::classify(fields.assume_init_read(), site.flow().is_some());
                result.push(Item { site, kind });
            }
        }
        result
    }

    fn scan(&self, items: &[Item<'a>], summary: &mut Branches<'a>) {
        for item in items {
            match item.kind {
                Barrier | Parallel => summary.collective = true,
                Pending { fixed } => summary.flushes.push((item.site.instr().unwrap(), fixed)),
                If | Loop => {
                    self.scan(&self.list(item.site.flow(), false), summary);
                    if item.kind == If {
                        self.scan(&self.list(item.site.flow(), true), summary);
                    }
                }
                _ => {}
            }
        }
    }

    fn pure_branch(&self, items: &[Item<'a>], flush: Instr<'a>) -> bool {
        // A list without an if or loop is a single Mesa block.
        items.iter().all(|item| {
            if item.site.instr() == Some(flush) {
                return true;
            }
            // SAFETY: Pure instructions are attached to this unmodified
            // branch. Mesa checks for uses outside it, including conditions.
            item.kind == Pure && unsafe { (self.extra.block_local)(item.site.instr().unwrap()) }
        })
    }

    fn hoist(&mut self, parent: Option<Flow<'a>>, alternate: bool, outer: bool) {
        for item in self.list(parent, alternate) {
            if !matches!(item.kind, If | Pending { .. }) {
                continue;
            }
            // Earlier promotions and mailboxes can introduce barriers.
            // Look again at the live block and its enclosing continuation.
            let live = self.list(parent, alternate);
            let index = live.iter().position(|i| i.site == item.site).unwrap();
            let previous = live[..index].iter().rev().find(|i| i.kind != Pure);
            let before = !previous.is_some_and(|i| i.kind == Barrier);
            let following = &live[index + 1..];
            let after = match following.iter().find(|i| i.kind != Pure) {
                Some(next) => !matches!(next.kind, Barrier | Return),
                None => outer,
            };
            if let Some(flush) = item.site.instr() {
                // SAFETY: This is a live, previously unmarked subpass store.
                // No other instruction is removed by an in-place promotion.
                unsafe { (self.extra.promote)(flush, None, before, after) };
                continue;
            }

            let guard = item.site.flow().unwrap();
            let yes = self.list(Some(guard), false);
            let no = self.list(Some(guard), true);
            let mut summary = Branches::default();
            self.scan(&yes, &mut summary);
            self.scan(&no, &mut summary);
            let read = Read(self.ops);
            let test = read.operands(item.site)[0].def;
            if summary.collective || uniform(&read, test, 0) {
                self.hoist(Some(guard), false, after);
                self.hoist(Some(guard), true, after);
                continue;
            }
            let &[(flush, fixed)] = summary.flushes.as_slice() else {
                continue;
            };
            let merge_phi = following.first().is_some_and(|next| next.kind == Phi);
            if !merge_phi && (yes.is_empty() || no.is_empty()) {
                let truth = no.is_empty();
                let branch = if truth { &yes } else { &no };
                // SAFETY: No edits have intervened since reading the guard.
                let zero =
                    unsafe { condition::matches(self.extra.scalars, test, truth, self.local) };
                if zero && self.pure_branch(branch, flush) {
                    // SAFETY: The guard has no merge phi, escaping values
                    // or second branch. The store is in its only flat block.
                    unsafe { (self.extra.promote)(flush, Some(guard), before, after) };
                    // The original Mesa safe iterator resumed on the now
                    // detached merge block, ending this list.
                    break;
                }
            }
            if fixed {
                self.relay(guard, flush);
            }
        }
    }

    fn relay(&mut self, guard: Flow<'a>, flush: Instr<'a>) {
        // Reuse the first aligned allocation for every guarded store.
        let active = *self.mailbox.get_or_insert_with(|| {
            let base = self.shared.wrapping_add(15) & !15;
            self.shared = base.wrapping_add(48);
            base
        });
        let destination = active.wrapping_add(16);
        let metadata = active.wrapping_add(32);
        let message = |builder| Message {
            b: Emit {
                ops: self.ops,
                builder,
            },
            ops: self.extra,
        };
        // SAFETY: The sole deferred store has a constant slot. Each new
        // cursor below replaces the previous one only after its last use.
        let desc = unsafe { (self.extra.descriptor)(flush) };
        {
            // SAFETY: Both guard and flush remain attached to this shader.
            let before = unsafe { (self.ops.at_site)(self.ctx, Site::control(guard)) }.unwrap();
            let msg = message(before);
            let b = &msg.b;
            msg.when(b.eq(b.local_index(), 0), || {
                msg.store(b.constant(0), active)
            });
            msg.barrier();
        }
        {
            // SAFETY: Initialization inserted a branch before the original
            // guard. The store and all its sources are still linked.
            let inside = unsafe { (self.ops.at_site)(self.ctx, Site::instruction(flush)) }.unwrap();
            let msg = message(inside);
            let b = &msg.b;
            let fields = b.vec4(
                b.channel(desc.origin, 0),
                b.channel(desc.origin, 1),
                desc.member,
                desc.lod,
            );
            msg.store(b.constant(1), active);
            msg.store(desc.dst, destination);
            msg.store(fields, metadata);
        }

        // SAFETY: The payload is now stored. Remove the original store and
        // resume after the guard's merge phis. Reuse only format and slot.
        let after = unsafe { (self.extra.after_guard)(self.ctx, guard, flush) }.unwrap();
        let msg = message(after);
        let b = &msg.b;
        msg.barrier();
        msg.when(msg.nonzero(msg.load(active, 1)), || {
            let dst = msg.load(destination, 4);
            let fields = msg.load(metadata, 4);
            let origin = b.vec4(
                b.channel(fields, 0),
                b.channel(fields, 1),
                b.constant(0),
                b.constant(0),
            );
            let slot = b.constant(desc.slot as i32);
            let member = b.channel(fields, 2);
            let lod = b.channel(fields, 3);
            msg.flush(&desc, [slot, dst, member, origin, lod]);
        });
        msg.barrier();
    }
}

/// # Safety
/// Use the two immutable Mesa tables and a fresh exclusive compute context
/// for the synthetic shader. Each subpass store retains five live inputs.
pub(in crate::coarsen_ffi) unsafe fn run<'a>(
    ops: &'a Ops<'a>,
    extra: &'a HoistOps<'a>,
    ctx: Ctx<'a>,
    local: [u32; 3],
    shared: u32,
) -> u32 {
    let mut pass = Reference {
        ops,
        extra,
        ctx,
        local,
        shared,
        mailbox: None,
    };
    pass.hoist(None, false, false);
    pass.shared
}
