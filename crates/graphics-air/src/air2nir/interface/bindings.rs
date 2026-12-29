//! Materialize the inputs and outputs of a validated AIR signature. Keep
//! resource publication in metadata order, including repeated slots and
//! bindings created before a later error.

use super::{Input, InputOp, OutputOp, PARAM_UBO, Plan};
use crate::air2nir::{
    pointer::{SHARED, SSBO, TEXTURE, UBO},
    values::{SAMPLER, VALUE},
};
use crate::llvm::Value;
use crate::nir::{
    Def, Local,
    values::{MEMBERS, Values},
};

// MF_AIR_TG_PARAM_OFF and MF_AIR_IB_PARAM_OFF in air2nir.h.
const THREADGROUP_OFFSET: u32 = 4384;
const IMAGEBLOCK_OFFSET: i32 = 272;

impl<'a> Input<'a> {
    pub(crate) fn bind(self, values: &mut Values<'a>, arg: Value<'a>) {
        let value = match self {
            Self::Skip => return,
            Self::Value(value) => value,
            Self::Emit(op, plan) => {
                let Some(value) = values.bind_input(arg, op, &plan) else {
                    return;
                };
                value
            }
        };
        let entry = values.create(arg, VALUE);
        values.set_definition(entry, value);
    }
}

impl<'a> Values<'a> {
    fn bind_input(&mut self, arg: Value<'a>, op: InputOp, plan: &Plan<'a>) -> Option<Def<'a>> {
        use InputOp::*;
        let b = self.b;
        let loc = plan.location;
        let slot = loc as usize;
        let value = match op {
            Null => {
                self.null(arg);
                return None;
            }
            UniformBuffer | StorageBuffer => {
                let kind = if matches!(op, StorageBuffer) {
                    SSBO
                } else {
                    UBO
                };
                let entry = self.create(arg, kind);
                self.set_resource(entry, loc);
                self.set_offset(entry, b.imm_int(0));
                let info = self.info();
                info.buffer_mask |= 1 << loc;
                // The mask has 32 bits. The size table excludes the UBO
                // reserved for runtime parameters.
                if let Some(size) = info.buffer_size.get_mut(slot) {
                    *size = plan.size;
                }
                return None;
            }
            Shared => {
                let entry = self.create(arg, SHARED);
                self.set_resource(entry, loc);
                let offset = b.load_ubo(
                    b.imm_int(PARAM_UBO as i32),
                    b.imm_int((THREADGROUP_OFFSET + 4 * loc) as i32),
                    1,
                    32,
                    4,
                );
                self.set_offset(entry, offset);
                b.shared_layout();
                self.info().tg_buffer_size[slot] = plan.size;
                return None;
            }
            Texture | Sampler => {
                let texture = matches!(op, Texture);
                let entry = self.create(arg, if texture { TEXTURE } else { SAMPLER });
                self.set_resource(entry, loc);
                let info = self.info();
                let mask = if texture {
                    &mut info.texture_mask
                } else {
                    &mut info.sampler_mask
                };
                *mask |= 1 << loc;
                return None;
            }
            Imageblock | Tile => {
                if matches!(op, Imageblock) {
                    self.info().imageblock_pixel_bytes = plan.size;
                    b.shared_layout();
                    self.imageblock_base();
                }
                let size = b.load_ubo(
                    b.imm_int(PARAM_UBO as i32),
                    b.imm_int(IMAGEBLOCK_OFFSET),
                    2,
                    32,
                    16,
                );
                self.imageblock_size(size);
                self.null(arg);
                return None;
            }
            Vertex | Flat | Linear | Smooth => {
                if matches!(op, Vertex) {
                    let info = self.info();
                    info.vertex_input_mask |= 1 << loc;
                    info.vertex_input_components[slot] = plan.components as u8;
                }
                let value = b.input(op, plan);
                match (plan.bits, plan.floating) {
                    (16, true) => b.f2f16(value),
                    (16, false) => b.i2i(value, 16),
                    _ => value,
                }
            }
            Position if plan.center => {
                let value = b.input(op, plan);
                let xy = b.fadd_imm(b.ffloor(b.trim_vector(value, 2)), 0.5);
                b.vec4(
                    b.channel(xy, 0),
                    b.channel(xy, 1),
                    b.channel(value, 2),
                    b.channel(value, 3),
                )
            }
            Fetch => {
                let value = b.input(op, plan);
                self.info().fb_fetch_mask |= 1 << loc;
                if plan.bits == 16 {
                    b.f2f16(value)
                } else {
                    value
                }
            }
            Layer => {
                let value = b.input(op, plan);
                self.info().reads_layer = true;
                if plan.bits == 16 {
                    b.u2u(value, 16)
                } else {
                    value
                }
            }
            PointCoord => {
                let pc = b.input(op, plan);
                self.info().reads_point_coord = true;
                b.vector(&[b.channel(pc, 0), b.fsub_imm(1.0, b.channel(pc, 1))])
            }
            InstanceId => b.iadd(b.input(InstanceId, plan), b.input(BaseInstance, plan)),
            Undef | SampleId | SampleMask | Position | FrontFace | VertexId | BaseInstance
            | BaseVertex => b.input(op, plan),
        };
        Some(value)
    }
}

#[derive(Clone, Copy)]
struct Output<'a> {
    variable: Local<'a>,
    floating: bool,
    clip_length: u32,
}

#[derive(Default)]
pub(crate) struct Outputs<'a> {
    slots: [Option<Output<'a>>; MEMBERS],
    count: usize,
}

impl<'a> Outputs<'a> {
    pub(crate) fn len(&self) -> usize {
        self.count
    }

    pub(crate) fn bind(&mut self, values: &mut Values<'a>, op: OutputOp, plan: &Plan<'a>) {
        use OutputOp::*;
        let index = self.count;
        self.count += 1;
        if matches!(op, Absent) {
            return;
        }
        let variable = values.b.output(op, plan);
        let info = values.info();
        let mut clip_length = 0;
        match op {
            Clip => clip_length = plan.components,
            PointSize => info.writes_point_size = true,
            Color => info.render_target_mask |= 1 << plan.location,
            Stencil => info.writes_stencil = true,
            Layer => info.writes_layer = true,
            Absent | Position | Varying | SecondSource | Depth | SampleMask => {}
        }
        self.slots[index] = Some(Output {
            variable,
            floating: plan.floating,
            clip_length,
        });
    }

    pub(crate) fn store(&self, values: &Values<'a>, index: usize, value: Option<Def<'a>>) {
        let (Some(output), Some(value)) = (self.slots[index], value) else {
            return;
        };
        let b = values.b;
        let value = match value.bits() {
            16 if output.floating => b.f2f32(value),
            16 => b.i2i32(value),
            1 => b.b2i32(value.predicate()),
            _ => value,
        };
        if output.clip_length != 0 {
            b.store_clip(output.variable, value, output.clip_length);
        } else {
            b.store(output.variable, value);
        }
    }
}
