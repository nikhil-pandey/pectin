//! Independent control-flow queries from graphics/compiler/air2nir.c at 2c3d612.
use super::super::flow::{Block, order};
use super::super::{Handle, LLVMGetPointerAddressSpace, LLVMTypeOf, Value, opcode};
use super::{Counts, Function};
use crate::air2nir::flow;
use core::mem::MaybeUninit;
use std::collections::HashSet;
use std::{vec, vec::Vec};

// SAFETY: LLVM owns each block for the lifetime of the immutable module.
// A Block is a transparent LLVMBasicBlockRef, and the counts are C unsigned.
unsafe extern "C" {
    fn LLVMGetEntryBasicBlock<'m>(function: Value<'m>) -> Block<'m>;
    fn LLVMCountBasicBlocks(function: Handle) -> u32;
    fn LLVMGetBasicBlocks(function: Handle, blocks: *mut Handle);
}

fn postorder(entry: Block<'_>) -> Vec<Block<'_>> {
    let mut seen = HashSet::from([entry]);
    let mut stack = vec![(entry, 0)];
    let mut post = Vec::new();
    while let Some((block, next)) = stack.last_mut() {
        if let Some(child) = block
            .terminator()
            .and_then(|term| term.successors().nth(*next))
        {
            *next += 1;
            if seen.insert(child) {
                stack.push((child, 0));
            }
        } else {
            post.push(*block);
            stack.pop();
        }
    }
    post
}

fn compare_order<'m>(function: Function<'m>, entry: Block<'m>, capacity: u32) {
    let expected = postorder(entry);
    let mut actual = vec![MaybeUninit::new(entry); capacity as usize];
    let mut seen = HashSet::new();
    // SAFETY: The live function has exactly capacity blocks, and the
    // destination array is exclusive for the duration of the traversal.
    let count = unsafe {
        order(function.value, actual.as_mut_ptr(), capacity, |block| {
            seen.insert(block)
        })
    } as usize;
    assert_ne!(count, 0);
    assert_eq!(expected.len(), count);
    assert_eq!(seen.len(), count);
    for (block, slot) in expected.iter().rev().zip(&actual) {
        // SAFETY: Every slot was initialized with the valid entry block.
        assert!(*block == unsafe { slot.assume_init() });
    }
}

struct Uniformity<'s, 'm> {
    blocks: &'s [Block<'m>],
    args: u64,
    ancestors: [Value<'m>; 64],
}

impl<'m> Uniformity<'_, 'm> {
    // Visit successors in LLVM order using the original bounded LIFO.
    // Reaching the starting block requires a cycle.
    fn reachable(&self, start: Block<'m>, avoid: Option<Block<'m>>) -> HashSet<Block<'m>> {
        let mut seen = HashSet::new();
        let mut stack = Vec::new();
        let push = |block: Block<'m>, stack: &mut Vec<Block<'m>>| {
            if let Some(term) = block.terminator() {
                stack.extend(term.successors().take(256 - stack.len()));
            }
        };
        push(start, &mut stack);
        while let Some(block) = stack.pop() {
            if Some(block) != avoid && seen.insert(block) {
                push(block, &mut stack);
            }
        }
        seen
    }

    fn branch(&mut self, block: Block<'m>, depth: usize) -> bool {
        let Some(term) = block.terminator() else {
            return false;
        };
        if term.successors().len() <= 1 {
            return true;
        }
        term.condition()
            .is_some_and(|cond| self.value(cond, depth + 1))
    }

    fn value(&mut self, v: Value<'m>, depth: usize) -> bool {
        use opcode::*;
        if !v.present() || depth >= 64 {
            return false;
        }
        if v.constant() {
            return true;
        }
        if let Some(i) = v.argument_index(64) {
            return self.args >> i & 1 != 0;
        }
        let Some(inst) = v.instruction() else {
            return false;
        };
        if self.ancestors[..depth].contains(&v) {
            return true;
        }
        self.ancestors[depth] = v;
        match inst.opcode() {
            PHI => {
                if !inst.incoming().all(|value| self.value(value, depth + 1)) {
                    return false;
                }
                let dest = inst.block().unwrap();
                for &block in self.blocks {
                    if self.reachable(block, None).contains(&dest) && !self.branch(block, depth + 1)
                    {
                        return false;
                    }
                }
                true
            }
            LOAD => {
                let pointer = inst.operands().next().unwrap();
                // SAFETY: A verified load always has a pointer as operand zero.
                let space = unsafe { LLVMGetPointerAddressSpace(LLVMTypeOf(pointer.0)) };
                space == 2 && self.value(pointer, depth + 1)
            }
            CALL => inst.callee_name().starts_with(b"air.get_simdgroup_size."),
            ADD | FADD | SUB | FSUB | MUL | FMUL | UDIV | SDIV | FDIV | UREM | SREM | FREM
            | SHL | LSHR | ASHR | AND | OR | XOR | FNEG | TRUNC | ZEXT | SEXT | FP_TO_UI
            | FP_TO_SI | UI_TO_FP | SI_TO_FP | FP_TRUNC | FP_EXT | BITCAST | ICMP | FCMP
            | SELECT | GET_ELEMENT_PTR | EXTRACT_ELEMENT | INSERT_ELEMENT | SHUFFLE_VECTOR
            | EXTRACT_VALUE | INSERT_VALUE | FREEZE => {
                inst.operands().all(|v| self.value(v, depth + 1))
            }
            _ => false,
        }
    }

    fn block(&mut self, block: Block<'m>) -> (bool, bool) {
        if self.blocks.len() > 256 {
            return (false, false);
        }
        let entry = self.blocks[0];
        if block == entry {
            return (true, false);
        }
        // No return may be reachable without passing through the target.
        let mut seen = self.reachable(entry, Some(block));
        seen.insert(entry);
        for &other in &seen {
            if other
                .terminator()
                .is_none_or(|term| term.successors().len() == 0)
            {
                return (false, false);
            }
        }
        let seen = self.reachable(block, None);
        if !seen.contains(&block) {
            return (true, false);
        }
        for &other in self.blocks {
            if seen.contains(&other)
                && self.reachable(other, None).contains(&block)
                && !self.branch(other, 0)
            {
                return (false, true);
            }
        }
        (true, true)
    }
}

pub(super) fn compare(function: Function<'_>, counts: &mut Counts) {
    // SAFETY: The module iterator skips declarations. The destination has
    // space for every block and LLVM never transfers block ownership.
    let blocks = unsafe {
        let capacity = LLVMCountBasicBlocks(function.value.0);
        assert_ne!(capacity, 0);
        let entry = LLVMGetEntryBasicBlock(function.value);
        compare_order(function, entry, capacity);
        counts.orders += 1;
        let mut blocks = vec![entry; capacity as usize];
        LLVMGetBasicBlocks(function.value.0, blocks.as_mut_ptr().cast());
        blocks
    };
    for &block in &blocks {
        for args in [0, 1, 0xaaaa_aaaa_aaaa_aaaa, u64::MAX] {
            // Branches consume a depth slot. Unused slots must not appear
            // to contain live ancestors during cycle detection.
            let mut expected = Uniformity {
                blocks: &blocks,
                args,
                ancestors: [Value::default(); 64],
            };
            assert_eq!(expected.block(block), flow::block_uniform(block, args));
            counts.uniformity += 1;
        }
    }
}
