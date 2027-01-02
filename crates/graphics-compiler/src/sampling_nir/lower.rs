//! Lower one linked Mesa instruction. The parent pass keeps the shader,
//! its builder and all stage tables alive until the traversal finishes.

mod intrinsic;
pub(crate) use intrinsic::Inputs;
#[cfg(native_texture_test)]
mod workload;

use super::{
    Alu, Builder, Def, Key, Ptr,
    instruction::{self, Texture},
};
use crate::compiler::variant;
use crate::texture::{
    INLINE, SLOTS, THREE_D, format,
    tmu::{self, Action, Fetches, Instruction, Plan, Store, TextureFields, Unit},
};
use core::cell::Cell;

#[derive(Default)]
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

struct Shape {
    components: u8,
    bits: u8,
}

struct Load<'a> {
    fields: TextureFields,
    tex: Ptr,
    coord: Option<Def<'a>>,
    lod: Option<Def<'a>>,
    ms_index: Option<Def<'a>>,
    components: u8,
    compute: bool,
}

#[derive(Clone, Copy, PartialEq)]
enum Kind {
    Ubo,
    Workgroup,
    Store,
    Subpass,
}

struct Intrinsic {
    instr: Ptr,
    slot: u64,
    offset: u64,
    shape: Shape,
    kind: Kind,
}

struct Write<'a> {
    coord: Def<'a>,
    lod: Def<'a>,
    value: Def<'a>,
    dimension: u32,
    base: u32,
    bits: u8,
    array: bool,
}

impl<'a> Lower<'a> {
    // Both stages read textures as UBOs, returning zero for unbound slots.
    // Only fragment reads can allocate combined V3D texture/sampler units.
    pub(crate) fn render(
        key: &'a crate::render::stage::VariantKey,
        fragment: bool,
        units: &'a mut [Unit; tmu::DRAW_UNITS],
        count: &'a mut u32,
        wide: &'a mut u32,
        mip_used: &'a mut u32,
        error: &'a mut [core::ffi::c_char],
    ) -> Self {
        let bindings = if fragment { &key.fragment } else { &key.vertex };
        let mut context = Self {
            formats: Some(&bindings.formats),
            swizzles: Some(&bindings.swizzles),
            samplers: Some(&bindings.samplers),
            render: true,
            unbound_zero: true,
            memory_base: crate::pass::bindings::texture_base(fragment),
            parameter_base: if fragment { SLOTS as u32 } else { 0 },
            mip_used: Some(Cell::from_mut(mip_used)),
            mip_base: if fragment { 0 } else { SLOTS as u32 },
            error: error.as_mut_ptr().cast(),
            size: error.len(),
            ..Self::default()
        };
        if fragment {
            context.units = units.as_mut_ptr();
            context.count = Some(Cell::from_mut(count));
            context.wide = Some(Cell::from_mut(wide));
            context.forbidden = key.raster_mask;
        }
        context
    }

    /// # Safety
    /// Keep the diagnostic span writable and disjoint from the active
    /// bindings and output arrays until the last lowering pass returns.
    pub(crate) unsafe fn compute(
        key: &'a crate::compiler::prepare::VariantKey,
        units: &'a mut [Unit; SLOTS],
        fetches: &'a mut Fetches,
        count: &'a mut u32,
        wide: &'a Cell<u32>,
        forbidden: u32,
        diagnostic: (*mut u8, usize),
    ) -> Self {
        Self {
            formats: Some(&key.formats),
            swizzles: Some(&key.swizzles),
            samplers: Some(&key.samplers),
            units: units.as_mut_ptr(),
            fetches: Some(Cell::from_mut(fetches)),
            count: Some(Cell::from_mut(count)),
            wide: Some(wide),
            forbidden,
            capacity: SLOTS as u32,
            image: [key.width.into(), key.height.into()],
            local: key.whole,
            error: diagnostic.0,
            size: diagnostic.1,
            ..Self::default()
        }
    }

    #[cfg(native_texture_test)]
    pub(crate) fn flush_fixture(formats: &'a [u8; SLOTS], width: u32, error: &'a mut [u8]) -> Self {
        Self {
            formats: Some(formats),
            image: [width, 0],
            error: error.as_mut_ptr(),
            size: error.len(),
            ..Self::default()
        }
    }

    pub(crate) fn has_flush(&self) -> bool {
        self.flush.get()
    }

    pub(crate) fn failed(&self) -> bool {
        self.failed.get()
    }

    pub(crate) fn fail(&self, message: core::fmt::Arguments<'_>) -> bool {
        // SAFETY: Each stage retains a disjoint writable diagnostic span.
        unsafe { crate::pass_ffi::report(self.error, self.size, message) };
        self.failed.set(true);
        false
    }

    pub(crate) fn diagnostic(&self) -> (*mut u8, usize) {
        (self.error, self.size)
    }

    pub(crate) fn image_width(&self) -> u32 {
        self.image[0]
    }

    pub(crate) fn format(&self, slot: u32) -> Option<&'static format::Format> {
        self.formats
            .and_then(|keys| keys.get(slot as usize))
            .and_then(|&key| format::from_key(key))
    }

    fn builder(&'a self, alu: Alu<'a>, slot: u32) -> Builder<'a> {
        self.bind_format(alu, slot, self.format(slot))
    }

    pub(super) fn bind_format(
        &'a self,
        alu: Alu<'a>,
        slot: u32,
        format: Option<&'a format::Format>,
    ) -> Builder<'a> {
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
    fn apply(&self, ctx: &Lower<'a>, b: Builder<'a>, key: Key, plan: Plan, op: Instruction) {
        ctx.bind(&plan, op.texture, || {
            op.fetch()
                && self
                    .lod
                    .is_some_and(|lod| lod.shape() == (1, 32) && b.is_zero(lod))
        });
        let xy = if plan.rect {
            let coord = self.coord.expect("missing rectangle coordinate");
            (coord.shape().0 > 2).then(|| b.trim(coord, 2))
        } else {
            None
        };
        let zero = plan.zero_lod.then(|| b.imm_float(0.0));
        // SAFETY: The original instruction stays linked. Only SSA definitions,
        // never source addresses, survive the insertion of an explicit LOD.
        let mut lod =
            unsafe { b.bind_texture(self.tex, plan.unit, plan.rect, xy, zero, plan.quantize) };
        if plan.quantize
            && let Some(level) = lod
        {
            let quantized = b.tmu_lod(key, level);
            // SAFETY: bind returned the current explicit LOD of this instruction.
            unsafe { Texture::new(self.tex).rewrite(true, quantized) };
            lod = Some(quantized);
        }
        let Some(coord) = xy.or(self.coord).filter(|_| plan.round) else {
            return;
        };
        let (components, bits) = coord.shape();
        if components < 2 || bits != 32 {
            return;
        }
        if components > 4 {
            ctx.fail(format_args!("unsupported texture vector shape"));
            return;
        }
        let size = (!plan.rect).then(|| {
            // SAFETY: Mesa must see the combined unit and final dimension
            // before inserting the size query and restoring the cursor.
            unsafe { b.texture_size(self.tex) }.expect("Mesa returned null for texture size")
        });
        let rounded = b.tmu_coord(key, coord, components, size, lod);
        // SAFETY: The instruction still has the coordinate inspected above.
        unsafe { Texture::new(self.tex).rewrite(false, rounded) };
    }
}

fn lower_texture<'a>(ctx: &'a Lower<'a>, alu: Alu<'a>, load: &Load<'a>) -> bool {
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
            // SAFETY: Only selected samples reach the remaining sources
            // of the still-linked and unmodified instruction.
            unsafe { builder.sample(load.tex, key, coord) }
        },
        Def::shape,
    );
    let resize = match plan.action {
        Action::Tmu => {
            load.apply(ctx, builder, key, plan, op);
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
    // belongs to the same shader. A successful replacement consumes the instruction.
    let changed = unsafe { alu.replace_texture(load.tex, value, resize) };
    if !changed {
        ctx.failed.set(true);
    }
    changed
}

fn lower_texture_intrinsic<'a>(ctx: &'a Lower<'a>, alu: Alu<'a>, input: &Intrinsic) -> bool {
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
        Kind::Store | Kind::Subpass => return ctx.store(alu, input),
    };
    // SAFETY: The checked destination shape matches the selected array.
    // Mesa replaces the intrinsic before the caller advances the cursor.
    unsafe { input.dimensions(alu, dimensions) };
    true
}

impl<'a> Lower<'a> {
    fn store(&'a self, alu: Alu<'a>, input: &Intrinsic) -> bool {
        let slot = input.slot as u32;
        let subpass = input.kind == Kind::Subpass;
        let builder = (!self.render && !subpass).then(|| self.builder(alu, slot));
        let format = builder.and_then(Builder::bound_format);
        let operands = format.map(|_| {
            // SAFETY: Only an ordinary bound store has SSA data to project.
            unsafe { input.write(alu) }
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
                    alu.widen(src.value, matches!(action, Store::Float))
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

/// # Safety
/// The pass supplies the linked instruction currently owned by this
/// builder. A replacement invalidates it before this visit returns.
unsafe fn visit<'a>(ctx: &'a Lower<'a>, alu: Alu<'a>, instr: Ptr) -> bool {
    // SAFETY: Only the corresponding instruction kind is projected. Do
    // not keep source addresses across insertions or access removed nodes.
    unsafe {
        match instruction::tag(instr) {
            instruction::TEXTURE => {
                alu.before(instr);
                let tex = Texture::new(instr);
                let load = Load {
                    fields: tex.fields(),
                    tex: instr,
                    coord: tex.operand(0),
                    lod: tex.operand(5),
                    ms_index: tex.operand(9),
                    components: tex.destination().shape().0,
                    compute: alu.is_compute(),
                };
                lower_texture(ctx, alu, &load)
            }
            instruction::INTRINSIC => {
                let Some(input) = Intrinsic::project(instr, ctx.render) else {
                    return false;
                };
                let changed = lower_texture_intrinsic(ctx, alu, &input);
                if changed && input.kind == Kind::Store {
                    instruction::remove(instr, None);
                }
                changed
            }
            _ => false,
        }
    }
}

/// # Safety
/// Lend the stage's initialized format and sampler tables, disjoint
/// diagnostic span and unit table (capacity, or 24 slots for zero).
/// The count names the initialized prefix. All inputs remain private
/// through completion of the pass, including the final Mesa validation.
pub(crate) unsafe fn run(shader: Ptr, ctx: &Lower<'_>) -> bool {
    use pectin_graphics_v3d::compiler::{NirMetadata, NirPass};

    // SAFETY: The selected stage retains the context. Each instruction
    // gets its function's private builder. No operand escapes the visit.
    unsafe {
        NirPass::Instructions(NirMetadata::None).run(shader, |builder, instr| {
            visit(ctx, Alu::borrow(builder), instr)
        });
    }
    !ctx.failed.get()
}
