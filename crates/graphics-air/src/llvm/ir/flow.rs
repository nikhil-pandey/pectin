//! Borrow LLVM basic blocks and terminators for the AIR control-flow queries.

use super::{
    Handle, Instruction, LLVMGetFirstBasicBlock, LLVMIsAArgument, LLVMIsAFunction,
    LLVMIsAInstruction, Value, opcode,
};
use crate::air2nir::{flow, pointer};
use crate::llvm::{
    Module,
    pointer::{Cache, Pointer},
    translate::pectin_air_error,
};
use crate::nir::{Builder, Local, PointerStore};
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
// SAFETY: Sole definition of mf_air_block_order in air_analysis.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_block_order<'m>(
    function: Value<'m>,
    out: *mut MaybeUninit<Block<'m>>,
    capacity: u32,
    seen: Handle,
    visit: unsafe extern "C" fn(Handle, Block<'m>) -> bool,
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
    flow::reverse_postorder(Block(first, PhantomData), output, |block| {
        // SAFETY: Only blocks reached from this function's entry are passed.
        unsafe { visit(seen, block) }
    })
}

// SAFETY: llvm-c/Core.h and air2nir.c use opaque pointers. Each adapter
// operates on a single live function and its exclusive Mesa builder.
unsafe extern "C" {
    fn LLVMCountIncoming(phi: Handle) -> u32;
    fn LLVMGetIncomingBlock(phi: Handle, index: u32) -> Handle;
    fn LLVMGetIncomingValue(phi: Handle, index: u32) -> Handle;
    fn pectin_air_begin_block(ctx: Handle, block: Handle);
    fn pectin_air_end_block(ctx: Handle, block: Handle);
    fn pectin_air_emit_instruction(ctx: Handle, inst: Handle, outputs: Handle) -> bool;
    fn pectin_air_record_pointer_phi(
        ctx: Handle,
        inst: Handle,
        root: Pointer,
        offset: Handle,
        which: Handle,
        nonnull: Handle,
    );
    fn pectin_air_jump(ctx: Handle, yes: Handle, condition: Handle, no: Handle) -> bool;
    fn pectin_air_bad_terminator(ctx: Handle, opcode: u32);
    fn pectin_air_phi(ctx: Handle, aggregate: bool, index: u32) -> Handle;
    fn pectin_air_write_phi<'a>(
        ctx: Handle,
        aggregate: bool,
        index: u32,
        pred: Handle,
        value: Handle,
        pointer: *mut PointerStore<'a>,
        ready: &mut bool,
    ) -> bool;
}

struct Emitter<'a> {
    ctx: Handle,
    outputs: Handle,
    blocks: &'a [Block<'a>],
    multi: bool,
    builder: Builder<'a>,
    cache: Cache<'a>,
}

impl<'a> Emitter<'a> {
    fn emit(&mut self, inst: Instruction<'a>) -> bool {
        let value = inst.value();
        if inst.opcode() != opcode::PHI || !value.is_pointer() {
            // SAFETY: This instruction belongs to the current block and
            // the native context owns its builder and output bindings.
            return unsafe { pectin_air_emit_instruction(self.ctx, value.0, self.outputs) };
        }
        let phi = match pointer::phi(&mut self.cache, value, self.builder) {
            Ok(phi) => phi,
            Err(message) => {
                // SAFETY: The diagnostic is static and the context is live.
                unsafe { pectin_air_error(self.ctx, message.as_ptr()) };
                return false;
            }
        };
        // SAFETY: Each present local belongs to this function. The native
        // adapter records the phi and loads its temporaries at this cursor.
        unsafe {
            pectin_air_record_pointer_phi(
                self.ctx,
                value.0,
                phi.root,
                phi.offset.map_or(null_mut(), Local::as_ptr),
                phi.which.map_or(null_mut(), Local::as_ptr),
                phi.nonnull.map_or(null_mut(), Local::as_ptr),
            );
        }
        true
    }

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
                    if !self.emit(Instruction { value }) {
                        return false;
                    }
                    inst = super::LLVMGetNextInstruction(inst);
                }
                let Some(term) = term else { break };
                if self.multi {
                    pectin_air_end_block(self.ctx, block.0);
                }
                let op = term.0.opcode();
                let emitted = match flow::exit(op, self.multi) {
                    flow::Exit::Return | flow::Exit::Unreachable => {
                        let ok = op != opcode::RETURN
                            || pectin_air_emit_instruction(self.ctx, stop, self.outputs);
                        let jumped = !self.multi
                            || pectin_air_jump(self.ctx, null_mut(), null_mut(), null_mut());
                        ok && jumped
                    }
                    flow::Exit::Jump => {
                        // Both branch forms have a first successor. The
                        // conditional form alone has a second and a predicate.
                        let yes = LLVMGetSuccessor(stop, 0);
                        if let Some(cond) = term.condition() {
                            pectin_air_jump(self.ctx, yes, cond.0, LLVMGetSuccessor(stop, 1))
                        } else {
                            pectin_air_jump(self.ctx, yes, null_mut(), null_mut())
                        }
                    }
                    flow::Exit::Unsupported => {
                        pectin_air_bad_terminator(self.ctx, op);
                        false
                    }
                };
                if !emitted {
                    return false;
                }
            }
        }
        true
    }

    fn stores(&self, aggregate: bool) -> bool {
        for index in 0..u32::MAX {
            // SAFETY: Only recorded phis have non-null entries. Each incoming
            // pair belongs to this immutable function. The native adapter
            // ignores unreachable predecessors without a placeholder.
            unsafe {
                let phi = pectin_air_phi(self.ctx, aggregate, index);
                if phi.is_null() {
                    break;
                }
                let pointer = Value(phi, PhantomData).is_pointer();
                for edge in 0..LLVMCountIncoming(phi) {
                    let pred = LLVMGetIncomingBlock(phi, edge);
                    let value = Value(LLVMGetIncomingValue(phi, edge), PhantomData);
                    if aggregate && value.undef_or_poison() {
                        continue;
                    }
                    let mut store = MaybeUninit::uninit();
                    let out = if pointer {
                        store.as_mut_ptr()
                    } else {
                        null_mut()
                    };
                    let mut ready = false;
                    let ok = pectin_air_write_phi(
                        self.ctx, aggregate, index, pred, value.0, out, &mut ready,
                    );
                    // SAFETY: Only reachable pointer edges with a resolved
                    // input set ready, after initializing the entire record
                    // with addresses and locals from this shader. A lookup
                    // may have set the first error while returning a value.
                    if ready && let Err(message) = store.assume_init().emit(self.builder) {
                        pectin_air_error(self.ctx, message.as_ptr());
                        return false;
                    }
                    if !ok {
                        return false;
                    }
                }
            }
        }
        true
    }
}

/// # Safety
/// ctx and outputs belong to one exclusive translation. order contains
/// count live, reachable blocks whose successors are all mapped in ctx.
/// The array and LLVM module stay immutable throughout emission. The
/// builder belongs to ctx. The matching cache callbacks from air2nir.c
/// must bracket each walk with table creation and destruction, accept
/// live values synchronously, leave LLVM untouched and retain no outputs.
// SAFETY: Sole definition of mf_air_emit_blocks in air2nir.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_emit_blocks<'a>(
    ctx: Handle,
    outputs: Handle,
    order: *const Block<'a>,
    count: u32,
    multi: bool,
    builder: Builder<'a>,
    cache: Cache<'a>,
) {
    // SAFETY: The caller lends the initialized prefix in reverse postorder.
    let blocks = unsafe { slice::from_raw_parts(order, count as usize) };
    let mut emitter = Emitter {
        ctx,
        outputs,
        blocks,
        multi,
        builder,
        cache,
    };
    // Emit stores in program order, with scalar and pointer phis before
    // aggregates. Each goes just after the predecessor's end marker.
    if emitter.blocks() && emitter.stores(false) {
        emitter.stores(true);
    }
}
