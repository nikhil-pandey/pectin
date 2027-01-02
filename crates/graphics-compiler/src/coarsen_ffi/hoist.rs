//! Read an immutable workgroup tree, then apply its non-overlapping imageblock
//! edits in order. Only this driver can remove a guard or position a cursor.
//! Scalar reads from mfcs_hoist.h at 3c1e2f4d. Mesa 26.3.2 src/compiler/nir/nir.h.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.

use super::{Builder, Ctx, Def, Emit, Flow, Graph, Instr, Ops, Read, Site};
use crate::coarsen::{
    List,
    hoist::{self, Edit},
};
use crate::sampling_nir::{Alu, instruction, lower::Inputs};
use core::mem::offset_of;
use pectin_graphics_v3d::compiler::NirAlu;

mod edits;
#[cfg(native_texture_test)]
pub(super) mod reference;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Scalar<'a> {
    value: Def<'a>,
    channel: u32,
}

const _: () = {
    assert!(size_of::<Scalar>() == 16 && align_of::<Scalar>() == 8);
    assert!(offset_of!(Scalar, value) == 0 && offset_of!(Scalar, channel) == 8);
};

// SAFETY: compiler_abi.c checks nir_scalar and supplies the address of
// Mesa's width-aware constant reader.
unsafe extern "C" {
    safe static pectin_sample_inline_scalar_as_uint: unsafe extern "C" fn(Scalar<'_>) -> u64;
}

#[derive(Default)]
struct ScalarFields<'a> {
    name: &'static [u8],
    literal: u32,
    ty: u8,
    bits: u8,
    alu: Option<NirAlu<'a>>,
}

impl<'a> ScalarFields<'a> {
    /// # Safety
    /// Request only active swizzles from an inspected ALU producer.
    unsafe fn input(&self, index: u32, channel: u32) -> (Option<Def<'a>>, u8) {
        let alu = self.alu.as_ref().expect("ALU operand");
        // SAFETY: This source belongs to the borrowed graph. The checked
        // ALU view verifies both indices before reading the selected lane.
        unsafe {
            let (source, swizzle) = alu.input(index, channel);
            (Def::from_raw(source), swizzle)
        }
    }
}

impl<'a> Scalar<'a> {
    pub(crate) fn new(value: Def<'a>, channel: u32) -> Self {
        Self { value, channel }
    }

    /// # Safety
    /// Keep this value's producer and inputs live throughout the read.
    unsafe fn inspect(self) -> ScalarFields<'a> {
        let (count, bits) = self.value.shape();
        if self.channel >= u32::from(count) {
            return ScalarFields::default();
        }
        let producer = super::analysis::workgroup().producer(self.value).0.as_ptr();
        // SAFETY: The workgroup reader checks list membership. Only the
        // matching instruction kind exposes each borrowed payload.
        unsafe {
            let mut fields = ScalarFields {
                ty: instruction::tag(producer),
                ..ScalarFields::default()
            };
            match fields.ty {
                5 => {
                    fields.bits = bits;
                    fields.literal = pectin_sample_inline_scalar_as_uint(self) as u32;
                }
                instruction::INTRINSIC => fields.name = Inputs::new(producer).name(),
                0 => {
                    let alu = NirAlu::read(producer).expect("ALU producer");
                    fields.name = alu.name();
                    fields.alu = Some(alu);
                }
                _ => {}
            }
            fields
        }
    }

    /// # Safety
    /// The shader must retain all source producers without edits.
    pub(crate) unsafe fn step(self) -> hoist::Step<Def<'a>> {
        // SAFETY: The caller holds the immutable graph throughout this step.
        let fields = unsafe { self.inspect() };
        hoist::Step::read(
            fields.ty,
            fields.name,
            fields.literal,
            fields.bits,
            fields.alu.as_ref().map_or(0, NirAlu::input_count),
            self.channel,
            // SAFETY: The matcher requests only active operands of the
            // selected opcode, including channel zero of each vector source.
            |index, component| unsafe { fields.input(index, component) },
        )
    }
}

pub(crate) struct Descriptor<'a> {
    pub(crate) dst: Def<'a>,
    pub(crate) member: Def<'a>,
    pub(crate) origin: Def<'a>,
    pub(crate) lod: Def<'a>,
    pub(crate) slot: u32,
    format: u32,
}

pub(crate) struct Inspect<'a>(&'a Ops<'a>);

impl<'a> Inspect<'a> {
    pub(crate) fn step(&self, value: Def<'a>, channel: u32) -> hoist::Step<Def<'a>> {
        // SAFETY: The graph remains immutable throughout planning.
        unsafe { Scalar::new(value, channel).step() }
    }

    pub(crate) fn block_local(&self, instr: Instr<'a>) -> bool {
        // SAFETY: The use list and all blocks remain live during planning.
        unsafe { edits::block_local(self.0, instr) }
    }
}

pub(crate) struct Message<'a> {
    pub(crate) b: Emit<'a>,
}

impl<'a> Message<'a> {
    fn alu(&self) -> Alu<'a> {
        // SAFETY: Each message finishes before the workgroup cursor is reused.
        unsafe { Alu::workgroup(self.b.builder.0.as_ptr()) }
    }

    fn check_operand(&self, value: Def<'a>, allowed: &[u32]) {
        // SAFETY: wg_shape verifies the producer is attached to this shader.
        let shape = unsafe { (self.b.ops.shape)(value) };
        assert!(shape.bits == 32 && allowed.contains(&shape.components));
    }

    pub(crate) fn barrier(&self) {
        self.alu().shared_barrier(true);
    }

    pub(crate) fn store(&self, value: Def<'a>, offset: u32) {
        self.check_operand(value, &[1, 4]);
        assert!(offset.is_multiple_of(16));
        let address = self.b.constant(offset as i32);
        let mask = (1 << value.shape().0) - 1;
        self.alu().store_shared(value, address, 0, 16, 0, mask);
    }

    pub(crate) fn load(&self, offset: u32, components: u32) -> Def<'a> {
        assert!(matches!(components, 1 | 4) && offset.is_multiple_of(16));
        let address = self.b.constant(offset as i32);
        self.alu().load_shared(components, 32, address, 0, 16, 0)
    }

    pub(crate) fn nonzero(&self, value: Def<'a>) -> Def<'a> {
        self.check_operand(value, &[1]);
        self.alu().nonzero(value)
    }

    pub(crate) fn when(&self, condition: Def<'a>, body: impl FnOnce()) {
        // SAFETY: wg_shape checks that the condition's producer is attached.
        let shape = unsafe { (self.b.ops.shape)(condition) };
        assert!(shape.components == 1 && shape.bits == 1);
        // SAFETY: A scalar condition in the current shader opens the branch.
        let guard = unsafe { (self.b.ops.push_if)(self.b.builder, condition) }
            .expect("Mesa could not open a mailbox guard");
        body();
        // SAFETY: No safe operation can reposition this builder or leave a
        // nested guard open, so this is the matching branch.
        unsafe { (self.b.ops.pop_if)(self.b.builder, guard) }
    }

    pub(crate) fn flush(&self, desc: &Descriptor<'a>, values: [Def<'a>; 5]) {
        let [slot, dst, member, origin, lod] = values;
        for scalar in [slot, member, lod] {
            self.check_operand(scalar, &[1]);
        }
        self.check_operand(dst, &[4]);
        self.check_operand(origin, &[4]);
        self.alu().imageblock_store(values, desc.format, true);
    }
}

/// # Safety
/// Supply the immutable workgroup table from mfcs_coarsen.h, the
/// initialized entry point in a fresh exclusive context for a valid compute
/// shader, and its three logical dimensions. Callbacks must respect the Mesa
/// tags, operand widths and lifetimes, run synchronously, retain no pointers
/// to Rust storage, and never unwind. Every deferred store must have the five
/// live sources emitted by the AIR slice store.
pub(super) unsafe fn apply<'a>(
    ops: &'a Ops<'a>,
    ctx: Ctx<'a>,
    local: &[u32; 3],
    shared: u32,
) -> u32 {
    let plan = {
        let graph = Graph {
            read: Read(ops),
            ctx,
        };
        let body = List::read(&graph, None, false);
        hoist::plan(graph.read(), &Inspect(ops), &body, *local, shared)
    };

    // Each edit owns one original flush. Promoted guards have no other
    // edits in their subtree. Mesa can merge blocks, but no block identities
    // or cursors survive between edits.
    let message = |builder| Message {
        b: Emit { ops, builder },
    };
    for edit in plan.edits {
        match edit {
            Edit::Promote {
                flush,
                guard,
                before,
                after,
            } => {
                // SAFETY: The attached store is promoted exactly once. An
                // optional guard is its immediate parent and has no escaping
                // definitions. No subsequent edit refers to that guard.
                unsafe { edits::promote(flush, guard, before, after) };
            }
            Edit::Mailbox {
                guard,
                flush,
                fields,
            } => {
                // SAFETY: The live store has a constant slot and five inputs.
                let desc = unsafe { edits::descriptor(flush) };
                // SAFETY: This original if remains linked. Each scoped builder
                // is consumed before the next call overwrites the cursor.
                let before = unsafe { (ops.at_site)(ctx, Site::control(guard)) }
                    .expect("Mesa could not position the mailbox initializer");
                fields.initialize(message(before));
                // SAFETY: Initializing the mailbox preserves the guarded store.
                let inside = unsafe { (ops.at_site)(ctx, Site::instruction(flush)) }
                    .expect("Mesa could not position the mailbox writer");
                fields.write(message(inside), &desc);
                // SAFETY: The descriptor stores now precede the original flush.
                // This removes it exactly once. Only slot and format are
                // reused after removal. Both were copied by value.
                let after = unsafe { edits::after_guard(ctx, guard, flush) };
                fields.read(message(after), &desc);
            }
        }
    }
    plan.shared
}

#[cfg(native_texture_test)]
impl Scalar<'_> {
    /// # Safety
    /// Keep all source producers unchanged during the independent walk.
    pub(crate) unsafe fn fixture_constant(self, depth: u8) -> Option<u32> {
        if depth > 12 {
            return None;
        }
        // SAFETY: The preceding depth check bounds the graph walk.
        // The shader retains this producer and all of its inputs.
        let fields = unsafe { self.inspect() };
        if fields.ty == 5 {
            return matches!(fields.bits, 1 | 8 | 16 | 32).then_some(fields.literal);
        }
        if fields.ty != 0 {
            return None;
        }
        let (index, component) = match fields.name {
            b"mov" | b"u2u8" | b"u2u16" | b"u2u32" | b"i2i8" | b"i2i16" | b"i2i32" => {
                (0, self.channel)
            }
            b"vec2" | b"vec3" | b"vec4" => (self.channel, 0),
            _ => return None,
        };
        // SAFETY: The selected operand matches the inspected ALU shape.
        // The same shader owns its swizzle and source definition.
        unsafe {
            let (source, swizzle) = fields.input(index, component);
            Scalar::new(source?, swizzle.into()).fixture_constant(depth + 1)
        }
    }
}
