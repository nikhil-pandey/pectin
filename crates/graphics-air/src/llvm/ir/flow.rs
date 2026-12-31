//! Borrow LLVM basic blocks and terminators for the AIR control-flow queries.

use super::{
    Handle, Instruction, LLVMGetFirstBasicBlock, LLVMIsAArgument, LLVMIsAFunction,
    LLVMIsAInstruction, Value, opcode,
};
use crate::air2nir::{flow, interface::Outputs};
use crate::llvm::{Module, pointer::Table};
use crate::nir::{Builder, calls::Calls, values::Values};
use crate::storage::{Allocation, Storage};
use core::marker::PhantomData;
use core::mem::MaybeUninit;
use core::ptr::null_mut;
use core::slice;

// SAFETY: The functions in llvm-c/Core.h borrow opaque values and blocks.
// All block and argument counts/indices here are C unsigned.
unsafe extern "C" {
    fn LLVMGetBasicBlockParent(block: Handle) -> Handle;
    fn LLVMCountBasicBlocks(function: Handle) -> u32;
    fn LLVMGetBasicBlocks(function: Handle, blocks: *mut Handle);
    fn LLVMGetInstructionParent(instruction: Handle) -> Handle;
    fn LLVMGetBasicBlockTerminator(block: Handle) -> Handle;
    fn LLVMGetNumSuccessors(terminator: Handle) -> u32;
    fn LLVMGetSuccessor(terminator: Handle, index: u32) -> Handle;
    fn LLVMGetCondition(branch: Handle) -> Handle;
    fn LLVMIsAConstant(value: Handle) -> Handle;
    fn LLVMGetParamParent(argument: Handle) -> Handle;
    fn LLVMCountParams(function: Handle) -> u32;
    fn LLVMGetParam(function: Handle, index: u32) -> Handle;
}

#[derive(Clone, Copy, PartialEq, Eq)]
#[repr(transparent)]
pub(crate) struct Block<'m>(Handle, PhantomData<&'m Module>);

#[derive(Clone, Copy)]
pub(crate) struct Terminator<'m>(Instruction<'m>);

impl<'m> Block<'m> {
    pub(crate) fn function_blocks(self, storage: &mut [Self]) -> Option<&[Self]> {
        // SAFETY: Each block belongs to a function in the immutable module.
        // Check capacity before asking LLVM to write all its block handles.
        unsafe {
            let function = LLVMGetBasicBlockParent(self.0);
            if function.is_null() {
                return None;
            }
            let count = LLVMCountBasicBlocks(function) as usize;
            let blocks = storage.get_mut(..count)?;
            LLVMGetBasicBlocks(function, blocks.as_mut_ptr().cast());
            Some(blocks)
        }
    }

    pub(crate) fn terminator(self) -> Option<Terminator<'m>> {
        // SAFETY: LLVM returns the live block's terminator, or null.
        let term = unsafe { LLVMGetBasicBlockTerminator(self.0) };
        (!term.is_null()).then_some(Terminator(Instruction {
            value: Value(term, PhantomData),
        }))
    }
}

impl<'m> Terminator<'m> {
    pub(crate) fn successors(self) -> impl ExactSizeIterator<Item = Block<'m>> {
        let term = self.0.value().0;
        // SAFETY: Only LLVMGetBasicBlockTerminator constructs this type.
        let count = unsafe { LLVMGetNumSuccessors(term) };
        (0..count).map(move |index| {
            // SAFETY: The index is in range and the CFG is immutable.
            Block(unsafe { LLVMGetSuccessor(term, index) }, PhantomData)
        })
    }

    pub(crate) fn condition(self) -> Option<Value<'m>> {
        match self.0.opcode() {
            opcode::COND_BR => {
                // SAFETY: This is a conditional branch in the borrowed module.
                let condition = unsafe { LLVMGetCondition(self.0.value().0) };
                Some(Value(condition, PhantomData))
            }
            opcode::SWITCH => self.0.operands().next(),
            _ => None,
        }
    }
}

impl<'m> Instruction<'m> {
    pub(crate) fn block(self) -> Option<Block<'m>> {
        // SAFETY: The parent of a live instruction borrows the same module.
        let parent = unsafe { LLVMGetInstructionParent(self.value().0) };
        (!parent.is_null()).then_some(Block(parent, PhantomData))
    }
}

impl<'m> Value<'m> {
    pub(crate) fn constant(self) -> bool {
        // SAFETY: The type inquiry accepts any live value.
        self.present() && !unsafe { LLVMIsAConstant(self.0) }.is_null()
    }

    pub(crate) fn argument_index(self, limit: u32) -> Option<u32> {
        // SAFETY: Query a parent only for an argument. Iterate over the
        // verified prefix of its function's immutable argument list.
        unsafe {
            if !self.present() || LLVMIsAArgument(self.0).is_null() {
                return None;
            }
            let function = LLVMGetParamParent(self.0);
            if function.is_null() {
                return None;
            }
            let count = LLVMCountParams(function).min(limit);
            (0..count).find(|&i| LLVMGetParam(function, i) == self.0)
        }
    }

    pub(crate) fn instruction(self) -> Option<Instruction<'m>> {
        // SAFETY: Only a verified instruction yields an Instruction.
        (self.present() && !unsafe { LLVMIsAInstruction(self.0) }.is_null())
            .then_some(Instruction { value: self })
    }
}

/// # Safety
/// Supply an attached block from a live immutable function and a separate,
/// aligned, writable bool for the cycle flag, as in air2nir.c.
// SAFETY: Sole definition of mf_air_block_uniform in air_analysis.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_block_uniform(
    block: Block<'_>,
    uniform_args: u64,
    in_cycle: *mut bool,
) -> bool {
    let (uniform, cycle) = flow::block_uniform(block, uniform_args);
    // SAFETY: The caller reserves this slot for the duration of the query.
    unsafe { in_cycle.write(cycle) };
    uniform
}

/// # Safety
/// Supply a live immutable function and a disjoint, writable array of
/// capacity LLVMBasicBlockRef slots. The callback must accept every block
/// of this function, update only the supplied visited set and never unwind.
// SAFETY: Sole comparison definition of mf_air_block_order in air_analysis.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_block_order<'m>(
    function: Value<'m>,
    out: *mut MaybeUninit<Block<'m>>,
    capacity: u32,
    seen: Handle,
    visit: unsafe extern "C" fn(Handle, Block<'m>) -> bool,
) -> u32 {
    // SAFETY: The caller reserves all capacity slots for this query.
    // Only blocks reached from this function are passed to visit.
    unsafe { order(function, out, capacity, |block| visit(seen, block)) }
}

/// # Safety
/// The output has capacity writable slots disjoint from the live module.
unsafe fn order<'m>(
    function: Value<'m>,
    out: *mut MaybeUninit<Block<'m>>,
    capacity: u32,
    visit: impl FnMut(Block<'m>) -> bool,
) -> u32 {
    if capacity == 0 || out.is_null() || !function.present() {
        return 0;
    }
    // SAFETY: The LLVM function and its blocks stay live for this traversal.
    let first = unsafe {
        if LLVMIsAFunction(function.0).is_null() {
            return 0;
        }
        LLVMGetFirstBasicBlock(function.0)
    };
    if first.is_null() {
        return 0;
    }
    // SAFETY: The caller supplies an exclusive array of opaque pointers.
    // A u32 slot count fits in isize bytes on the driver's 64-bit targets.
    let output = unsafe { slice::from_raw_parts_mut(out, capacity as usize) };
    flow::reverse_postorder(Block(first, PhantomData), output, visit)
}

// SAFETY: llvm-c/Core.h, nir.h and the AIR adapters use opaque pointers. Each adapter
// operates on a single live function and its exclusive Mesa builder.
unsafe extern "C" {
    fn pectin_air_init_blocks(ctx: Handle, multi: bool) -> Handle;
    fn pectin_air_map_block(ctx: Handle, source: Block<'_>, target: Handle);
    fn pectin_nir_append_block(builder: Builder<'_>) -> Handle;
    fn nir_lower_goto_ifs(shader: Handle) -> bool;
    fn nir_lower_vars_to_ssa(shader: Handle) -> bool;
    fn LLVMCountIncoming(phi: Handle) -> u32;
    fn LLVMGetIncomingBlock(phi: Handle, index: u32) -> Handle;
    fn LLVMGetIncomingValue(phi: Handle, index: u32) -> Handle;
    fn pectin_air_begin_block(ctx: Handle, block: Handle);
    fn pectin_air_end_block(ctx: Handle, block: Handle);
    fn pectin_air_jump(ctx: Handle, yes: Handle, condition: Handle, no: Handle);
    fn pectin_air_phi_cursor(ctx: Handle, pred: Handle) -> bool;
}

struct Emitter<'a, 's> {
    ctx: Handle,
    outputs: &'s Outputs<'a>,
    calls: &'s mut Calls<'a>,
    blocks: &'s [Block<'a>],
    multi: bool,
    values: &'s mut Values<'a>,
}

impl<'a> Emitter<'a, '_> {
    fn blocks(&mut self) -> bool {
        for &block in self.blocks {
            let term = block.terminator();
            // SAFETY: Each ordered block already has a Mesa block. Emission
            // updates only the native context, never LLVM's instruction list.
            unsafe {
                pectin_air_begin_block(self.ctx, block.0);
                let mut inst = super::LLVMGetFirstInstruction(block.0);
                let stop = term.map_or(null_mut(), |t| t.0.value().0);
                while !inst.is_null() && inst != stop {
                    let value = Value(inst, PhantomData);
                    if !self.values.emit_instruction(
                        Instruction { value },
                        self.outputs,
                        self.calls,
                    ) {
                        return false;
                    }
                    inst = super::LLVMGetNextInstruction(inst);
                }
                let Some(term) = term else { break };
                if self.multi {
                    pectin_air_end_block(self.ctx, block.0);
                }
                let op = term.0.opcode();
                let emitted = match flow::exit(op, self.multi, self.values) {
                    flow::Exit::Return | flow::Exit::Unreachable => {
                        let ok = op != opcode::RETURN
                            || self
                                .values
                                .emit_instruction(term.0, self.outputs, self.calls);
                        if self.multi {
                            // Close the block even after a failed return store.
                            pectin_air_jump(self.ctx, null_mut(), null_mut(), null_mut());
                        }
                        ok
                    }
                    flow::Exit::Jump => {
                        // Both branch forms have a first successor. The
                        // conditional form alone has a second and a predicate.
                        let yes = LLVMGetSuccessor(stop, 0);
                        let (condition, no) = if let Some(cond) = term.condition() {
                            // Resolve even when both edges have the same successor.
                            let condition =
                                self.values.plain(cond).map_or(null_mut(), |d| d.as_ptr());
                            (condition, LLVMGetSuccessor(stop, 1))
                        } else {
                            (null_mut(), null_mut())
                        };
                        if self.values.failed() {
                            return false;
                        }
                        let no = if yes == no { null_mut() } else { no };
                        pectin_air_jump(self.ctx, yes, condition, no);
                        true
                    }
                    flow::Exit::Unsupported => false,
                };
                if !emitted {
                    return false;
                }
            }
        }
        true
    }

    fn stores(&mut self, phis: &flow::PhiList<'a>) -> bool {
        for (phi, dest) in phis.entries() {
            let aggregate = matches!(dest, flow::Destination::Struct(_));
            // SAFETY: Only recorded LLVM phis reach this pass. Each pair
            // belongs to this immutable function and the loop checks bounds.
            unsafe {
                for edge in 0..LLVMCountIncoming(phi.0) {
                    let pred = LLVMGetIncomingBlock(phi.0, edge);
                    let value = Value(LLVMGetIncomingValue(phi.0, edge), PhantomData);
                    // Ignore dead predecessors before resolving their inputs.
                    if (aggregate && value.undef_or_poison())
                        || !pectin_air_phi_cursor(self.ctx, pred)
                    {
                        continue;
                    }
                    if !self.values.store_phi(phi, dest, value) {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// # Safety
/// The entry and its metadata belong to one immutable module. The
/// initialized bindings, cache, builder and optional tile state belong to
/// the exclusive translation context. The same-block callback only reads
/// its block map and never reenters translation.
pub(super) unsafe fn emit<'a>(
    ctx: Handle,
    shader: Handle,
    function: Value<'a>,
    outputs: &Outputs<'a>,
    values: &mut Values<'a>,
    calls: &mut Calls<'a>,
) -> bool {
    // SAFETY: The entry's block list remains immutable through emission.
    let capacity = unsafe { LLVMCountBasicBlocks(function.0) };
    let multi = capacity > 1;
    let storage = Storage::default();
    let Ok(Allocation(slots)) = storage.array::<Handle>(capacity as usize) else {
        values.error().push(b"cannot order function blocks");
        return false;
    };
    // SAFETY: The array holds exactly capacity aligned pointer slots.
    // Release the fresh visited set before mapping any blocks.
    let count = unsafe {
        let mut seen = Table::new(ctx);
        order(function, slots.as_mut_ptr().cast(), capacity, |block| {
            !seen.seen(block.0, true)
        })
    };
    if count == 0 {
        values.error().push(b"cannot order function blocks");
        return false;
    }
    // SAFETY: The initialized prefix contains exactly the reachable blocks
    // in reverse postorder. Mapping borrows this immutable slice and creates
    // shader-owned NIR blocks for the call state to inspect.
    let blocks =
        unsafe { slice::from_raw_parts(slots.as_ptr().cast::<Block<'a>>(), count as usize) };
    // SAFETY: All targets and the map belong to this entry. The shader's
    // first block already exists. Append one block per subsequent source.
    unsafe {
        let first = pectin_air_init_blocks(ctx, multi);
        pectin_air_map_block(ctx, blocks[0], first);
        for &source in &blocks[1..] {
            pectin_air_map_block(ctx, source, pectin_nir_append_block(values.b));
        }
    }
    if multi {
        values.info().blocks = count;
    }
    let mut emitter = Emitter {
        ctx,
        outputs,
        calls,
        blocks,
        multi,
        values,
    };
    // Emit stores in program order, with scalar and pointer phis before
    // aggregates. Each goes just after the predecessor's end marker.
    if emitter.blocks() {
        let phis = core::mem::take(&mut emitter.values.phis);
        let aggregates = core::mem::take(&mut emitter.values.aggregate_phis);
        if emitter.stores(&phis) {
            emitter.stores(&aggregates);
        }
    }
    if values.failed() {
        return false;
    }
    if multi {
        // SAFETY: All blocks and incoming stores now belong to the shader.
        unsafe {
            nir_lower_goto_ifs(shader);
            nir_lower_vars_to_ssa(shader);
        }
    }
    true
}
