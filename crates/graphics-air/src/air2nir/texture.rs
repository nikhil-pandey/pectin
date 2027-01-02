//! Texture operations on AIR calls. Resolve operands in translation order,
//! since a lookup may materialize a constant or an argument-buffer load.

use super::analysis;
use crate::nir::{
    Builder, Def, Pred,
    texture::{Call, Dim, Input, Lookup, Op, Source, Texel, Texture},
};
use core::ffi::CStr;

type Result<T> = core::result::Result<T, &'static CStr>;
const MISSING: &CStr = c"missing texture operand";
const BAD_SHAPE: &CStr = c"unsupported texture vector shape";
const NULL: u32 = u32::MAX;

pub(crate) type InlineSamplers = [u64; 8];

// AIR can emit one global per use of the same constexpr sampler. Look for
// an existing descriptor even when all inline slots have been assigned.
pub(crate) fn inline_sampler_slot(
    bits: u64,
    slots: &mut InlineSamplers,
    count: &mut u32,
) -> Option<u32> {
    let used = *count as usize;
    if let Some(slot) = slots.get(..used)?.iter().position(|&value| value == bits) {
        return Some(slot as u32);
    }
    *slots.get_mut(used)? = bits;
    *count += 1;
    Some(used as u32)
}

// The cache distinguishes null pointers, textures and samplers by kind.
pub(crate) struct Resource<'a> {
    pub kind: u32,
    pub slot: u32,
    pub nonnull: Option<Pred<'a>>,
}

impl Resource<'_> {
    pub(super) fn texture(&self) -> Option<u32> {
        match self.kind {
            7 => Some(NULL), // absent buffer and texture arguments both use a null pointer
            8 => Some(self.slot),
            _ => None,
        }
    }

    fn sampler(&self) -> Option<u32> {
        (self.kind == 9).then_some(self.slot)
    }
}

#[derive(Default)]
pub(crate) struct Effects {
    pub slot: Option<u32>,
    pub dimension: u8,
    pub gradients: bool,
}

pub(crate) enum Output<'a> {
    Value(Def<'a>),
    Sample(Def<'a>),
    Texture,
    Sampler,
    Store,
}

#[derive(Clone, Copy)]
struct Dimension {
    id: u8,
    dim: Dim,
    array: bool,
    depth: bool,
}

impl Dimension {
    fn parse(suffix: &[u8]) -> Option<Self> {
        // MF_AIR_TEX_* in air2nir.h. A multisampled array must not match
        // the ordinary 2D or multisample tag.
        const TAGS: &[(&[u8], Dim, bool, bool)] = &[
            (b"texture_2d", Dim::D2, false, false),
            (b"texture_1d", Dim::D1, false, false),
            (b"texture_1d_array", Dim::D1, true, false),
            (b"texture_cube", Dim::Cube, false, false),
            (b"texture_2d_array", Dim::D2, true, false),
            (b"texture_3d", Dim::D3, false, false),
            (b"texture_cube_array", Dim::Cube, true, false),
            (b"depth_2d", Dim::D2, false, true),
            (b"depth_2d_array", Dim::D2, true, true),
            (b"depth_cube", Dim::Cube, false, true),
            (b"texture_2d_ms", Dim::Ms, false, false),
            (b"depth_2d_ms", Dim::Ms, false, true),
            (b"depth_cube_array", Dim::Cube, true, true),
        ];
        TAGS.iter()
            .enumerate()
            .find_map(|(id, &(tag, dim, array, depth))| {
                let rest = suffix.strip_prefix(tag)?;
                (rest.is_empty() || rest.starts_with(b".") || rest.starts_with(b"_grad."))
                    .then_some(Self {
                        id: id as u8,
                        dim,
                        array,
                        depth,
                    })
            })
    }

    fn coords(self) -> u8 {
        match self.dim {
            Dim::D1 => 1,
            Dim::D2 | Dim::Ms => 2,
            Dim::D3 | Dim::Cube => 3,
        }
    }

    fn size_width(self) -> u8 {
        if self.dim == Dim::Cube {
            2
        } else {
            self.coords()
        }
    }
}

#[derive(Clone, Copy)]
enum Action {
    Sample(bool),
    Gather(bool),
    Read,
    Write,
    Size(u32),
    ArraySize,
    Samples,
    Levels,
    Lod(bool),
}

impl Action {
    fn parse(name: &[u8]) -> Option<(Self, Dimension)> {
        if name == b"air.get_depth_texture_3d" {
            return Some((Self::Size(2), Dimension::parse(b"texture_3d")?));
        }
        const PREFIXES: &[(&[u8], Action)] = &[
            (b"sample_compare_", Action::Sample(true)),
            (b"sample_", Action::Sample(false)),
            (b"gather_compare_", Action::Gather(true)),
            (b"gather_", Action::Gather(false)),
            (b"read_", Action::Read),
            (b"write_", Action::Write),
            (b"get_width_", Action::Size(0)),
            (b"get_height_", Action::Size(1)),
            (b"get_array_size_", Action::ArraySize),
            (b"get_num_samples_", Action::Samples),
            (b"get_num_mip_levels_", Action::Levels),
            (b"calculate_clamped_lod_", Action::Lod(false)),
            (b"calculate_unclamped_lod_", Action::Lod(true)),
        ];
        let name = name.strip_prefix(b"air.")?;
        for &(prefix, action) in PREFIXES {
            if let Some(suffix) = name.strip_prefix(prefix) {
                let dim = Dimension::parse(suffix)?;
                if matches!(action, Self::Samples) && dim.dim != Dim::Ms {
                    return None;
                }
                return Some((action, dim));
            }
        }
        None
    }
}

struct Lower<'a, 'b, L> {
    b: Builder<'a>,
    call: &'b mut Call<'a, L>,
    effects: &'b mut Effects,
    name: &'a [u8],
    dim: Dimension,
}

fn widen<'a>(b: Builder<'a>, value: Def<'a>) -> Def<'a> {
    if value.bits() == 16 {
        b.f2f32(value)
    } else {
        value
    }
}

fn append_layer<'a>(
    b: Builder<'a>,
    coord: Def<'a>,
    layer: Def<'a>,
    floating: bool,
) -> Result<Def<'a>> {
    let count = coord.components();
    if !(1..=3).contains(&count) {
        return Err(BAD_SHAPE);
    }
    let layer = b.u2u32(layer);
    let layer = if floating { b.u2f32(layer) } else { layer };
    let mut lanes = [layer; 4];
    for i in 0..count {
        lanes[i as usize] = b.channel(coord, i);
    }
    Ok(b.vector(&lanes[..=count as usize]))
}

impl<'a, L: Lookup<'a>> Lower<'a, '_, L> {
    fn arg(&mut self, index: u32) -> Result<Def<'a>> {
        let operand = self.call.operand(index).ok_or(MISSING)?;
        self.call.resolve(operand).ok_or(MISSING)
    }

    fn next(&mut self, index: &mut u32) -> Result<Def<'a>> {
        let value = self.arg(*index)?;
        *index += 1;
        Ok(value)
    }

    fn texture(&mut self, msg: &'static CStr) -> Result<u32> {
        self.call.resource(0).and_then(|v| v.texture()).ok_or(msg)
    }

    fn spec(&mut self, slot: u32, op: Op, texel: Texel) -> Texture {
        self.effects.slot = Some(slot);
        self.effects.dimension = self.dim.id;
        Texture {
            dim: self.dim.dim,
            op,
            texel,
            texture: slot,
            sampler: slot,
            array: self.dim.array,
            shadow: false,
            coords: 0,
            component: 0,
        }
    }

    fn signed(&self) -> bool {
        self.name.windows(3).any(|tag| tag == b".s.")
    }

    fn format(&self) -> (u32, u32, Texel) {
        let ty = self.call.inst.texture_result();
        let Some(shape) = analysis::shape(ty.scalar, self.call.int64) else {
            return (ty.components, 32, Texel::Float);
        };
        let texel = if shape.is_float {
            Texel::Float
        } else if self.signed() {
            Texel::Int
        } else {
            Texel::Uint
        };
        (ty.components, shape.bits, texel)
    }

    fn zero(&self, width: u32, bits: u32) -> Result<Output<'a>> {
        if !matches!(width, 1..=5 | 8 | 16) || !matches!(bits, 1 | 8 | 16 | 32 | 64) {
            return Err(BAD_SHAPE);
        }
        Ok(Output::Sample(self.b.imm_zero(width, bits)))
    }

    fn finish(&self, value: Def<'a>, scalar_depth: bool, bits: u32, texel: Texel) -> Output<'a> {
        let b = self.b;
        let value = if scalar_depth {
            b.channel(value, 0)
        } else {
            value
        };
        Output::Sample(match (bits, texel) {
            (16, Texel::Float) => b.f2f16(value),
            (16, Texel::Int) => b.i2i(value, 16),
            (16, Texel::Uint) => b.u2u(value, 16),
            _ => value,
        })
    }

    fn sample(&mut self, gather: bool, compare: bool) -> Result<Output<'a>> {
        let b = self.b;
        let dim = self.dim;
        let tex = self.call.resource(0).and_then(|v| v.texture());
        let sampler = self.call.resource(1).and_then(|v| v.sampler());
        // Depth operations have an extra mode before the coordinates.
        let mut i = if dim.depth { 3 } else { 2 };
        let coord = self.next(&mut i)?;
        let layer = dim.array.then(|| self.next(&mut i)).transpose()?;
        let reference = compare.then(|| self.next(&mut i)).transpose()?;
        let grad = !gather && self.name.windows(6).any(|s| s == b"_grad.");
        let derivatives = if grad {
            Some((self.next(&mut i)?, self.next(&mut i)?))
        } else {
            None
        };
        let mut min_lod = if grad {
            i += 1;
            self.call.arg(i - 1)
        } else {
            None
        };
        // Null textures sample as zero even with an undefined sampler.
        let invalid = if gather {
            c"texture gather with non-argument texture/sampler"
        } else {
            c"texture sample with non-argument texture/sampler (argument buffers)"
        };
        let slot = tex.ok_or(invalid)?;
        let (width, bits, texel) = self.format();
        if slot == NULL {
            return self.zero(width, bits);
        }
        let sampler = sampler.ok_or(invalid)?;
        let offset = if !matches!(dim.dim, Dim::Cube | Dim::Ms) {
            i += 2; // skip clamp flag, then offset
            self.call.arg(i - 1).filter(|v| !v.zero_offset())
        } else {
            None
        };
        let mut bias = None;
        let mut component = 0;
        let op = if gather {
            if !dim.depth {
                component = (self
                    .call
                    .arg(i)
                    .and_then(|v| v.constant_uint())
                    .unwrap_or(0)
                    & 3) as u8;
            }
            Op::Gather
        } else if grad {
            Op::Grad
        } else {
            let explicit = self
                .call
                .arg(i)
                .and_then(|v| v.constant_uint())
                .is_some_and(|v| v != 0);
            bias = self.call.arg(i + 1).filter(|v| !v.zero_float());
            min_lod = self.call.arg(i + 2);
            // Kernels have no derivatives. Bias adds to level zero there.
            if !self.call.fragment || explicit {
                Op::Level
            } else if bias.is_some() {
                Op::Bias
            } else {
                Op::Sample
            }
        };
        let mut spec = self.spec(slot, op, texel);
        spec.sampler = sampler;
        spec.component = component;
        spec.coords = dim.coords() + u8::from(dim.array);
        spec.shadow = compare;
        let mut coord = widen(b, coord);
        if let Some(layer) = layer {
            coord = append_layer(b, coord, layer, true)?;
        }
        // Resolve min LOD before the other sources, but append it last.
        let minimum = if let Some(v) = min_lod.filter(|v| v.is_float() && !v.zero_float()) {
            Some(widen(b, self.call.resolve(v).ok_or(MISSING)?))
        } else {
            None
        };
        let mut sources = [Source(Input::Coord, coord); 6];
        let mut count = 1;
        let mut push = |kind, value| {
            sources[count] = Source(kind, value);
            count += 1;
        };
        if let Some(reference) = reference {
            push(Input::Compare, widen(b, reference));
        }
        if let Some(value) = offset {
            push(Input::Offset, self.call.resolve(value).ok_or(MISSING)?);
        }
        if let Some((dx, dy)) = derivatives {
            self.effects.gradients = true;
            push(Input::Ddx, widen(b, dx));
            push(Input::Ddy, widen(b, dy));
        } else if matches!(op, Op::Level | Op::Bias) {
            let value = if let Some(value) = bias {
                widen(b, self.call.resolve(value).ok_or(MISSING)?)
            } else {
                b.imm_float(0.0)
            };
            push(
                if matches!(op, Op::Level) {
                    Input::Lod
                } else {
                    Input::Bias
                },
                value,
            );
        }
        if let Some(minimum) = minimum {
            push(Input::MinLod, minimum);
        }
        let value = b.texture(
            &spec,
            &sources[..count],
            if compare && !gather { 1 } else { 4 },
        );
        let scalar = dim.depth && !gather && !compare && width == 1;
        Ok(self.finish(value, scalar, bits, texel))
    }

    fn access(&mut self, write: bool) -> Result<Output<'a>> {
        let b = self.b;
        let dim = self.dim;
        let cube = dim.dim == Dim::Cube;
        let ms = !write && dim.dim == Dim::Ms;
        let texture = self.call.resource(0).and_then(|v| v.texture());
        // Simulator reads omit the sampler and integer offset. A depth
        // mode, when supplied, is scalar and precedes a vector coordinate.
        let sampler = !write && self.call.arg(1).is_some_and(|v| v.is_pointer());
        let mut i = if sampler { 2 } else { 1 };
        if !write && dim.depth && self.call.arg(i).is_some_and(|v| !v.is_vector()) {
            i += 1;
        }
        let mut coord = self.next(&mut i)?;
        let mut layer = (dim.array || cube).then(|| self.next(&mut i)).transpose()?;
        let cube_index = (cube && dim.array).then(|| self.next(&mut i)).transpose()?;
        let data = write.then(|| self.next(&mut i)).transpose()?;
        if sampler && !cube && !ms {
            i += 1;
        }
        let has_lod = if write {
            dim.dim != Dim::D1 && i + 1 < self.call.count
        } else {
            i < self.call.count
        };
        let lod = has_lod.then(|| self.arg(i)).transpose()?;
        let slot = if ms {
            texture.filter(|_| lod.is_some()).ok_or(
                c"read of a multisample texture with a non-argument texture or no sample index",
            )?
        } else if write {
            texture.ok_or(c"write_texture on non-texture")?
        } else {
            texture.ok_or(c"read_texture with non-argument texture")?
        };
        if slot == NULL {
            if write {
                return Ok(Output::Store);
            }
            let (width, bits, _) = self.format();
            return self.zero(width, bits);
        }
        if coord.bits() != 32 {
            coord = b.u2u32(coord);
        }
        // A cube face uses 2D-array addressing. A cube array's layer is
        // six times the array index plus the face number.
        if let Some(index) = cube_index {
            layer = Some(b.iadd(
                b.imul_imm(b.u2u32(index), 6),
                b.u2u32(layer.ok_or(MISSING)?),
            ));
        }
        if let Some(layer) = layer {
            coord = append_layer(b, coord, layer, false)?;
        }
        if let Some(data) = data {
            let texel = if self.signed() {
                Texel::Int
            } else if self.name.windows(3).any(|s| s == b".u.") {
                Texel::Uint
            } else {
                Texel::Float
            };
            if coord.components() > 4 || data.components() > 4 {
                return Err(BAD_SHAPE);
            }
            let coord = b.pad_vec4(coord);
            let lod = match lod {
                Some(v) if v.bits() == 32 => v,
                Some(v) => b.u2u32(v),
                None => b.imm_int(0),
            };
            let data = match (data.bits(), texel) {
                (32, _) => data,
                (_, Texel::Float) => b.f2f32(data),
                (_, Texel::Int) => b.i2i32(data),
                (_, Texel::Uint) => b.u2u32(data),
            };
            let spec = self.spec(slot, Op::Fetch, texel);
            b.image_store(&spec, coord, b.pad_vec4(data), lod);
            return Ok(Output::Store);
        }
        let (width, bits, texel) = self.format();
        let mut spec = self.spec(slot, if ms { Op::FetchMs } else { Op::Fetch }, texel);
        if cube {
            spec.dim = Dim::D2;
            spec.array = true;
        }
        spec.coords = dim.size_width() + u8::from(spec.array);
        let lod = lod.map_or_else(|| b.imm_int(0), |v| b.u2u32(v));
        let sources = [
            Source(Input::Coord, coord),
            Source(if ms { Input::Sample } else { Input::Lod }, lod),
        ];
        Ok(self.finish(
            b.texture(&spec, &sources, 4),
            dim.depth && width == 1,
            bits,
            texel,
        ))
    }

    fn size(&mut self, component: u32) -> Result<Output<'a>> {
        let b = self.b;
        let texture = self.call.resource(0).and_then(|v| v.texture());
        let lod = (self.call.count > 1).then(|| self.arg(1)).transpose()?;
        let slot = texture.ok_or(c"texture query on non-argument texture")?;
        if slot == NULL {
            return Ok(Output::Value(b.imm_int(0)));
        }
        let spec = self.spec(slot, Op::Size, Texel::Int);
        let width = u32::from(self.dim.size_width()) + u32::from(spec.array);
        let lod = lod.map_or_else(|| b.imm_int(0), |v| b.i2i32(v));
        let value = b.texture(&spec, &[Source(Input::Lod, lod)], width);
        if width == 1 {
            Ok(Output::Value(value))
        } else if component < width {
            Ok(Output::Value(b.channel(value, component)))
        } else {
            Err(BAD_SHAPE)
        }
    }

    fn lower(&mut self, action: Action) -> Result<Output<'a>> {
        let b = self.b;
        match action {
            Action::Sample(compare) => self.sample(false, compare),
            Action::Gather(compare) => self.sample(true, compare),
            Action::Read => self.access(false),
            Action::Write => self.access(true),
            Action::Size(component) => self.size(component),
            Action::ArraySize => self.size(self.dim.size_width().into()),
            Action::Samples => {
                let slot = self.texture(c"get_num_samples on non-argument texture")?;
                self.effects.slot = Some(slot);
                self.effects.dimension = self.dim.id;
                // V3D's one multisample mode has four samples.
                Ok(Output::Value(b.imm_int(if slot == NULL { 0 } else { 4 })))
            }
            Action::Levels => {
                let slot = self.texture(c"get_num_mip_levels on non-texture")?;
                if slot == NULL {
                    return Ok(Output::Value(b.imm_int(0)));
                }
                let spec = self.spec(slot, Op::Levels, Texel::Int);
                Ok(Output::Value(b.texture(&spec, &[], 1)))
            }
            Action::Lod(unclamped) => {
                let error = c"%s without a texture and a sampler";
                let slot = self.texture(error);
                let sampler = self
                    .call
                    .resource(1)
                    .and_then(|v| v.sampler())
                    .ok_or(error)?;
                let slot = slot?;
                if slot == NULL {
                    return Ok(Output::Value(b.imm_float(0.0)));
                }
                let mut spec = self.spec(slot, Op::Lod, Texel::Float);
                spec.sampler = sampler;
                spec.coords = self.dim.coords();
                let coord = self.arg(2)?;
                let value = b.texture(&spec, &[Source(Input::Coord, coord)], 2);
                Ok(Output::Value(b.channel(value, u32::from(unclamped))))
            }
        }
    }
}

// None leaves unrelated calls to emit_call's other intrinsic families.
pub(crate) fn emit<'a>(
    b: Builder<'a>,
    call: &mut Call<'a, impl Lookup<'a>>,
    effects: &mut Effects,
) -> Option<Result<Output<'a>>> {
    let name = call.inst.callee_name();
    match name {
        b"air.get_num_samples.i32" if call.fragment => {
            // The V3D back end supplies the pass's sample count at compile time.
            Some(Ok(Output::Value(b.raster_samples())))
        }
        b"air.get_read_sampler" => Some(Ok(Output::Sampler)),
        _ if name.starts_with(b"air.get_null_texture_")
            || name.starts_with(b"air.get_null_depth_") =>
        {
            Some(Ok(Output::Texture))
        }
        _ if name.starts_with(b"air.is_null_texture_")
            || name.starts_with(b"air.is_null_depth_") =>
        {
            let value = match call.resource(0) {
                Some(Resource {
                    kind: 8,
                    nonnull: Some(nn),
                    ..
                }) => b.inot(nn),
                Some(Resource { kind: 8, slot, .. }) if slot != NULL => b.imm_false(),
                _ => b.imm_true(),
            };
            Some(Ok(Output::Value(value.def())))
        }
        _ => {
            let (action, dim) = Action::parse(name)?;
            Some(
                Lower {
                    b,
                    call,
                    effects,
                    name,
                    dim,
                }
                .lower(action),
            )
        }
    }
}
