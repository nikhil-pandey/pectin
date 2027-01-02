//! Control-flow order and the uniformity checks for emulated 32-lane SIMD groups.

use crate::llvm::{
    Value,
    ir::{Scalar, flow::Block, opcode},
};
use crate::nir::{Local, values::Values};
use crate::storage::{Allocation, Storage};
use core::fmt::Write;
use core::mem::MaybeUninit;

#[derive(Clone, Copy)]
pub(crate) enum Destination<'a> {
    Scalar(Local<'a>),
    Pointer(Local<'a>, Option<Local<'a>>, Option<Local<'a>>),
    Struct(&'a [Option<Local<'a>>]),
}

type Phi<'a> = (Value<'a>, Destination<'a>);

// Keep the two registration orders separate. Incoming edge resolution
// borrows the completed lists while continuing to update the value cache.
#[derive(Default)]
pub(crate) struct PhiList<'a> {
    items: &'a mut [Option<Phi<'a>>],
    len: usize,
}

impl<'a> PhiList<'a> {
    pub(super) fn push(&mut self, storage: &'a Storage, value: Value<'a>, dest: Destination<'a>) {
        if self.len == self.items.len() {
            let Allocation(items) = storage.phi_slots((self.len * 2).max(4));
            items[..self.len].copy_from_slice(self.items);
            self.items = items;
        }
        self.items[self.len] = Some((value, dest));
        self.len += 1;
    }

    pub(crate) fn entries(&self) -> impl Iterator<Item = Phi<'a>> {
        self.items[..self.len]
            .iter()
            .flatten()
            .copied()
            .take_while(|(_, dest)| {
                // A previous diagnostic can leave an incomplete aggregate.
                // Stop before resolving even its first incoming operand.
                !matches!(dest, Destination::Struct(vars) if vars.iter().any(Option::is_none))
            })
    }
}

#[derive(Clone, Copy)]
struct Frame<'m> {
    block: Block<'m>,
    next: usize,
}

// Visit successors in LLVM order. Reverse only the reachable prefix, so
// definitions precede dominated uses even if the input contains dead blocks.
pub(crate) fn reverse_postorder<'m>(
    entry: Block<'m>,
    output: &mut [MaybeUninit<Block<'m>>],
    mut visit: impl FnMut(Block<'m>) -> bool,
) -> u32 {
    let storage = Storage::default();
    let Ok(Allocation(stack)) = storage.array::<Option<Frame>>(output.len()) else {
        return 0;
    };
    let mut depth = 0;
    let mut count = 0;
    let mut current = Frame {
        block: entry,
        next: 0,
    };
    visit(entry);
    loop {
        let next = current
            .block
            .terminator()
            .and_then(|term| term.successors().nth(current.next));
        if let Some(block) = next {
            current.next += 1;
            if visit(block) {
                let Some(parent) = stack.get_mut(depth) else {
                    return 0;
                };
                *parent = Some(current);
                depth += 1;
                current = Frame { block, next: 0 };
            }
            continue;
        }
        let Some(slot) = output.get_mut(count) else {
            return 0;
        };
        slot.write(current.block);
        count += 1;
        if depth == 0 {
            break;
        }
        depth -= 1;
        let Some(parent) = stack[depth].take() else {
            return 0;
        };
        current = parent;
    }
    output[..count].reverse();
    count as u32
}

const MAX_BLOCKS: usize = 256;
const MAX_DEPTH: usize = 64;

struct Uniformity<'a, 'm> {
    blocks: &'a [Block<'m>],
    arguments: u64,
    ancestors: [Value<'m>; MAX_DEPTH],
}

impl<'m> Uniformity<'_, 'm> {
    fn index(&self, block: Block<'m>) -> usize {
        self.blocks
            .iter()
            .position(|&b| b == block)
            .unwrap_or(self.blocks.len())
    }

    // The starting block is reached only via a cycle. Keep the original
    // bounded LIFO stack and successor order, including duplicate edges.
    fn reachable(&self, start: usize, avoid: usize) -> [bool; MAX_BLOCKS] {
        let mut seen = [false; MAX_BLOCKS];
        let mut stack = [0usize; MAX_BLOCKS];
        let mut depth = 0;
        let mut current = start;
        loop {
            if let Some(term) = self.blocks[current].terminator() {
                for block in term.successors().take(MAX_BLOCKS - depth) {
                    stack[depth] = self.index(block);
                    depth += 1;
                }
            }
            loop {
                if depth == 0 {
                    return seen;
                }
                depth -= 1;
                current = stack[depth];
                if current < self.blocks.len() && current != avoid && !seen[current] {
                    seen[current] = true;
                    break;
                }
            }
        }
    }

    fn branch(&mut self, index: usize, depth: usize) -> bool {
        let Some(term) = self.blocks[index].terminator() else {
            return false;
        };
        term.successors().len() <= 1 || term.condition().is_some_and(|v| self.value(v, depth + 1))
    }

    fn value(&mut self, value: Value<'m>, depth: usize) -> bool {
        use opcode::*;
        if !value.present() || depth >= MAX_DEPTH {
            return false;
        }
        if value.constant() {
            return true;
        }
        if let Some(index) = value.argument_index(u64::BITS) {
            return self.arguments & (1u64 << index) != 0;
        }
        let Some(inst) = value.instruction() else {
            return false;
        };
        // A cycle is uniform until an operand or a branch proves otherwise.
        if self.ancestors[..depth].contains(&value) {
            return true;
        }
        self.ancestors[depth] = value;
        match inst.opcode() {
            PHI => {
                if !inst.operands().all(|v| self.value(v, depth + 1)) {
                    return false;
                }
                // Every branch that could select an incoming value must
                // choose the same path for all threads.
                let Some(block) = inst.block() else {
                    return false;
                };
                let target = self.index(block);
                let n = self.blocks.len();
                (0..n).all(|x| {
                    target >= n || !self.reachable(x, n)[target] || self.branch(x, depth + 1)
                })
            }
            LOAD => inst.operands().next().is_some_and(|pointer| {
                pointer.scalar() == Scalar::Pointer(2) && self.value(pointer, depth + 1)
            }),
            CALL => inst.callee_name().starts_with(b"air.get_simdgroup_size."),
            // Arithmetic and logical operators, numeric casts, comparisons,
            // and vector/aggregate operations. air2nir_passes.cpp pins the ranges.
            ADD..=XOR
            | FNEG
            | TRUNC..=FP_EXT
            | BITCAST
            | ICMP
            | FCMP
            | SELECT
            | GET_ELEMENT_PTR
            | EXTRACT_ELEMENT..=INSERT_VALUE
            | FREEZE => inst.operands().all(|v| self.value(v, depth + 1)),
            _ => false,
        }
    }
}

// A threadgroup barrier can be emitted only when all threads execute the
// block equally often. Publishing a value once also requires a non-loop block.
pub(crate) fn block_uniform(block: Block<'_>, arguments: u64) -> (bool, bool) {
    let mut storage = [block; MAX_BLOCKS];
    let Some(blocks) = block.function_blocks(&mut storage) else {
        return (false, false);
    };
    let mut analysis = Uniformity {
        blocks,
        arguments,
        // Branches consume a depth slot before inspecting the condition.
        // Skipped slots must start empty, like the corrected C reference.
        ancestors: [Value::default(); MAX_DEPTH],
    };
    let target = analysis.index(block);
    if target == 0 {
        return (true, false);
    }
    let n = blocks.len();
    if target >= n {
        return (false, false);
    }
    let mut bypass = analysis.reachable(0, target);
    bypass[0] = true;
    for (i, &bb) in blocks.iter().enumerate() {
        if bypass[i] && i != target && bb.terminator().is_none_or(|t| t.successors().len() == 0) {
            return (false, false);
        }
    }
    let forward = analysis.reachable(target, n);
    if !forward[target] {
        return (true, false);
    }
    for (i, &reached) in forward[..n].iter().enumerate() {
        if reached && analysis.reachable(i, n)[target] && !analysis.branch(i, 0) {
            return (false, true);
        }
    }
    (true, true)
}

pub(crate) enum Exit {
    Return,
    Unreachable,
    Jump,
    Unsupported,
}

// A branch in a single-block function has no unstructured Mesa CFG.
pub(crate) fn exit(op: u32, multi: bool, values: &mut Values<'_>) -> Exit {
    match op {
        opcode::RETURN => Exit::Return,
        opcode::UNREACHABLE => Exit::Unreachable,
        opcode::UNCOND_BR | opcode::COND_BR if multi => Exit::Jump,
        opcode::UNCOND_BR | opcode::COND_BR => {
            values
                .error()
                .push(b"internal: branch in a single-block function");
            Exit::Unsupported
        }
        _ => {
            let _ = write!(
                values.error(),
                "terminator opcode {} not supported yet",
                op as i32
            );
            Exit::Unsupported
        }
    }
}
