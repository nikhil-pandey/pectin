//! Lower one linked Mesa instruction. The parent pass keeps the shader,
//! its builder and all stage tables alive until the traversal finishes.

#[cfg(native_texture_test)]
mod workload;

use super::{Alu, Builder, Def, Key, Ptr, SampleReader};
use crate::compiler::variant;
use crate::texture::{
    INLINE, SLOTS, THREE_D, format,
    tmu::{self, Action, Fetches, Instruction, Plan, Store, TextureFields, Unit},
};
use core::cell::Cell;
use core::mem::{MaybeUninit, offset_of};

#[repr(C)]
pub(crate) struct Lower<'a> {
    formats: Option<&'a [u8; SLOTS]>,
    swizzles: Option<&'a [u32; SLOTS]>,
    samplers: Option<&'a [Key; SLOTS + INLINE]>,
    render: bool,
    unbound_zero: bool,
    units: *mut Unit,
    fetches: Option<&'a Cell<Fetches>>,
    count: Option<&'a Cell<u32>>,
    wide: Option<&'a Cell<u32>>,
    forbidden: u32,
    capacity: u32,
    memory_base: u32,
    parameter_base: u32,
    mip_used: Option<&'a Cell<u32>>,
    mip_base: u32,
    image: [u32; 2],
    local: [u32; 3],
    flush: Cell<bool>,
    error: *mut u8,
    size: usize,
    failed: Cell<bool>,
}

#[repr(C)]
struct Shape {
    components: u8,
    bits: u8,
}

#[repr(C)]
struct Load<'a> {
    fields: TextureFields,
    tex: Ptr,
    coord: Option<Def<'a>>,
    lod: Option<Def<'a>>,
    ms_index: Option<Def<'a>>,
    components: u8,
    compute: bool,
}

#[repr(u8)]
#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Ubo,
    Workgroup,
    Store,
    Subpass,
}

#[repr(C)]
struct Intrinsic {
    instr: Ptr,
    slot: u64,
    offset: u64,
    shape: Shape,
    kind: Kind,
}

#[repr(C)]
struct Write<'a> {
    coord: Def<'a>,
    lod: Def<'a>,
    value: Def<'a>,
    dimension: u32,
    base: u32,
    bits: u8,
    array: bool,
}

#[repr(C)]
struct Ops<'a> {
    sample: SampleReader<'a>,
    shape: unsafe extern "C" fn(Def<'a>) -> Shape,
    bind: unsafe extern "C" fn(
        Ptr,
        Ptr,
        u8,
        bool,
        Option<Def<'a>>,
        Option<Def<'a>>,
        bool,
    ) -> Option<Def<'a>>,
    rewrite: unsafe extern "C" fn(Ptr, bool, Def<'a>),
    size: unsafe extern "C" fn(Ptr, Ptr) -> Option<Def<'a>>,
    replace: unsafe extern "C" fn(Ptr, Ptr, Option<Def<'a>>, bool) -> bool,
    write: unsafe extern "C" fn(Ptr, Ptr) -> Write<'a>,
    convert: unsafe extern "C" fn(Ptr, Def<'a>, bool) -> Option<Def<'a>>,
    dimensions: unsafe extern "C" fn(Ptr, Ptr, *const u32, u8),
    project: unsafe extern "C" fn(
        Ptr,
        Ptr,
        bool,
        &mut MaybeUninit<Load<'a>>,
        &mut MaybeUninit<Intrinsic>,
    ) -> u8,
    remove: unsafe extern "C" fn(Ptr),
}

const _: () = {
    assert!(size_of::<Lower>() == 144 && align_of::<Lower>() == 8);
    assert!(offset_of!(Lower, formats) == 0 && offset_of!(Lower, swizzles) == 8);
    assert!(offset_of!(Lower, samplers) == 16 && offset_of!(Lower, render) == 24);
    assert!(offset_of!(Lower, unbound_zero) == 25 && offset_of!(Lower, units) == 32);
    assert!(offset_of!(Lower, fetches) == 40 && offset_of!(Lower, count) == 48);
    assert!(offset_of!(Lower, wide) == 56 && offset_of!(Lower, forbidden) == 64);
    assert!(offset_of!(Lower, capacity) == 68 && offset_of!(Lower, memory_base) == 72);
    assert!(offset_of!(Lower, parameter_base) == 76 && offset_of!(Lower, mip_used) == 80);
    assert!(offset_of!(Lower, mip_base) == 88 && offset_of!(Lower, image) == 92);
    assert!(offset_of!(Lower, local) == 100 && offset_of!(Lower, flush) == 112);
    assert!(offset_of!(Lower, error) == 120 && offset_of!(Lower, size) == 128);
    assert!(offset_of!(Lower, failed) == 136);
    assert!(size_of::<Shape>() == 2 && align_of::<Shape>() == 1);
    assert!(offset_of!(Shape, components) == 0 && offset_of!(Shape, bits) == 1);
    assert!(size_of::<Load>() == 72 && align_of::<Load>() == 8);
    assert!(offset_of!(Load, fields) == 0 && offset_of!(Load, tex) == 32);
    assert!(offset_of!(Load, coord) == 40 && offset_of!(Load, lod) == 48);
    assert!(offset_of!(Load, ms_index) == 56);
    assert!(offset_of!(Load, components) == 64 && offset_of!(Load, compute) == 65);
    assert!(
        Kind::Ubo as u8 == 0
            && Kind::Workgroup as u8 == 1
            && Kind::Store as u8 == 2
            && Kind::Subpass as u8 == 3
    );
    assert!(size_of::<Intrinsic>() == 32 && align_of::<Intrinsic>() == 8);
    assert!(offset_of!(Intrinsic, instr) == 0 && offset_of!(Intrinsic, slot) == 8);
    assert!(offset_of!(Intrinsic, offset) == 16 && offset_of!(Intrinsic, shape) == 24);
    assert!(offset_of!(Intrinsic, kind) == 26);
    assert!(size_of::<Write>() == 40 && align_of::<Write>() == 8);
    assert!(offset_of!(Write, coord) == 0 && offset_of!(Write, lod) == 8);
    assert!(offset_of!(Write, value) == 16 && offset_of!(Write, dimension) == 24);
    assert!(offset_of!(Write, base) == 28 && offset_of!(Write, bits) == 32);
    assert!(offset_of!(Write, array) == 33);
    assert!(size_of::<Ops>() == 88 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, sample) == 0 && offset_of!(Ops, shape) == 8);
    assert!(offset_of!(Ops, bind) == 16 && offset_of!(Ops, rewrite) == 24);
    assert!(offset_of!(Ops, size) == 32 && offset_of!(Ops, replace) == 40);
    assert!(offset_of!(Ops, write) == 48 && offset_of!(Ops, convert) == 56);
    assert!(offset_of!(Ops, dimensions) == 64);
    assert!(offset_of!(Ops, project) == 72 && offset_of!(Ops, remove) == 80);
};

impl<'a> Lower<'a> {
    pub(crate) fn fail(&self, message: core::fmt::Arguments<'_>) -> bool {
        // SAFETY: Each stage retains a disjoint writable diagnostic span.
        unsafe { crate::pass_ffi::report(self.error, self.size, message) };
        self.failed.set(true);
        false
    }

    pub(crate) fn format(&self, slot: u32) -> Option<&'static format::Format> {
        self.formats
            .and_then(|keys| keys.get(slot as usize))
            .and_then(|&key| format::from_key(key))
    }

    fn builder(&'a self, alu: Alu<'a>, slot: u32) -> Builder<'a> {
        let format = self.format(slot);
        let swizzle = self
            .swizzles
            .and_then(|values| values.get(slot as usize))
            .copied()
            .unwrap_or(0);
        Builder {
            alu,
            memory_base: self.memory_base,
            format,
            slot,
            parameter_base: self.parameter_base,
            swizzle,
            mip_slot_base: self.mip_base,
            render: self.render,
            mip_used: self.mip_used,
        }
    }

    fn units(&self) -> Option<&[Unit]> {
        if self.units.is_null() {
            return None;
        }
        let count = self.count.expect("missing unit count").get() as usize;
        assert!(count <= tmu::DRAW_UNITS && self.capacity as usize <= tmu::DRAW_UNITS);
        // SAFETY: The stage supplies the initialized prefix. Planning borrows
        // only those slots and finishes before a new slot is written.
        Some(unsafe { core::slice::from_raw_parts(self.units, count) })
    }

    fn bind(&self, plan: &Plan, slot: u32, base_only: impl FnOnce() -> bool) {
        let count = self.count.expect("missing unit count");
        let index = u32::from(plan.unit);
        if index == count.get() {
            let unit = Unit {
                texture: slot as u8,
                sampler: plan.sampler,
            };
            // SAFETY: The planner accepted a fresh slot below the declared
            // limit. This stage owns the table and publishes its count last.
            unsafe { self.units.add(index as usize).write(unit) };
            count.set(index + 1);
        }
        if let Some(uses) = self.fetches {
            uses.set(uses.get().record(slot, base_only()));
        }
        if plan.wide {
            let mask = self.wide.expect("missing texture precision mask");
            mask.set(mask.get() | (1 << index));
        }
    }
}

impl<'a> Load<'a> {
    fn apply(
        &self,
        ctx: &Lower<'a>,
        b: Builder<'a>,
        ops: &Ops<'a>,
        key: Key,
        plan: Plan,
        op: Instruction,
    ) {
        let shape = |value| {
            // SAFETY: All definitions passed here are live in this instruction's shader.
            unsafe { (ops.shape)(value) }
        };
        ctx.bind(&plan, op.texture, || {
            op.fetch()
                && self.lod.is_some_and(|lod| {
                    let s = shape(lod);
                    s.components == 1 && s.bits == 32 && b.is_zero(lod)
                })
        });
        let xy = if plan.rect {
            let coord = self.coord.expect("missing rectangle coordinate");
            (shape(coord).components > 2).then(|| b.trim(coord, 2))
        } else {
            None
        };
        let zero = plan.zero_lod.then(|| b.imm_float(0.0));
        // SAFETY: The original instruction stays linked. Only SSA definitions,
        // never source addresses, survive the insertion of an explicit LOD.
        let mut lod = unsafe {
            (ops.bind)(
                b.nir,
                self.tex,
                plan.unit,
                plan.rect,
                xy,
                zero,
                plan.quantize,
            )
        };
        if plan.quantize
            && let Some(level) = lod
        {
            let quantized = b.tmu_lod(key, level);
            // SAFETY: bind returned the current explicit LOD of this instruction.
            unsafe { (ops.rewrite)(self.tex, true, quantized) };
            lod = Some(quantized);
        }
        let Some(coord) = xy.or(self.coord).filter(|_| plan.round) else {
            return;
        };
        let s = shape(coord);
        if s.components < 2 || s.bits != 32 {
            return;
        }
        if s.components > 4 {
            ctx.fail(format_args!("unsupported texture vector shape"));
            return;
        }
        let size = (!plan.rect).then(|| {
            // SAFETY: Mesa must see the combined unit and final dimension
            // before inserting the size query and restoring the cursor.
            unsafe { (ops.size)(b.nir, self.tex) }.expect("Mesa returned null for texture size")
        });
        let rounded = b.tmu_coord(key, coord, s.components, size, lod);
        // SAFETY: The instruction still has the coordinate inspected above.
        unsafe { (ops.rewrite)(self.tex, false, rounded) };
    }
}

fn lower_texture<'a>(ctx: &'a Lower<'a>, alu: Alu<'a>, load: &Load<'a>, ops: &Ops<'a>) -> bool {
    let op = load.fields.decode();
    let slot = op.texture;
    let sampler = op.sampler;
    let builder = ctx.builder(alu, slot);
    let key = ctx
        .samplers
        .and_then(|keys| keys.get(sampler as usize))
        .copied()
        .unwrap_or_default();
    let bindings = tmu::Bindings {
        format: builder.bound_format(),
        key,
        units: ctx.units(),
        capacity: ctx.capacity,
        forbidden: ctx.forbidden,
        unbound_zero: ctx.unbound_zero,
        compute: load.compute,
    };
    let sources = tmu::Sources {
        builder,
        coord: load.coord,
        lod: load.lod,
        ms_index: load.ms_index,
        components: load.components,
    };
    let (plan, value) = op.lower(
        bindings,
        sources,
        |coord| {
            load.fields
                .sample
                .lower(builder, key, coord, |comparison, level, bias| {
                    // SAFETY: Only a selected sampling operation reads the remaining
                    // original operands. The instruction is still linked and unmodified.
                    unsafe { (ops.sample)(builder.nir, load.tex, comparison, level, bias) }
                })
        },
        |value| {
            // SAFETY: The definition was just emitted into this shader.
            let shape = unsafe { (ops.shape)(value) };
            (shape.components, shape.bits)
        },
    );
    let resize = match plan.action {
        Action::Tmu => {
            load.apply(ctx, builder, ops, key, plan, op);
            // The instruction was rewritten even if rounding failed later.
            return true;
        }
        Action::Fetch | Action::FetchMs | Action::Sample => true,
        Action::Zero | Action::Size | Action::Levels | Action::Lod => false,
        Action::NoSampler => return ctx.fail(format_args!("sampler {sampler}: no sampler bound")),
        Action::NoTexture => {
            return ctx.fail(format_args!(
                "texture {slot}: no texture bound or unsupported pixel format"
            ));
        }
        Action::NeedsTmu => {
            return ctx.fail(format_args!(
                "texture {slot}: format {} requires a native 2D TMU read or sample",
                builder.format().metal
            ));
        }
        Action::BadRead => {
            return ctx.fail(format_args!(
                "texture {slot}: unsupported read type or operation for format {}",
                builder.format().metal
            ));
        }
        Action::BadGather => {
            let dimension = if op.dimension == THREE_D { "3D" } else { "1D" };
            return ctx.fail(format_args!(
                "texture {slot}: gather from a {dimension} texture is not supported"
            ));
        }
        Action::BadOperation => {
            return ctx.fail(format_args!(
                "texture {slot}: texture operation {} is not supported",
                load.fields.sample.opcode
            ));
        }
    };
    // SAFETY: None selects Mesa's shape-matched zero. Otherwise the value
    // belongs to the same shader. The callback consumes the instruction.
    let changed = unsafe { (ops.replace)(alu.nir, load.tex, value, resize) };
    if !changed {
        ctx.failed.set(true);
    }
    changed
}

fn lower_texture_intrinsic<'a>(
    ctx: &'a Lower<'a>,
    alu: Alu<'a>,
    input: &Intrinsic,
    ops: &Ops<'a>,
) -> bool {
    let components = u32::from(input.shape.components);
    let bits = u32::from(input.shape.bits);
    let dimensions: &[u32] = match input.kind {
        Kind::Ubo
            if !ctx.render
                && ctx.image[0] != 0
                && input.slot == 31
                && variant::imageblock_size(components, bits, input.offset) =>
        {
            &ctx.image
        }
        Kind::Workgroup if variant::workgroup_size(ctx.render, ctx.local[0], components, bits) => {
            &ctx.local
        }
        Kind::Ubo | Kind::Workgroup => return false,
        Kind::Store | Kind::Subpass => return ctx.store(alu, input, ops),
    };
    // SAFETY: The checked destination shape matches the selected array.
    // Mesa replaces the intrinsic before the caller advances the cursor.
    unsafe {
        (ops.dimensions)(
            alu.nir,
            input.instr,
            dimensions.as_ptr(),
            dimensions.len() as u8,
        )
    };
    true
}

impl<'a> Lower<'a> {
    fn store(&'a self, alu: Alu<'a>, input: &Intrinsic, ops: &Ops<'a>) -> bool {
        let slot = input.slot as u32;
        let subpass = input.kind == Kind::Subpass;
        let builder = (!self.render && !subpass).then(|| self.builder(alu, slot));
        let format = builder.and_then(Builder::bound_format);
        let operands = format.map(|_| {
            // SAFETY: Only an ordinary bound store has SSA data to project.
            unsafe { (ops.write)(alu.nir, input.instr) }
        });
        let integer = operands
            .as_ref()
            .is_some_and(|v| tmu::integer_store(v.base));
        let bits = operands.as_ref().map_or(0, |v| v.bits);
        match tmu::store(self.render, subpass, format, integer, bits) {
            Store::Render => self.fail(format_args!(
                "texture writes from vertex/fragment functions are not supported"
            )),
            Store::Deferred => {
                self.flush.set(true);
                false
            }
            Store::Missing => self.fail(format_args!(
                "texture {slot} (write): no texture bound or unsupported pixel format"
            )),
            Store::Mismatch => {
                let (value, texture) = if integer {
                    ("integer", "float")
                } else {
                    ("float", "integer")
                };
                self.fail(format_args!(
                    "texture {slot} (write): {value} value for a {texture} texture"
                ))
            }
            action @ (Store::Direct | Store::Integer | Store::Float) => {
                let builder = builder.expect("missing texture store builder");
                let src = operands.expect("missing texture store operands");
                let value = if matches!(action, Store::Direct) {
                    src.value
                } else {
                    // SAFETY: Only bound and type-compatible stores reach
                    // the integer or float conversion in this shader.
                    unsafe { (ops.convert)(alu.nir, src.value, matches!(action, Store::Integer)) }
                        .expect("Mesa returned null converting the texel value")
                };
                builder.write(
                    src.coord,
                    src.lod,
                    value,
                    tmu::dimension(src.dimension),
                    src.array,
                );
                true
            }
        }
    }
}

fn visit<'a>(ctx: &'a Lower<'a>, alu: Alu<'a>, instr: Ptr, ops: &Ops<'a>) -> bool {
    let mut load = MaybeUninit::uninit();
    let mut intrinsic = MaybeUninit::uninit();
    // SAFETY: The cursor supplies the active builder and the still-linked
    // instruction. Mesa initializes only the selected projection.
    unsafe {
        match (ops.project)(alu.nir, instr, ctx.render, &mut load, &mut intrinsic) {
            0 => false,
            1 => lower_texture(ctx, alu, load.assume_init_ref(), ops),
            2 => {
                let input = intrinsic.assume_init_ref();
                let changed = lower_texture_intrinsic(ctx, alu, input, ops);
                if changed && input.kind == Kind::Store {
                    (ops.remove)(instr);
                }
                changed
            }
            _ => unreachable!("invalid Mesa texture projection"),
        }
    }
}

/// # Safety
/// Lend the stage's initialized format and sampler tables, disjoint
/// diagnostic span and unit table (capacity, or 24 slots for zero).
/// The count names the initialized prefix. All inputs remain private
/// through completion of the pass, including the final Mesa validation.
pub(crate) unsafe fn run<'a>(
    context: *const core::ffi::c_void,
    operations: *const core::ffi::c_void,
    pass: crate::nir_ffi::Pass<'a>,
) -> bool {
    // SAFETY: The selected pass supplies the matching lowering context,
    // native operations and stage. No borrowed definitions escape a visit.
    unsafe {
        let ctx = &*context.cast::<Lower<'a>>();
        let ops = &*operations.cast::<Ops<'a>>();
        let alu = pass.alu;
        pass.run(|instr| visit(ctx, alu, instr, ops));
        !ctx.failed.get()
    }
}

/// # Safety
/// Supply the stage inputs described by run and one live instruction
/// from the comparison fixture's own synchronous Mesa traversal.
// SAFETY: Sole comparison entry declared in mfcs_tmu.h.
#[cfg(feature = "comparison")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_lower_instr<'a>(
    ctx: &'a Lower<'a>,
    alu: Alu<'a>,
    instr: Ptr,
    ops: &Ops<'a>,
) -> bool {
    visit(ctx, alu, instr, ops)
}
