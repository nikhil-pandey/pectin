//! Metal render pipeline state shared by compilation and draw encoding.
#![forbid(unsafe_code)]

#[cfg(test)]
pub(crate) mod parity;

pub(crate) mod attributes;
pub(crate) mod draw;
pub(crate) mod raster;
pub(crate) mod stage;
pub(crate) mod templates;
pub(crate) mod xr;

use crate::texture::format::Native;
use core::mem::offset_of;

// mf_attr_type. Integer attributes feeding a float input convert numerically,
// without normalization. Only those formats need a lookup of the NIR input.
#[repr(u8)]
#[derive(Clone, Copy)]
enum Attribute {
    Float = 0,
    Half,
    UbyteNorm,
    ByteNorm,
    UshortNorm,
    ShortNorm,
    Uint,
    Int,
    Ushort,
    Ubyte,
    UbyteScaled,
    Byte,
    ByteScaled,
    UshortScaled,
    Short,
    ShortScaled,
    UintScaled,
    IntScaled,
    Uint2101010Norm,
    Int2101010Norm,
}

#[repr(C)]
#[derive(Default)]
pub struct VertexFormat {
    kind: u8,
    scaled: u8,
    components: u8,
}

pub fn vertex_format(metal: u8) -> VertexFormat {
    use Attribute::*;
    // MTLVertexFormat encodes two to four components together, with the
    // corresponding scalar byte, short and half formats in a separate range.
    const SMALL: [Attribute; 9] = [
        Ubyte, Byte, UbyteNorm, ByteNorm, Ushort, Short, UshortNorm, ShortNorm, Half,
    ];
    let (kind, components) = match metal {
        1..=27 => (SMALL[usize::from(metal - 1) / 3], (metal - 1) % 3 + 2),
        28..=31 => (Float, metal - 27),
        32..=35 => (Int, metal - 31),
        36..=39 => (Uint, metal - 35),
        40 => (Int2101010Norm, 4),
        41 => (Uint2101010Norm, 4),
        45..=53 => (SMALL[usize::from(metal - 45)], 1),
        _ => return VertexFormat::default(),
    };
    let scaled = match kind {
        Ubyte => UbyteScaled as u8,
        Byte => ByteScaled as u8,
        Ushort => UshortScaled as u8,
        Short => ShortScaled as u8,
        Uint => UintScaled as u8,
        Int => IntScaled as u8,
        _ => 0,
    };
    VertexFormat {
        kind: kind as u8,
        scaled,
        components,
    }
}

#[repr(C)]
#[cfg_attr(test, derive(Clone, Copy, Default))]
pub(crate) struct ShaderInputs {
    vertex_inputs: u32,
    fetch: u32,
    outputs: u32,
    vertex: bool,
    fragment: bool,
    deferred: bool,
    alpha_to_coverage: bool,
    alpha_to_one: bool,
    msaa: bool,
}

#[repr(u8)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(crate) enum InputError {
    Ready,
    WrongStages,
    IndirectResources,
    MissingColor,
    AlphaOutputs,
    MultisampleFetch,
    MissingDescriptor,
    UnsupportedFormat,
    ConstantStep,
}

#[repr(C)]
pub(crate) struct InputStatus {
    pub(crate) error: InputError,
    pub(crate) index: u8,
}

const _: () = {
    assert!(size_of::<ShaderInputs>() == 20 && align_of::<ShaderInputs>() == 4);
    assert!(offset_of!(ShaderInputs, vertex_inputs) == 0);
    assert!(offset_of!(ShaderInputs, fetch) == 4 && offset_of!(ShaderInputs, outputs) == 8);
    assert!(offset_of!(ShaderInputs, vertex) == 12 && offset_of!(ShaderInputs, fragment) == 13);
    assert!(offset_of!(ShaderInputs, deferred) == 14);
    assert!(offset_of!(ShaderInputs, alpha_to_coverage) == 15);
    assert!(offset_of!(ShaderInputs, alpha_to_one) == 16 && offset_of!(ShaderInputs, msaa) == 17);
    assert!(size_of::<InputStatus>() == 2 && align_of::<InputStatus>() == 1);
    assert!(offset_of!(InputStatus, error) == 0 && offset_of!(InputStatus, index) == 1);
};

impl ShaderInputs {
    pub(crate) fn with_samples(mut self, samples: u32) -> Self {
        self.msaa = samples == 4;
        self
    }

    pub(crate) fn validate(
        &self,
        indirect: impl FnOnce() -> bool,
        has_color: impl Fn(usize) -> bool,
        has_descriptor: impl FnOnce() -> bool,
    ) -> Result<(), InputStatus> {
        use InputError::*;
        let fail = |error| Err(InputStatus { error, index: 0 });
        if !self.vertex || !self.fragment {
            return fail(WrongStages);
        }
        // Compositor draws neither look up argument textures nor list indirect buffers.
        if self.deferred && indirect() {
            return fail(IndirectResources);
        }
        for index in 0..8 {
            if self.fetch & (1 << index) != 0 && !has_color(index as usize) {
                return Err(InputStatus {
                    error: MissingColor,
                    index,
                });
            }
        }
        // Metal takes coverage from output 0 before replacing its alpha alone.
        // V3D replaces all outputs, and shader lowering would run before coverage.
        if self.alpha_to_coverage && self.alpha_to_one && self.outputs & !1 != 0 {
            return fail(AlphaOutputs);
        }
        // A 4x tile buffer read returns all four samples.
        if self.msaa && self.fetch != 0 {
            return fail(MultisampleFetch);
        }
        if self.vertex_inputs != 0 && !has_descriptor() {
            return fail(MissingDescriptor);
        }
        Ok(())
    }

    pub(crate) fn attributes(
        &self,
        metal: impl Fn(usize) -> u8,
        buffer: impl Fn(usize) -> u8,
        step: impl Fn(usize) -> u8,
        float_input: impl Fn(u8) -> bool,
        mut append: impl FnMut(u8, u8, u8),
    ) -> InputStatus {
        use InputError::*;
        for index in 0..16 {
            if self.vertex_inputs & (1 << index) == 0 {
                continue;
            }
            let format = vertex_format(metal(index as usize));
            if format.components == 0 {
                return InputStatus {
                    error: UnsupportedFormat,
                    index,
                };
            }
            let slot = buffer(index as usize);
            if slot >= 31 {
                return InputStatus {
                    error: UnsupportedFormat,
                    index,
                };
            }
            if step(slot as usize) == 0 {
                return InputStatus {
                    error: ConstantStep,
                    index,
                };
            }
            let kind = if format.scaled != 0 && float_input(index) {
                format.scaled
            } else {
                format.kind
            };
            append(index, kind, format.components);
        }
        InputStatus {
            error: Ready,
            index: 0,
        }
    }
}

#[repr(C)]
#[cfg_attr(test, derive(Clone, Copy, Default))]
pub struct VertexLayout {
    pub(crate) stride: u32,
    pub(crate) step_function: u8,
    step_rate: u32,
}

#[repr(C)]
#[derive(Default)]
pub struct VertexBinding {
    stride: u32,
    divisor: u32,
    // One main and four extra buffers. Slot entries store Metal index + 1.
    buffers: [u8; 5],
    slot: u8,
    fresh: bool,
}

impl VertexBinding {
    pub fn bind(mut self, buffer: u8, layout: VertexLayout, dynamic_stride: u32) -> Self {
        // The pipeline validates Metal buffer indices before a draw.
        let Some(index) = buffer.checked_add(1) else {
            self.slot = u8::MAX;
            return self;
        };
        let Some(slot) = self.buffers.iter().position(|&b| b == 0 || b == index) else {
            self.slot = u8::MAX;
            return self;
        };
        self.slot = slot as u8;
        self.fresh = self.buffers[slot] == 0;
        self.buffers[slot] = index;
        self.stride = if layout.stride == u32::MAX {
            dynamic_stride
        } else {
            layout.stride
        };
        self.divisor = if layout.step_function == 2 {
            layout.step_rate.max(1)
        } else {
            0
        };
        self
    }
}

#[repr(u8)]
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(crate) enum VertexStatus {
    #[default]
    Ready,
    Full,
    Unbound,
    UploadFailed,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct VertexSlots {
    divisors: [u32; 16],
    slots: [u8; 16],
    count: u8,
    pub(crate) status: VertexStatus,
    pub(crate) buffer: u8,
}

const _: () = {
    assert!(size_of::<VertexSlots>() == 84 && align_of::<VertexSlots>() == 4);
    assert!(offset_of!(VertexSlots, divisors) == 0 && offset_of!(VertexSlots, slots) == 64);
    assert!(offset_of!(VertexSlots, count) == 80 && offset_of!(VertexSlots, status) == 81);
    assert!(offset_of!(VertexSlots, buffer) == 82);
};

/// Visit attributes in location order. A new slot is bound immediately so an
/// earlier upload failure takes precedence over any later invalid binding.
pub(crate) fn bind_vertices(
    count: u32,
    indices: &[u8; 16],
    layout: impl Fn(usize) -> (VertexLayout, u32),
    upload: impl Fn(usize) -> u32,
    bound: impl Fn(usize) -> bool,
    mut bind: impl FnMut(u8, u8, u32, u32) -> bool,
) -> VertexSlots {
    let mut result = VertexSlots::default();
    let mut binding = VertexBinding::default();
    let Some(attributes) = indices.get(..count as usize) else {
        result.status = VertexStatus::Full;
        return result;
    };
    for (i, &buffer) in attributes.iter().enumerate() {
        let index = usize::from(buffer);
        if index >= crate::compiler::BUFFERS {
            result.status = VertexStatus::Unbound;
            result.buffer = buffer;
            break;
        }
        let (layout, stride) = layout(index);
        binding = binding.bind(buffer, layout, stride);
        if binding.slot == u8::MAX {
            result.status = VertexStatus::Full;
            break;
        }
        if binding.fresh {
            let upload = upload(index);
            if upload == 0 && !bound(index) {
                result.status = VertexStatus::Unbound;
                result.buffer = buffer;
                break;
            }
            if !bind(buffer, binding.slot, binding.stride, upload) {
                result.status = VertexStatus::UploadFailed;
                break;
            }
        }
        result.slots[i] = binding.slot;
        result.divisors[i] = binding.divisor;
        result.count += 1;
    }
    result
}

// Both mf_fs_ms.blend and mf_draw_rt use the same six bytes. Software
// factors are Gallium's pipe_blendfactor, hardware factors are V3D's.
#[repr(C)]
#[derive(Clone, Copy, Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Blend {
    src_rgb: u8,
    dst_rgb: u8,
    op_rgb: u8,
    src_a: u8,
    dst_a: u8,
    op_a: u8,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Color {
    pub(crate) pixel_format: u32,
    blend: u8,
    factors: Blend,
    write_mask: u8,
}

#[repr(C)]
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct DrawTarget {
    blend: bool,
    factors: Blend,
    write_mask: u8,
}

#[repr(u8)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub enum BlendMode {
    Hardware,
    Software,
    InvalidXr,
    InvalidBlend,
}

#[repr(C)]
pub struct Samples {
    count: u8,
    msaa: bool,
    coverage: bool,
    mask: bool,
}

pub fn samples(requested: u32, coverage: bool, mask: bool) -> Samples {
    let msaa = requested == 4;
    Samples {
        count: match requested {
            0 | 1 => 1,
            4 => 4,
            _ => 0,
        },
        msaa,
        coverage: msaa && coverage,
        mask: msaa && mask,
    }
}

#[repr(u8)]
#[derive(Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
enum ColorError {
    #[default]
    None,
    Format,
    Xr,
    Blend,
}

#[repr(C)]
#[derive(Default)]
pub struct ColorPlan {
    colors: [Color; 8],
    formats: [u32; 8],
    blends: [Blend; 8],
    software: bool,
    count: u8,
    error: ColorError,
    failed: u8,
}

const _: () = {
    assert!(size_of::<Samples>() == 4 && align_of::<Samples>() == 1);
    assert!(size_of::<ColorPlan>() == 180 && align_of::<ColorPlan>() == 4);
    assert!(offset_of!(ColorPlan, formats) == 96);
    assert!(offset_of!(ColorPlan, blends) == 128);
    assert!(offset_of!(ColorPlan, software) == 176);
    assert!(offset_of!(ColorPlan, failed) == 179);
};

pub fn color_plan(
    colors: &[Color; 8],
    fragment: bool,
    msaa: bool,
    alpha_to_one: bool,
    blends: impl Fn(u32) -> bool,
) -> ColorPlan {
    let mut plan = ColorPlan::default();
    for (i, original) in colors.iter().enumerate() {
        // Vertex-only pipelines disable writes but still validate the requested blend.
        let mut color = *original;
        if !fragment {
            color.blend = 0;
            color.write_mask = 0;
        }
        plan.colors[i] = color;
        if color.pixel_format == 0 {
            continue;
        }
        let Some(format) = crate::texture::format::target(color.pixel_format) else {
            plan.error = ColorError::Format;
            plan.failed = i as u8;
            return plan;
        };
        let format = u32::from(format);
        plan.formats[i] = format;
        let blendable = color.blend != 0 && blends(format);
        match original.mode(format, i as u8, msaa, alpha_to_one, blendable) {
            BlendMode::Hardware => {}
            BlendMode::Software => plan.software |= color.blend != 0,
            invalid => {
                plan.error = match invalid {
                    BlendMode::InvalidXr => ColorError::Xr,
                    _ => ColorError::Blend,
                };
                plan.failed = i as u8;
                return plan;
            }
        }
        plan.count = i as u8 + 1;
    }
    if plan.software {
        for i in 0..usize::from(plan.count) {
            plan.blends[i] = plan.colors[i].shader();
        }
    }
    plan
}

impl Blend {
    fn map(self, factor: impl Fn(u8) -> u8) -> Self {
        Self {
            src_rgb: factor(self.src_rgb),
            dst_rgb: factor(self.dst_rgb),
            src_a: factor(self.src_a),
            dst_a: factor(self.dst_a),
            ..self
        }
    }
}

impl Color {
    #[cfg(native_mfcs_test)]
    pub(crate) fn capture(
        pixel_format: u32,
        [blend, src_rgb, dst_rgb, op_rgb, src_a, dst_a, op_a]: [u8; 7],
        write_mask: u8,
    ) -> Self {
        Self {
            pixel_format,
            blend,
            factors: Blend {
                src_rgb,
                dst_rgb,
                op_rgb,
                src_a,
                dst_a,
                op_a,
            },
            write_mask,
        }
    }

    pub fn mode(
        &self,
        format: u32,
        index: u8,
        msaa: bool,
        alpha_to_one: bool,
        blendable: bool,
    ) -> BlendMode {
        if format == Native::Bgr10Xr as u32
            && (index != 0 || msaa || self.blend != 0 || alpha_to_one)
        {
            return BlendMode::InvalidXr;
        }
        if self.blend == 0 {
            return BlendMode::Hardware;
        }
        let b = self.factors;
        let max = b.src_rgb.max(b.dst_rgb).max(b.src_a).max(b.dst_a);
        if max > 18 || b.op_rgb > 4 || b.op_a > 4 {
            return BlendMode::InvalidBlend;
        }
        // The tile buffer drops source alpha on one- and two-channel half floats.
        let no_alpha = (format == Native::R16F as u32 || format == Native::Rg16F as u32)
            && (matches!(b.src_rgb, 4 | 5) || matches!(b.dst_rgb, 4 | 5));
        if !blendable || no_alpha || max > 14 {
            BlendMode::Software
        } else {
            BlendMode::Hardware
        }
    }

    // If any attachment needs shader blending, the shader blends all of
    // them. Disabled attachments use source * one + destination * zero.
    pub fn shader(&self) -> Blend {
        const ONE: u8 = 1;
        const ZERO: u8 = 17;
        const PIPE: [u8; 19] = [
            ZERO, ONE, 2, 18, 3, 19, 5, 21, 4, 20, 6, 7, 23, 8, 24, 9, 25, 10, 26,
        ];
        if self.blend == 0 {
            return Blend {
                src_rgb: ONE,
                dst_rgb: ZERO,
                op_rgb: 0,
                src_a: ONE,
                dst_a: ZERO,
                op_a: 0,
            };
        }
        self.factors
            .map(|f| PIPE.get(usize::from(f)).copied().unwrap_or(ONE))
    }

    pub fn target(&self, format: u32, software: bool) -> DrawTarget {
        if self.pixel_format == 0 {
            return DrawTarget::default();
        }
        let write_mask = if format == Native::Bgr10Xr as u32 {
            u8::from(self.write_mask & 14 != 0)
        } else {
            // Metal numbers channels from the high end of the low nibble.
            self.write_mask.reverse_bits() >> 4
        };
        DrawTarget {
            blend: self.blend != 0 && !software,
            factors: self.factors.map(|f| target_factor(format, f)),
            write_mask,
        }
    }
}

pub fn target_factor(format: u32, factor: u8) -> u8 {
    // Blending reads destination alpha as one on these formats even if
    // the tile buffer has storage for alpha.
    if (8..=10).contains(&factor)
        && [
            Native::Rg11B10F,
            Native::Rgb565,
            Native::R8Unorm,
            Native::Rg8Unorm,
        ]
        .iter()
        .any(|&f| format == f as u32)
    {
        return u8::from(factor == 8);
    }
    const V3D: [u8; 15] = [0, 1, 2, 3, 6, 7, 4, 5, 8, 9, 14, 10, 11, 12, 13];
    V3D.get(usize::from(factor)).copied().unwrap_or(u8::MAX)
}

#[repr(C)]
pub struct ShaderIo {
    writes_layer: bool,
    writes_point_size: bool,
    reads_point_coord: bool,
}

#[repr(C)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Primitive {
    pub(crate) kind: u8,
    pub(crate) layer_prim: u8,
    pub(crate) points: u8,
    restart: bool,
}

impl ShaderIo {
    pub fn predict(&self, topology: u8) -> Primitive {
        // Use the declared topology. QuartzCore triangle shaders can also
        // access point attributes.
        let primitive = match topology {
            1 => 0,
            2 => 1,
            _ => 3,
        };
        self.primitive(primitive, false, 0, false, 0)
    }

    pub fn primitive(
        &self,
        metal: u8,
        vertex_only: bool,
        fill: u8,
        flip: bool,
        restart: u8,
    ) -> Primitive {
        // Vertex-only pipelines run every vertex, including incomplete
        // primitives. Indexed restart still follows the original Metal draw.
        let raster = if vertex_only { 0 } else { metal };
        // mf_prim_type and 1 + MF_GS_PRIM_* in the layered variant key.
        let (kind, layer) = match raster {
            0 => (5, 1),
            1 => (3, 2),
            2 => (4, 2),
            3 => (0, 3),
            4 => (1, 4),
            _ => (u8::MAX, 0),
        };
        let points =
            if (raster == 0 || fill == 2) && (self.writes_point_size || self.reads_point_coord) {
                1 + u8::from(flip && self.reads_point_coord)
            } else {
                0
            };
        Primitive {
            kind,
            layer_prim: if self.writes_layer { layer } else { 0 },
            points,
            restart: if restart == 0 {
                matches!(metal, 2 | 4)
            } else {
                restart == 2
            },
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(crate) struct StencilStep {
    pub(crate) number: u8,
    pub(crate) reference: u8,
    pub(crate) depth_write: u8,
    pub(crate) front: u8,
    pub(crate) back: u8,
}

#[repr(C)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(crate) struct StencilDraws {
    count: u8,
    steps: [StencilStep; 9],
}

// First clear the selected stencil bits and write depth. Then replace
// each enabled bit where the fragment shader reports it as set.
pub(crate) fn stencil_draws(front: u8, back: u8, depth_write: bool) -> StencilDraws {
    let mut steps = [StencilStep::default(); 9];
    steps[0] = StencilStep {
        front,
        back,
        depth_write: depth_write.into(),
        ..StencilStep::default()
    };
    let mut count = 1;
    for index in 0..8 {
        let bit = 1 << index;
        if (front | back) & bit != 0 {
            steps[count] = StencilStep {
                number: index + 1,
                reference: 255,
                depth_write: 0,
                front: front & bit,
                back: back & bit,
            };
            count += 1;
        }
    }
    StencilDraws {
        count: count as u8,
        steps,
    }
}

const _: () = {
    assert!(size_of::<StencilStep>() == 5 && align_of::<StencilStep>() == 1);
    assert!(size_of::<StencilDraws>() == 46 && align_of::<StencilDraws>() == 1);
    assert!(offset_of!(StencilDraws, steps) == 1);
};

#[cfg(native_split_pass)]
impl MetalStencil {
    pub(crate) fn split_face() -> Self {
        Self {
            compare: 7,
            fail: 0,
            depth_fail: 0,
            pass: 2,
            read_mask: 0xff,
            write_mask: 0xff,
        }
    }
}

#[repr(C)]
#[cfg_attr(test, derive(Clone, Copy, Debug, PartialEq))]
pub struct MetalStencil {
    pub(crate) compare: u8,
    fail: u8,
    depth_fail: u8,
    pub(crate) pass: u8,
    read_mask: u8,
    pub(crate) write_mask: u8,
}

#[repr(C)]
#[derive(PartialEq, Eq)]
#[cfg_attr(test, derive(Debug))]
pub struct Stencil {
    func: u8,
    fail_op: u8,
    depth_fail_op: u8,
    pass_op: u8,
    compare_mask: u8,
    write_mask: u8,
    reference: u8,
}

impl MetalStencil {
    pub fn face(&self, reference: u32) -> Stencil {
        // Keep and Zero have the opposite order in mf_stencil_op.
        let op = |value| match value {
            0 => 1,
            1 => 0,
            _ => value,
        };
        Stencil {
            func: self.compare,
            fail_op: op(self.fail),
            depth_fail_op: op(self.depth_fail),
            pass_op: op(self.pass),
            compare_mask: self.read_mask,
            write_mask: self.write_mask,
            reference: reference as u8,
        }
    }
}

const _: () = {
    assert!(size_of::<VertexFormat>() == 3 && align_of::<VertexFormat>() == 1);
    assert!(offset_of!(VertexFormat, kind) == 0);
    assert!(offset_of!(VertexFormat, scaled) == 1);
    assert!(offset_of!(VertexFormat, components) == 2);
    assert!(size_of::<VertexLayout>() == 12 && align_of::<VertexLayout>() == 4);
    assert!(offset_of!(VertexLayout, stride) == 0);
    assert!(offset_of!(VertexLayout, step_function) == 4);
    assert!(offset_of!(VertexLayout, step_rate) == 8);
    assert!(size_of::<VertexBinding>() == 16 && align_of::<VertexBinding>() == 4);
    assert!(offset_of!(VertexBinding, stride) == 0);
    assert!(offset_of!(VertexBinding, divisor) == 4);
    assert!(offset_of!(VertexBinding, buffers) == 8);
    assert!(offset_of!(VertexBinding, slot) == 13);
    assert!(offset_of!(VertexBinding, fresh) == 14);
    assert!(size_of::<Blend>() == 6 && align_of::<Blend>() == 1);
    assert!(offset_of!(Blend, src_rgb) == 0);
    assert!(offset_of!(Blend, dst_rgb) == 1);
    assert!(offset_of!(Blend, op_rgb) == 2);
    assert!(offset_of!(Blend, src_a) == 3);
    assert!(offset_of!(Blend, dst_a) == 4);
    assert!(offset_of!(Blend, op_a) == 5);
    assert!(size_of::<Color>() == 12 && align_of::<Color>() == 4);
    assert!(offset_of!(Color, pixel_format) == 0);
    assert!(offset_of!(Color, blend) == 4);
    assert!(offset_of!(Color, factors) == 5);
    assert!(offset_of!(Color, write_mask) == 11);
    assert!(size_of::<DrawTarget>() == 8 && align_of::<DrawTarget>() == 1);
    assert!(offset_of!(DrawTarget, blend) == 0);
    assert!(offset_of!(DrawTarget, factors) == 1);
    assert!(offset_of!(DrawTarget, write_mask) == 7);
    assert!(size_of::<ShaderIo>() == 3 && align_of::<ShaderIo>() == 1);
    assert!(offset_of!(ShaderIo, writes_layer) == 0);
    assert!(offset_of!(ShaderIo, writes_point_size) == 1);
    assert!(offset_of!(ShaderIo, reads_point_coord) == 2);
    assert!(size_of::<Primitive>() == 4 && align_of::<Primitive>() == 1);
    assert!(offset_of!(Primitive, kind) == 0);
    assert!(offset_of!(Primitive, layer_prim) == 1);
    assert!(offset_of!(Primitive, points) == 2);
    assert!(offset_of!(Primitive, restart) == 3);
    assert!(size_of::<MetalStencil>() == 6 && align_of::<MetalStencil>() == 1);
    assert!(offset_of!(MetalStencil, compare) == 0);
    assert!(offset_of!(MetalStencil, fail) == 1);
    assert!(offset_of!(MetalStencil, depth_fail) == 2);
    assert!(offset_of!(MetalStencil, pass) == 3);
    assert!(offset_of!(MetalStencil, read_mask) == 4);
    assert!(offset_of!(MetalStencil, write_mask) == 5);
    assert!(size_of::<Stencil>() == 7 && align_of::<Stencil>() == 1);
    assert!(offset_of!(Stencil, func) == 0);
    assert!(offset_of!(Stencil, fail_op) == 1);
    assert!(offset_of!(Stencil, depth_fail_op) == 2);
    assert!(offset_of!(Stencil, pass_op) == 3);
    assert!(offset_of!(Stencil, compare_mask) == 4);
    assert!(offset_of!(Stencil, write_mask) == 5);
    assert!(offset_of!(Stencil, reference) == 6);
};

// WindowServer's fixed-position shader consumes four floats out of each
// 48-byte vertex. The remaining attributes need not be initialized.
#[repr(C)]
pub struct Position(pub [f32; 4]);

#[repr(C)]
pub struct Transform(pub [f32; 16]);

#[repr(C)]
pub struct Coverage {
    pub rects: [[i32; 4]; 64],
    pub count: u32,
}

const _: () = {
    assert!(size_of::<Position>() == 16 && align_of::<Position>() == 4);
    assert!(size_of::<Transform>() == 64 && align_of::<Transform>() == 4);
    assert!(size_of::<Coverage>() == 1028 && align_of::<Coverage>() == 4);
    assert!(offset_of!(Coverage, rects) == 0 && offset_of!(Coverage, count) == 1024);
};

/// Bound each triangle separately, or the entire strip as one rectangle.
/// Reject the whole draw if any vertex cannot be bounded conservatively.
pub fn coverage(
    Transform(m): Transform,
    width: u32,
    height: u32,
    n: u32,
    strip: bool,
    mut position: impl FnMut(u32) -> Position,
) -> Option<Coverage> {
    if !(3..=192).contains(&n)
        || [3, 7, 8, 9, 11].into_iter().any(|i| m[i] != 0.0)
        || m[15] != 1.0
        || !m.iter().all(|x| (-8.0..=8.0).contains(x))
    {
        return None;
    }

    let mut out = Coverage {
        rects: [[0; 4]; 64],
        count: 0,
    };
    let mut lo = [0.0_f64; 2];
    let mut hi = lo;
    for i in 0..n {
        let Position([x, y, z, w]) = position(i);
        // Bound source magnitudes too so flushing a tiny scale to zero
        // cannot move the vertex by a pixel.
        if w != 1.0
            || !(-65536.0..=65536.0).contains(&x)
            || !(-65536.0..=65536.0).contains(&y)
            || !(-8192.0..=8192.0).contains(&z)
        {
            return None;
        }
        for j in 0..2 {
            let a = f64::from(m[j]) * f64::from(x);
            let b = f64::from(m[j + 4]) * f64::from(y);
            if !(-8.0..=8.0).contains(&a) || !(-8.0..=8.0).contains(&b) {
                return None;
            }
            let clip = a + b + f64::from(m[j + 12]);
            if !(-2.0..=2.0).contains(&clip) {
                return None;
            }
            let pos = if j == 0 {
                (1.0 + clip) * 0.5 * f64::from(width)
            } else {
                (1.0 - clip) * 0.5 * f64::from(height)
            };
            if i == 0 || (!strip && i % 3 == 0) {
                lo[j] = pos;
                hi[j] = pos;
            } else {
                lo[j] = lo[j].min(pos);
                hi[j] = hi[j].max(pos);
            }
        }
        let complete = if strip { i + 1 == n } else { i % 3 == 2 };
        if complete {
            // Absolute terms sum to at most 24. Float rounding contributes
            // < 24*4*2^-23*4096 < 0.05 pixels. Pad for viewport and subpixel rounding.
            out.rects[out.count as usize] = [
                (lo[0] - 2.0) as i32,
                (lo[1] - 2.0) as i32,
                (hi[0] + 3.0) as i32,
                (hi[1] + 3.0) as i32,
            ];
            out.count += 1;
        }
    }
    Some(out)
}

// Descriptor fields shared by the in-process lookup and the persistent key.
// Serialize individual values in native byte order, never C struct padding.
#[repr(C)]
pub(crate) struct VertexAttribute {
    pub(crate) format: u8,
    pub(crate) buffer: u8,
    offset: u32,
}

#[repr(C)]
pub(crate) struct PipelineState {
    pub(crate) color: [Color; 8],
    depth_format: u32,
    stencil_format: u32,
    sample_count: u32,
    alpha_to_coverage: u8,
    alpha_to_one: u8,
    opengl: u8,
    logic_op: u8,
    has_sample_mask: u8,
    sample_mask: u8,
    sample_coverage: f32,
    rasterization_enabled: u8,
    pub(crate) has_vertex_desc: u8,
    pub(crate) attr: [VertexAttribute; 16],
    pub(crate) layout: [VertexLayout; 31],
}

#[cfg(any(native_pipeline_test, native_mfcs_test))]
impl PipelineState {
    #[cfg(native_split_pass)]
    pub(crate) fn split_target(&mut self, layered: bool, color: Option<[u8; 7]>) {
        if layered {
            self.depth_format = 252;
            return;
        }
        self.stencil_format = 253;
        if let Some([blend, src_rgb, dst_rgb, op_rgb, src_a, dst_a, op_a]) = color {
            self.color[0].blend = blend;
            self.color[0].factors = Blend {
                src_rgb,
                dst_rgb,
                op_rgb,
                src_a,
                dst_a,
                op_a,
            };
        } else {
            self.color[0] = Color::default();
        }
    }

    #[cfg(any(native_mfcs_test, all(native_pipeline_test, feature = "comparison")))]
    pub(crate) fn vertex_fixture(&mut self, stride: u32, formats: [u8; 2], offset: u32) {
        self.has_vertex_desc = 1;
        self.layout[0] = VertexLayout {
            stride,
            step_function: 1,
            step_rate: 1,
        };
        self.attr[0].format = formats[0];
        self.attr[1].format = formats[1];
        self.attr[1].offset = offset;
    }

    #[cfg(feature = "comparison")]
    pub(crate) fn clip_target(&mut self, depth_format: u32, samples: u32, blend: bool) {
        self.depth_format = depth_format;
        self.sample_count = samples;
        self.color[0].blend = u8::from(blend);
    }

    #[cfg(native_mfcs_test)]
    pub(crate) fn capture_attribute(&mut self, [slot, format, offset, buffer]: [u32; 4]) {
        self.has_vertex_desc = 1;
        self.attr[slot as usize] = VertexAttribute {
            format: format as u8,
            buffer: buffer as u8,
            offset,
        };
    }

    #[cfg(native_mfcs_test)]
    pub(crate) fn capture_layout(&mut self, [slot, stride, function, step_rate]: [u32; 4]) {
        self.has_vertex_desc = 1;
        self.layout[slot as usize] = VertexLayout {
            stride,
            step_function: function as u8,
            step_rate,
        };
    }

    #[cfg(native_mfcs_test)]
    pub(crate) fn multisample(&mut self, count: u32, coverage: u8) {
        self.sample_count = count;
        self.alpha_to_coverage = coverage;
    }

    #[cfg(native_mfcs_test)]
    pub(crate) fn depth_stencil(&mut self, depth: u32, stencil: u32) {
        self.depth_format = depth;
        self.stencil_format = stencil;
    }

    pub(crate) fn set_target(&mut self, pixel_format: u32, factors: Option<[u8; 3]>) {
        let [src_rgb, dst_rgb, src_a] = factors.unwrap_or_default();
        self.color[0] = Color {
            pixel_format,
            blend: u8::from(factors.is_some()),
            factors: Blend {
                src_rgb,
                dst_rgb,
                src_a,
                ..Blend::default()
            },
            write_mask: 15,
        };
        self.rasterization_enabled = 1;
        self.sample_count = 1;
    }
}

pub(crate) struct KeyStage<'a> {
    pub address: usize,
    pub size: usize,
    pub name: &'a [u8],
    pub constants: Option<&'a Constants>,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Constants {
    set: [u64; 2],
    // Constants not selected by the mask need not have been initialized.
    values: [[core::mem::MaybeUninit<u8>; 16]; 128],
}

impl Constants {
    #[cfg(native_mfcs_test)]
    pub(crate) fn capture(set: [u64; 2], values: [[core::mem::MaybeUninit<u8>; 16]; 128]) -> Self {
        Self { set, values }
    }

    #[cfg(native_mfcs_test)]
    pub(crate) fn raw(&self) -> (&[u64; 2], &[[core::mem::MaybeUninit<u8>; 16]; 128]) {
        (&self.set, &self.values)
    }

    // Both compute and render use the same AIR table. Only selected input
    // rows are live. Clear all other rows and the tails of scalar values.
    pub(crate) fn pack(
        set: [u64; 2],
        mut fill: impl FnMut(usize, &mut [core::mem::MaybeUninit<u8>; 16]),
    ) -> Option<Self> {
        if set == [0, 0] {
            return None;
        }
        let values = core::array::from_fn(|index| {
            let mut row = [core::mem::MaybeUninit::new(0); 16];
            if set[index / 64] & (1 << (index % 64)) != 0 {
                fill(index, &mut row);
            }
            row
        });
        Some(Self { set, values })
    }

    pub(crate) fn packed_rows(&self) -> Option<Self> {
        Self::pack(self.set, |index, row| *row = self.values[index])
    }
}

pub(crate) enum KeyPart<'a> {
    Bytes(&'a [u8]),
    Constant(&'a [core::mem::MaybeUninit<u8>; 16]),
}

impl PipelineState {
    pub(crate) fn key_bytes(
        &self,
        stages: [KeyStage; 2],
        topology: u8,
        fs_config: u8,
    ) -> Option<Vec<core::mem::MaybeUninit<u8>>> {
        let mut data = Vec::new();
        self.share_key(stages, topology, fs_config, |part| {
            let n = match part {
                KeyPart::Bytes(bytes) => bytes.len(),
                KeyPart::Constant(row) => row.len(),
            };
            let end = data.len().checked_add(n)?;
            if end > data.capacity() {
                // Match the native 1 KiB initial allocation and doubling.
                let cap = end.max(1024).checked_next_power_of_two()?;
                data.try_reserve_exact(cap - data.len()).ok()?;
            }
            match part {
                KeyPart::Bytes(bytes) => {
                    data.extend(bytes.iter().copied().map(core::mem::MaybeUninit::new))
                }
                KeyPart::Constant(row) => data.extend_from_slice(row),
            }
            Some(())
        })?;
        Some(data)
    }

    fn share_key(
        &self,
        stages: [KeyStage; 2],
        topology: u8,
        fs_config: u8,
        mut put: impl FnMut(KeyPart) -> Option<()>,
    ) -> Option<()> {
        use KeyPart::{Bytes, Constant};
        for stage in &stages {
            put(Bytes(&stage.address.to_ne_bytes()))?;
            put(Bytes(&stage.size.to_ne_bytes()))?;
        }
        for stage in &stages {
            put(Bytes(stage.name))?;
        }
        for color in &self.color {
            let f = color.factors;
            put(Bytes(&color.pixel_format.to_ne_bytes()))?;
            put(Bytes(&[
                color.blend,
                f.src_rgb,
                f.dst_rgb,
                f.op_rgb,
                f.src_a,
                f.dst_a,
                f.op_a,
                color.write_mask,
            ]))?;
        }
        put(Bytes(&self.depth_format.to_ne_bytes()))?;
        put(Bytes(&self.stencil_format.to_ne_bytes()))?;
        put(Bytes(&self.sample_count.to_ne_bytes()))?;
        put(Bytes(&[
            self.alpha_to_coverage,
            self.alpha_to_one,
            self.rasterization_enabled,
            self.has_vertex_desc,
            topology,
            fs_config,
            self.opengl,
            self.logic_op,
            self.has_sample_mask,
            self.sample_mask,
        ]))?;
        put(Bytes(&self.sample_coverage.to_ne_bytes()))?;
        for a in &self.attr {
            put(Bytes(&[a.format]))?;
            put(Bytes(&[a.buffer]))?;
            put(Bytes(&a.offset.to_ne_bytes()))?;
        }
        for l in &self.layout {
            put(Bytes(&l.stride.to_ne_bytes()))?;
            put(Bytes(&[l.step_function]))?;
            put(Bytes(&l.step_rate.to_ne_bytes()))?;
        }
        for stage in stages {
            let Some(constants) = stage.constants else {
                put(Bytes(&[0; 16]))?;
                continue;
            };
            let mut mask = [0; 16];
            mask[..8].copy_from_slice(&constants.set[0].to_ne_bytes());
            mask[8..].copy_from_slice(&constants.set[1].to_ne_bytes());
            put(Bytes(&mask))?;
            for (i, value) in constants.values.iter().enumerate() {
                if constants.set[i / 64] & (1 << (i % 64)) != 0 {
                    put(Constant(value))?;
                }
            }
        }
        Some(())
    }
}

const _: () = {
    assert!(size_of::<VertexAttribute>() == 8 && align_of::<VertexAttribute>() == 4);
    assert!(offset_of!(VertexAttribute, format) == 0);
    assert!(offset_of!(VertexAttribute, buffer) == 1);
    assert!(offset_of!(VertexAttribute, offset) == 4);
    assert!(size_of::<Constants>() == 2064 && align_of::<Constants>() == 8);
    assert!(offset_of!(Constants, set) == 0 && offset_of!(Constants, values) == 16);
    assert!(size_of::<PipelineState>() == 624 && align_of::<PipelineState>() == 4);
    assert!(offset_of!(PipelineState, color) == 0);
    assert!(offset_of!(PipelineState, depth_format) == 96);
    assert!(offset_of!(PipelineState, stencil_format) == 100);
    assert!(offset_of!(PipelineState, sample_count) == 104);
    assert!(offset_of!(PipelineState, alpha_to_coverage) == 108);
    assert!(offset_of!(PipelineState, alpha_to_one) == 109);
    assert!(offset_of!(PipelineState, opengl) == 110);
    assert!(offset_of!(PipelineState, logic_op) == 111);
    assert!(offset_of!(PipelineState, has_sample_mask) == 112);
    assert!(offset_of!(PipelineState, sample_mask) == 113);
    assert!(offset_of!(PipelineState, sample_coverage) == 116);
    assert!(offset_of!(PipelineState, rasterization_enabled) == 120);
    assert!(offset_of!(PipelineState, has_vertex_desc) == 121);
    assert!(offset_of!(PipelineState, attr) == 124);
    assert!(offset_of!(PipelineState, layout) == 252);
};
