//! Move deferred imageblock stores into collective workgroup control flow.
//! Plan against one immutable tree so removing a guard cannot leave a live
//! iterator into its former basic blocks.
#![forbid(unsafe_code)]

use super::{Item, Kind, List, uniform, visit};
use crate::coarsen_ffi::{
    Def, Flow, Instr, Read,
    hoist::{Descriptor, Detail, Inspect, Message, Op, Step},
};

const MAX_DEPTH: u8 = 12;

// The guard matcher and flush lowering inspect the same scalar operations
// using different shader handles. Casts are transparent here: the original
// matcher reads the underlying literal without applying the conversion.
pub(crate) fn constant<D>(
    mut def: D,
    mut channel: u32,
    depth: u8,
    step: impl Fn(D, u32) -> Step<D>,
) -> Option<u32> {
    for _ in depth..=MAX_DEPTH {
        let input = step(def, channel);
        match input.op {
            Op::Constant if matches!(input.bits, 1 | 8 | 16 | 32) => return Some(input.literal),
            Op::Mov | Op::Cast8 | Op::Cast | Op::Vec => {
                def = input.x?;
                channel = input.cx.into();
            }
            _ => return None,
        }
    }
    None
}

// Track the swizzled scalar and the original matcher's depth limit. A
// conversion can hide a local ID even when the surrounding expression is
// too complex to treat the conversion itself as transparent.
#[derive(Clone, Copy)]
struct Scalar<'r, 'a> {
    graph: &'r Inspect<'a>,
    def: Def<'a>,
    channel: u32,
    depth: u8,
}

impl<'r, 'a> Scalar<'r, 'a> {
    fn step(self) -> Option<Step<Def<'a>>> {
        (self.depth <= MAX_DEPTH).then(|| self.graph.step(self.def, self.channel))
    }

    fn input(self, def: Option<Def<'a>>, channel: u8) -> Self {
        Self {
            def: def.expect("missing ALU operand"),
            channel: channel.into(),
            depth: self.depth + 1,
            ..self
        }
    }

    fn pair(self, op: &Step<Def<'a>>) -> (Self, Self) {
        (self.input(op.x, op.cx), self.input(op.y, op.cy))
    }

    fn constant(self) -> Option<u32> {
        constant(self.def, self.channel, self.depth, |def, channel| {
            self.graph.step(def, channel)
        })
    }

    // Components 0..2 are x, y and z. Index 3 is the linear invocation ID.
    fn leaf(self) -> Option<u32> {
        let op = self.step()?;
        match op.op {
            Op::Local => Some(self.channel),
            Op::Index => Some(3),
            Op::Mov | Op::Cast8 | Op::Cast | Op::Vec => self.input(op.x, op.cx).leaf(),
            _ => None,
        }
    }

    fn scaled_y(self) -> bool {
        let Some(op) = self.step() else { return false };
        match op.op {
            Op::Mov | Op::Cast => self.input(op.x, op.cx).scaled_y(),
            Op::Mul => {
                let (x, y) = self.pair(&op);
                [(x, y), (y, x)].into_iter().any(|(id, scale)| {
                    id.leaf() == Some(1) && matches!(scale.constant(), Some(1..=64))
                })
            }
            Op::Shl => {
                let (id, shift) = self.pair(&op);
                id.leaf() == Some(1) && matches!(shift.constant(), Some(0..=6))
            }
            _ => false,
        }
    }

    fn zero_expression(self, local: [u32; 3]) -> bool {
        match self.leaf() {
            Some(3) => return true,
            Some(0) if local[1] == 1 && local[2] == 1 => return true,
            _ => {}
        }
        let Some(op) = self.step() else { return false };
        match op.op {
            Op::Mov | Op::Cast => self.input(op.x, op.cx).zero_expression(local),
            Op::Or => {
                let (x, y) = self.pair(&op);
                let axes = (x.leaf(), y.leaf());
                let xy = [local[0], local[1], 1];
                (local[2] == 1 && matches!(axes, (Some(0), Some(1)) | (Some(1), Some(0))))
                    || (axes.1 == Some(2) && x.zero_expression(xy))
                    || (axes.0 == Some(2) && y.zero_expression(xy))
            }
            Op::Add if local[2] == 1 => {
                let (x, y) = self.pair(&op);
                (x.leaf() == Some(0) && y.scaled_y()) || (y.leaf() == Some(0) && x.scaled_y())
            }
            _ => false,
        }
    }

    // Follow logical inversions before deciding which side of the guard
    // selects invocation zero.
    fn condition(self, truth: bool) -> Option<(Self, Step<Def<'a>>, bool)> {
        let op = self.step()?;
        match op.op {
            Op::Mov | Op::Not => self
                .input(op.x, op.cx)
                .condition(truth ^ (op.op == Op::Not)),
            _ => Some((self, op, truth)),
        }
    }

    fn compared_to_zero(self, op: &Step<Def<'a>>, truth: bool) -> Option<Self> {
        let comparison = if truth { Op::Eq } else { Op::Ne };
        if op.op != comparison {
            return None;
        }
        let (x, y) = self.pair(op);
        if y.constant() == Some(0) {
            Some(x)
        } else if x.constant() == Some(0) {
            Some(y)
        } else {
            None
        }
    }

    fn compared_axis(self, truth: bool) -> Option<u32> {
        let (value, op, truth) = self.condition(truth)?;
        value.compared_to_zero(&op, truth)?.leaf()
    }

    fn thread_zero(self, truth: bool, local: [u32; 3]) -> bool {
        let Some((value, op, truth)) = self.condition(truth) else {
            return false;
        };
        if let Some(term) = value.compared_to_zero(&op, truth) {
            return term.zero_expression(local);
        }
        let combination = if truth { Op::And } else { Op::Or };
        if local[2] != 1 || op.op != combination {
            return false;
        }
        let (x, y) = value.pair(&op);
        matches!(
            (x.compared_axis(truth), y.compared_axis(truth)),
            (Some(0), Some(1)) | (Some(1), Some(0))
        )
    }
}

pub(crate) enum Edit<'a> {
    Promote {
        flush: Instr<'a>,
        guard: Option<Flow<'a>>,
        before: bool,
        after: bool,
    },
    Mailbox {
        guard: Flow<'a>,
        flush: Instr<'a>,
        fields: Mailbox,
    },
}

pub(crate) struct Plan<'a> {
    pub(crate) edits: Vec<Edit<'a>>,
    pub(crate) shared: u32,
    mailbox: Option<Mailbox>,
}

impl<'a> Item<'a> {
    fn pure(&self, graph: &Inspect<'a>) -> bool {
        match self.kind {
            Kind::Constant
            | Kind::Alu
            | Kind::Ubo
            | Kind::GroupId
            | Kind::GroupCount
            | Kind::GroupSize => true,
            Kind::Other => graph.detail(self.site.instr().unwrap()) == Detail::Nop,
            _ => false,
        }
    }

    fn guarded_flush(&self, graph: &Inspect<'a>) -> Option<(Instr<'a>, bool)> {
        let mut found = None;
        let mut multiple = false;
        for child in &self.children {
            visit(&child.items, &mut |site, kind| {
                if kind != Kind::Other {
                    return;
                }
                let instr = site.instr().unwrap();
                let detail = graph.detail(instr);
                if matches!(detail, Detail::Flush | Detail::IndirectFlush) {
                    multiple |= found.replace((instr, detail == Detail::Flush)).is_some();
                }
            });
        }
        if multiple { None } else { found }
    }

    fn can_unwrap(&self, condition: Scalar<'_, 'a>, local: [u32; 3], flush: Instr<'a>) -> bool {
        let [yes, no] = self.children.as_slice() else {
            return false;
        };
        let (branch, truth) = if no.items.is_empty() {
            (yes, true)
        } else if yes.items.is_empty() {
            (no, false)
        } else {
            return false;
        };
        // NIR separates basic blocks with ifs and loops. A branch containing
        // only instructions is one flat block.
        condition.thread_zero(truth, local)
            && branch.items.iter().all(|item| {
                item.site.instr() == Some(flush)
                    || (item.pure(condition.graph)
                        && condition.graph.block_local(item.site.instr().unwrap()))
            })
    }
}

// The first non-pure operation after a flush determines its trailing
// barrier. At the end of a branch, continue in its enclosing list.
fn trailing<'a>(graph: &Inspect<'a>, rest: &[Item<'a>], outer: bool) -> bool {
    match rest.iter().find(|item| !item.pure(graph)) {
        None => outer,
        Some(item) => match item.kind {
            Kind::Barrier => false,
            Kind::Jump => graph.detail(item.site.instr().unwrap()) != Detail::Return,
            _ => true,
        },
    }
}

impl<'a> Plan<'a> {
    fn list(
        &mut self,
        read: &Read<'a>,
        graph: &Inspect<'a>,
        list: &List<'a>,
        local: [u32; 3],
        outer: bool,
    ) {
        let mut preceded = false;
        for (index, item) in list.items.iter().enumerate() {
            // The mailbox's final barrier is inserted after the merge phis.
            // Seeing them in the original list must preserve that barrier.
            if item.kind == Kind::Phi || item.pure(graph) {
                continue;
            }
            let after = || trailing(graph, &list.items[index + 1..], outer);
            if item.kind == Kind::If {
                let guard = item.site.flow().unwrap();
                let def = read.operands(item.site)[0].def;
                let condition = Scalar {
                    graph,
                    def,
                    channel: 0,
                    depth: 0,
                };
                if item.barrier() || uniform(read, def, 0) {
                    let post = after();
                    for child in &item.children {
                        self.list(read, graph, child, local, post);
                    }
                } else if let Some((flush, constant_slot)) = item.guarded_flush(graph) {
                    // Removing the guard deletes merge phis, even if both
                    // incoming values were defined before the guard.
                    let merge_phi = list
                        .items
                        .get(index + 1)
                        .is_some_and(|next| next.kind == Kind::Phi);
                    if !merge_phi && item.can_unwrap(condition, local, flush) {
                        self.edits.push(Edit::Promote {
                            flush,
                            guard: Some(guard),
                            before: !preceded,
                            after: after(),
                        });
                        // nir_cf_node_remove stitches the following block into
                        // its predecessor. Mesa's original safe iterator then
                        // reaches the detached, empty block and ends this list.
                        break;
                    }
                    if constant_slot {
                        let fields = *self.mailbox.get_or_insert_with(|| {
                            let active = self.shared.wrapping_add(15) & !15;
                            self.shared = active.wrapping_add(48);
                            Mailbox { active }
                        });
                        self.edits.push(Edit::Mailbox {
                            guard,
                            flush,
                            fields,
                        });
                        preceded = true;
                        continue;
                    }
                }
                preceded = false;
            } else if item.kind == Kind::Other
                && matches!(
                    graph.detail(item.site.instr().unwrap()),
                    Detail::Flush | Detail::IndirectFlush
                )
            {
                let post = after();
                self.edits.push(Edit::Promote {
                    flush: item.site.instr().unwrap(),
                    guard: None,
                    before: !preceded,
                    after: post,
                });
                preceded = post;
            } else {
                // Never descend into a loop to insert collective operations.
                preceded = item.kind == Kind::Barrier;
            }
        }
    }
}

pub(crate) fn plan<'a>(
    read: &Read<'a>,
    graph: &Inspect<'a>,
    body: &List<'a>,
    local: [u32; 3],
    shared: u32,
) -> Plan<'a> {
    let mut result = Plan {
        edits: Vec::new(),
        shared,
        mailbox: None,
    };
    result.list(read, graph, body, local, false);
    result
}

// A single 16-byte-aligned mailbox is reused across guards. Its three
// records hold the active flag, destination rectangle, and source metadata.
#[derive(Clone, Copy)]
pub(crate) struct Mailbox {
    active: u32,
}

impl Mailbox {
    pub(crate) fn initialize(self, msg: Message<'_>) {
        let b = &msg.b;
        msg.when(b.eq(b.local_index(), 0), || {
            msg.store(b.constant(0), self.active);
        });
        msg.barrier();
    }

    pub(crate) fn write<'a>(self, msg: Message<'a>, desc: &Descriptor<'a>) {
        let b = &msg.b;
        let meta = b.vec4(
            b.channel(desc.origin, 0),
            b.channel(desc.origin, 1),
            desc.member,
            desc.lod,
        );
        msg.store(b.constant(1), self.active);
        msg.store(desc.dst, self.active.wrapping_add(16));
        msg.store(meta, self.active.wrapping_add(32));
    }

    pub(crate) fn read<'a>(self, msg: Message<'a>, desc: &Descriptor<'a>) {
        let b = &msg.b;
        msg.barrier();
        msg.when(msg.nonzero(msg.load(self.active, 1)), || {
            let dst = msg.load(self.active.wrapping_add(16), 4);
            let meta = msg.load(self.active.wrapping_add(32), 4);
            let origin = b.vec4(
                b.channel(meta, 0),
                b.channel(meta, 1),
                b.constant(0),
                b.constant(0),
            );
            msg.flush(
                desc,
                [
                    b.constant(desc.slot as i32),
                    dst,
                    b.channel(meta, 2),
                    origin,
                    b.channel(meta, 3),
                ],
            );
        });
        msg.barrier();
    }
}
