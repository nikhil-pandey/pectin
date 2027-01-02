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
    Def, Local, LocalType,
    interface::{Interpolation, Variable},
    values::{MEMBERS, Values},
};

// MF_AIR_TG_PARAM_OFF and MF_AIR_IB_PARAM_OFF in air2nir.h.
const THREADGROUP_OFFSET: u32 = 4384;
const IMAGEBLOCK_OFFSET: i32 = 272;

// shader_enums.h, checked in air_math_abi.c for each target.
const VERTEX_GENERIC: u32 = 15;
const POSITION: u32 = 0;
const POINT_SIZE: u32 = 12;
const CLIP_DISTANCE: u32 = 17;
const LAYER: u32 = 22;
const POINT_COORD: u32 = 25;
const VARYING: u32 = 32;
const FRAG_DEPTH: u32 = 0;
const FRAG_STENCIL: u32 = 1;
const FRAG_SAMPLE_MASK: u32 = 3;
const FRAG_DATA: u32 = 4;

impl Plan<'_> {
    fn variable(&self, location: u32) -> Variable<'_> {
        Variable {
            name: self.name.variable_name(),
            kind: if self.floating {
                LocalType::Float
            } else {
                LocalType::Int
            },
            width: self.components,
            location,
        }
    }
}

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
                let (variable, interpolation) = match op {
                    Vertex => {
                        let mut variable = plan.variable(VERTEX_GENERIC + loc);
                        variable.name = Some(c"attr");
                        (variable, Interpolation::Default)
                    }
                    Flat => (plan.variable(VARYING + loc), Interpolation::Flat),
                    Linear => (plan.variable(VARYING + loc), Interpolation::Linear),
                    Smooth => (plan.variable(VARYING + loc), Interpolation::Smooth),
                    _ => unreachable!(),
                };
                let var = b.input_variable(variable, interpolation, plan.centroid, plan.sample);
                let value = if plan.center {
                    b.center_input(var, plan.components)
                } else {
                    b.load(var)
                };
                match (plan.bits, plan.floating) {
                    (16, true) => b.f2f16(value),
                    (16, false) => b.i2i(value, 16),
                    _ => value,
                }
            }
            Position => {
                let variable = Variable {
                    name: Some(c"air.position"),
                    kind: LocalType::Float,
                    width: 4,
                    location: POSITION,
                };
                let value = b.load(b.input_variable(variable, Interpolation::Linear, false, false));
                if !plan.center {
                    return Some(value);
                }
                let xy = b.fadd_imm(b.ffloor(b.trim_vector(value, 2)), 0.5);
                b.vec4(
                    b.channel(xy, 0),
                    b.channel(xy, 1),
                    b.channel(value, 2),
                    b.channel(value, 3),
                )
            }
            Fetch => {
                // Emit all four TLB loads before trimming to the signature.
                let channels = [0, 1, 2, 3].map(|component| b.fetch_channel(loc, component));
                let value = b.vector(&channels[..plan.components as usize]);
                self.info().fb_fetch_mask |= 1 << loc;
                if plan.bits == 16 {
                    b.f2f16(value)
                } else {
                    value
                }
            }
            Layer => {
                let variable = Variable {
                    name: Some(c"air.render_target_array_index"),
                    kind: LocalType::Uint,
                    width: 1,
                    location: LAYER,
                };
                let value = b.load(b.input_variable(variable, Interpolation::Flat, false, false));
                self.info().reads_layer = true;
                if plan.bits == 16 {
                    b.u2u(value, 16)
                } else {
                    value
                }
            }
            PointCoord => {
                let variable = Variable {
                    name: Some(c"air.point_coord"),
                    kind: LocalType::Float,
                    width: 2,
                    location: POINT_COORD,
                };
                let pc = b.load(b.input_variable(variable, Interpolation::Default, false, false));
                self.info().reads_point_coord = true;
                b.vector(&[b.channel(pc, 0), b.fsub_imm(1.0, b.channel(pc, 1))])
            }
            InstanceId => b.iadd(b.load_instance_id(), b.load_base_instance()),
            Undef => b.input_undef(plan.components, plan.bits),
            SampleId => b.load_sample_id(),
            SampleMask => b.load_sample_mask_in(),
            FrontFace => b.load_front_face(1),
            VertexId => b.load_vertex_id(),
            BaseInstance => b.load_base_instance(),
            BaseVertex => b.load_base_vertex(),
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
        let location = match op {
            Absent => return,
            Clip => CLIP_DISTANCE,
            Position => POSITION,
            PointSize => POINT_SIZE,
            Varying => VARYING + plan.location,
            Color | SecondSource => FRAG_DATA + plan.location,
            Depth => FRAG_DEPTH,
            Stencil => FRAG_STENCIL,
            SampleMask => FRAG_SAMPLE_MASK,
            Layer => LAYER,
        };
        let variable = values.b.output_variable(
            plan.variable(location),
            matches!(op, SecondSource),
            matches!(op, Clip),
            matches!(op, Depth),
        );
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
