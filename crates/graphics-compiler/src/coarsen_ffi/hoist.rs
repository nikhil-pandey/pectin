//! Read an immutable workgroup tree, then apply its non-overlapping imageblock
//! edits in order. Only this driver can remove a guard or position a cursor.

use super::{Builder, Ctx, Def, Emit, Flow, Graph, Instr, Ops, Read, Site};
use crate::coarsen::{
    List,
    hoist::{self, Edit},
};
use core::mem::{MaybeUninit, offset_of};

#[cfg(native_texture_test)]
pub(super) mod reference;

#[repr(C)]
struct ScalarFields {
    name: *const core::ffi::c_char,
    literal: u32,
    ty: u8,
    bits: u8,
    inputs: u8,
}

#[repr(C)]
pub(crate) struct ScalarOps<D> {
    inspect: unsafe extern "C" fn(D, u32) -> ScalarFields,
    input: unsafe extern "C" fn(D, u32, u32, &mut u8, &mut MaybeUninit<D>) -> bool,
}

impl<D: Copy> ScalarOps<D> {
    /// # Safety
    /// The native table and value must belong to the same immutable Mesa
    /// graph. The caller retains the producer and all of its sources.
    pub(crate) unsafe fn step(&self, value: D, channel: u32) -> hoist::Step<D> {
        // SAFETY: The native reader checks the channel before inspecting
        // the producer. Only constants supply bits and a literal.
        let fields = unsafe { (self.inspect)(value, channel) };
        let name = if fields.name.is_null() {
            &[][..]
        } else {
            // SAFETY: Both Mesa opcode tables supply static C strings.
            unsafe { core::ffi::CStr::from_ptr(fields.name) }.to_bytes()
        };
        hoist::Step::read(
            fields.ty,
            name,
            fields.literal,
            fields.bits,
            fields.inputs,
            channel,
            |index, component| {
                let mut swizzle = 0;
                let mut source = MaybeUninit::uninit();
                // SAFETY: Both indices are checked against the live ALU
                // producer before Mesa reads its source and swizzle.
                let present =
                    unsafe { (self.input)(value, index, component, &mut swizzle, &mut source) };
                // SAFETY: Success initialized a non-null definition from
                // this graph. A null source stays outside the typed handle.
                let src = present.then(|| unsafe { source.assume_init() });
                (src, swizzle)
            },
        )
    }
}

#[repr(C)]
pub(crate) struct Descriptor<'a> {
    pub(crate) dst: Def<'a>,
    pub(crate) member: Def<'a>,
    pub(crate) origin: Def<'a>,
    pub(crate) lod: Def<'a>,
    pub(crate) slot: u32,
    format: u32,
}

#[repr(C)]
pub(super) struct HoistOps<'a> {
    scalars: &'a ScalarOps<Def<'a>>,
    block_local: unsafe extern "C" fn(Instr<'a>) -> bool,
    promote: unsafe extern "C" fn(Instr<'a>, Option<Flow<'a>>, bool, bool),
    descriptor: unsafe extern "C" fn(Instr<'a>) -> Descriptor<'a>,
    after_guard: unsafe extern "C" fn(Ctx<'a>, Flow<'a>, Instr<'a>) -> Option<Builder<'a>>,
    barrier: unsafe extern "C" fn(Builder<'a>),
    store: unsafe extern "C" fn(Builder<'a>, Def<'a>, Def<'a>),
    load: unsafe extern "C" fn(Builder<'a>, Def<'a>, u32) -> Option<Def<'a>>,
    ne: unsafe extern "C" fn(Builder<'a>, Def<'a>, u64) -> Option<Def<'a>>,
    flush: unsafe extern "C" fn(Builder<'a>, Def<'a>, Def<'a>, Def<'a>, Def<'a>, Def<'a>, u32),
}

const _: () = {
    assert!(size_of::<HoistOps>() == 10 * 8 && align_of::<HoistOps>() == 8);
    assert!(offset_of!(HoistOps, scalars) == 0);
    assert!(offset_of!(HoistOps, block_local) == 8);
    assert!(offset_of!(HoistOps, promote) == 16);
    assert!(offset_of!(HoistOps, descriptor) == 24);
    assert!(offset_of!(HoistOps, after_guard) == 32);
    assert!(offset_of!(HoistOps, barrier) == 40);
    assert!(offset_of!(HoistOps, store) == 48);
    assert!(offset_of!(HoistOps, load) == 56);
    assert!(offset_of!(HoistOps, ne) == 64);
    assert!(offset_of!(HoistOps, flush) == 72);
    type Scalars = ScalarOps<Def<'static>>;
    assert!(size_of::<Scalars>() == 16 && align_of::<Scalars>() == 8);
    assert!(offset_of!(Scalars, inspect) == 0 && offset_of!(Scalars, input) == 8);
    assert!(size_of::<ScalarFields>() == 16 && align_of::<ScalarFields>() == 8);
    assert!(offset_of!(ScalarFields, name) == 0 && offset_of!(ScalarFields, literal) == 8);
    assert!(offset_of!(ScalarFields, ty) == 12 && offset_of!(ScalarFields, bits) == 13);
    assert!(offset_of!(ScalarFields, inputs) == 14);
    assert!(size_of::<Descriptor>() == 40 && align_of::<Descriptor>() == 8);
    assert!(offset_of!(Descriptor, dst) == 0 && offset_of!(Descriptor, member) == 8);
    assert!(offset_of!(Descriptor, origin) == 16 && offset_of!(Descriptor, lod) == 24);
    assert!(offset_of!(Descriptor, slot) == 32 && offset_of!(Descriptor, format) == 36);
};

pub(crate) struct Inspect<'a>(&'a HoistOps<'a>);

impl<'a> Inspect<'a> {
    pub(crate) fn step(&self, value: Def<'a>, channel: u32) -> hoist::Step<Def<'a>> {
        // SAFETY: The graph remains immutable throughout planning.
        unsafe { self.0.scalars.step(value, channel) }
    }

    pub(crate) fn block_local(&self, instr: Instr<'a>) -> bool {
        // SAFETY: The use list and all blocks remain live during planning.
        unsafe { (self.0.block_local)(instr) }
    }
}

pub(crate) struct Message<'a> {
    pub(crate) b: Emit<'a>,
    ops: &'a HoistOps<'a>,
}

impl<'a> Message<'a> {
    fn check_operand(&self, value: Def<'a>, allowed: &[u32]) {
        // SAFETY: wg_shape verifies the producer is attached to this shader.
        let shape = unsafe { (self.b.ops.shape)(value) };
        assert!(shape.bits == 32 && allowed.contains(&shape.components));
    }

    pub(crate) fn barrier(&self) {
        // SAFETY: The cursor belongs to the current workgroup.
        unsafe { (self.ops.barrier)(self.b.builder) }
    }

    pub(crate) fn store(&self, value: Def<'a>, offset: u32) {
        self.check_operand(value, &[1, 4]);
        assert!(offset.is_multiple_of(16));
        let address = self.b.constant(offset as i32);
        // SAFETY: Both values belong to this pass. The scalar or vec4
        // width fixes the mask, and the offset meets the declared alignment.
        unsafe { (self.ops.store)(self.b.builder, value, address) }
    }

    pub(crate) fn load(&self, offset: u32, components: u32) -> Def<'a> {
        assert!(matches!(components, 1 | 4) && offset.is_multiple_of(16));
        let address = self.b.constant(offset as i32);
        // SAFETY: The scalar address and checked width describe one field.
        unsafe { (self.ops.load)(self.b.builder, address, components) }
            .expect("Mesa returned null loading a shared field")
    }

    pub(crate) fn nonzero(&self, value: Def<'a>) -> Def<'a> {
        self.check_operand(value, &[1]);
        // SAFETY: The input is a live scalar from this builder.
        unsafe { (self.ops.ne)(self.b.builder, value, 0) }
            .expect("Mesa returned null testing a shared field")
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
        // SAFETY: All sources belong to this shader. The format is copied
        // directly from the valid subpass store before its removal.
        unsafe { (self.ops.flush)(self.b.builder, slot, dst, member, origin, lod, desc.format) }
    }
}

/// # Safety
/// Supply the immutable tables from mfcs_coarsen.h and mfcs_hoist.h, the
/// initialized entry point in a fresh exclusive context for a valid compute
/// shader, and its three logical dimensions. Callbacks must respect the Mesa
/// tags, operand widths and lifetimes, run synchronously, retain no pointers
/// to Rust storage, and never unwind. Every deferred store must have the five
/// live sources emitted by pectin_nir_slice_store.
pub(super) unsafe fn apply<'a>(
    ops: &'a Ops<'a>,
    extra: &'a HoistOps<'a>,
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
        hoist::plan(graph.read(), &Inspect(extra), &body, *local, shared)
    };

    // Each edit owns one original flush. Promoted guards have no other
    // edits in their subtree. Mesa can merge blocks, but no block identities
    // or cursors survive between edits.
    let message = |builder| Message {
        b: Emit { ops, builder },
        ops: extra,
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
                unsafe { (extra.promote)(flush, guard, before, after) };
            }
            Edit::Mailbox {
                guard,
                flush,
                fields,
            } => {
                // SAFETY: The live store has a constant slot and five inputs.
                let desc = unsafe { (extra.descriptor)(flush) };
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
                let after = unsafe { (extra.after_guard)(ctx, guard, flush) }
                    .expect("Mesa could not position the mailbox reader");
                fields.read(message(after), &desc);
            }
        }
    }
    plan.shared
}

#[cfg(native_texture_test)]
impl<D: Copy> ScalarOps<D> {
    /// # Safety
    /// Keep the shader, its native scalar table and all source producers
    /// unchanged throughout the independent constant walk.
    pub(crate) unsafe fn fixture_constant(&self, value: D, channel: u32, depth: u8) -> Option<u32> {
        if depth > 12 {
            return None;
        }
        // SAFETY: The native reader rejects an out-of-range channel before
        // inspecting a producer. Opcode names come from Mesa's static table.
        let fields = unsafe { (self.inspect)(value, channel) };
        if fields.ty == 5 {
            return matches!(fields.bits, 1 | 8 | 16 | 32).then_some(fields.literal);
        }
        if fields.ty != 0 || fields.name.is_null() {
            return None;
        }
        // SAFETY: The name points to a static, terminated Mesa ALU name.
        let name = unsafe { core::ffi::CStr::from_ptr(fields.name) }.to_bytes();
        let (index, component) = match name {
            b"mov" | b"u2u8" | b"u2u16" | b"u2u32" | b"i2i8" | b"i2i16" | b"i2i32" => (0, channel),
            b"vec2" | b"vec3" | b"vec4" => (channel, 0),
            _ => return None,
        };
        let mut swizzle = 0;
        let mut source = MaybeUninit::uninit();
        // SAFETY: The selected operand matches the inspected ALU shape.
        // On success Mesa supplies its swizzle and a live definition.
        unsafe {
            if !(self.input)(value, index, component, &mut swizzle, &mut source) {
                return None;
            }
            self.fixture_constant(source.assume_init(), swizzle.into(), depth + 1)
        }
    }
}
