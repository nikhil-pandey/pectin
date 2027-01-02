//! Independent texture dispatch from graphics/compiler/air2nir.c at b989af5,
//! including the vector width guards and the simulator's shorter read form.
use super::{Binding, Builder, Context, Def, NULL, Output, SAMPLER, TEXTURE, Texel, Value};
use crate::llvm::ir::texture_shape;
use crate::nir::{
    reflection::image_store,
    texture::{Dim, Input, Op, Source, Texture},
};
use std::vec;

type Result<T> = core::result::Result<T, &'static [u8]>;
const BAD_SHAPE: &[u8] = b"unsupported texture vector shape";

#[derive(Clone, Copy)]
struct Dimension {
    id: u8,
    dim: Dim,
    array: bool,
    depth: bool,
    base: u8,
}

impl Dimension {
    fn parse(suffix: &[u8]) -> Option<Self> {
        // Only a dot, end of name or "_grad." can follow the dimension.
        let tag = if let Some(dot) = suffix.iter().position(|&c| c == b'.') {
            let tag = &suffix[..dot];
            tag.strip_suffix(b"_grad").unwrap_or(tag)
        } else {
            suffix
        };
        use Dim::*;
        // AIR texture IDs are checked in air_entry_abi.c against air2nir.h.
        let (id, dim, array, depth, base) = match tag {
            b"texture_2d" => (0, D2, false, false, 2),
            b"texture_1d" => (1, D1, false, false, 1),
            b"texture_1d_array" => (2, D1, true, false, 1),
            b"texture_cube" => (3, Cube, false, false, 3),
            b"texture_2d_array" => (4, D2, true, false, 2),
            b"texture_3d" => (5, D3, false, false, 3),
            b"texture_cube_array" => (6, Cube, true, false, 3),
            b"depth_2d" => (7, D2, false, true, 2),
            b"depth_2d_array" => (8, D2, true, true, 2),
            b"depth_cube" => (9, Cube, false, true, 3),
            b"texture_2d_ms" => (10, Ms, false, false, 2),
            b"depth_2d_ms" => (11, Ms, false, true, 2),
            b"depth_cube_array" => (12, Cube, true, true, 3),
            _ => return None,
        };
        Some(Self {
            id,
            dim,
            array,
            depth,
            base,
        })
    }

    fn size_components(self) -> u32 {
        if self.dim == Dim::Cube {
            2
        } else {
            u32::from(self.base)
        }
    }

    fn texture(self, slot: u32, op: Op, texel: Texel) -> Texture {
        Texture {
            dim: self.dim,
            op,
            texel,
            texture: slot,
            sampler: slot,
            array: self.array,
            shadow: false,
            coords: 0,
            component: 0,
        }
    }
}

fn contains(name: &[u8], part: &[u8]) -> bool {
    name.windows(part.len()).any(|s| s == part)
}

fn dest_type(name: &[u8], float: bool) -> Texel {
    if float {
        Texel::Float
    } else if contains(name, b".s.") {
        Texel::Int
    } else {
        Texel::Uint
    }
}

fn null_texel(b: Builder<'_>, n: u32, bits: u32) -> Result<Def<'_>> {
    if !matches!(n, 1..=5 | 8 | 16) || !matches!(bits, 1 | 8 | 16 | 32 | 64) {
        return Err(BAD_SHAPE);
    }
    Ok(b.imm_zero(n, bits))
}

fn layer<'a>(b: Builder<'a>, coord: Def<'a>, layer: Def<'a>, float: bool) -> Result<Def<'a>> {
    if coord.components() >= 4 {
        return Err(BAD_SHAPE);
    }
    let mut layer = b.u2u32(layer);
    if float {
        layer = b.u2f32(layer)
    }
    let mut components = [layer; 4];
    for i in 0..coord.components() {
        components[i as usize] = b.channel(coord, i);
    }
    Ok(b.vector(&components[..=coord.components() as usize]))
}

fn widen<'a>(b: Builder<'a>, v: Def<'a>) -> Def<'a> {
    if v.bits() == 16 { b.f2f32(v) } else { v }
}

fn narrow<'a>(b: Builder<'a>, v: Def<'a>, bits: u32, ty: Texel) -> Def<'a> {
    if bits != 16 {
        return v;
    }
    match ty {
        Texel::Float => b.f2f16(v),
        Texel::Int => b.i2i(v, 16),
        Texel::Uint => b.u2u(v, 16),
    }
}

fn zero_offset(value: Value<'_>) -> bool {
    value.aggregate_zero() || value.constant_uint() == Some(0)
}

impl<'a> Context<'a> {
    fn resource(&self) -> Binding<'a> {
        if self.tex.kind == NULL {
            Binding {
                kind: TEXTURE,
                slot: u32::MAX,
                ..self.tex
            }
        } else {
            self.tex
        }
    }

    fn sampler_arg(&self, tex: Binding<'a>) -> Binding<'a> {
        let mut operands = self.inst.operands();
        if operands.next() == operands.next() {
            tex
        } else {
            self.sampler
        }
    }

    fn record(&mut self, slot: u32, dimension: Dimension) {
        if let Some(entry) = self.dimensions.get_mut(slot as usize) {
            *entry = dimension.id;
        }
    }

    fn sample(&mut self, dim: Dimension, compare: bool, gather: bool) -> Result<Def<'a>> {
        let name = self.inst.callee_name();
        let b = self.b;
        let tex = self.resource();
        let sampler = self.sampler_arg(tex);
        // A depth sample has an extra mode operand before the coordinate.
        let mut ops = self
            .inst
            .operands()
            .take(self.inst.argument_count() as usize)
            .skip(if dim.depth { 3 } else { 2 });
        let mut coord = self.plain(ops.next().unwrap());
        let array = dim.array.then(|| self.plain(ops.next().unwrap()));
        let comparison = compare.then(|| self.plain(ops.next().unwrap()));
        let grad = !gather && contains(name, b"_grad.");
        let gradients = grad.then(|| {
            let dx = self.plain(ops.next().unwrap());
            let dy = self.plain(ops.next().unwrap());
            (dx, dy, ops.next())
        });
        if tex.kind != TEXTURE || (tex.slot != u32::MAX && sampler.kind != SAMPLER) {
            return Err(if gather {
                b"texture gather with non-argument texture/sampler"
            } else {
                b"texture sample with non-argument texture/sampler (argument buffers)"
            });
        }
        let (width, bits, float) = texture_shape(self.inst.value());
        if tex.slot == u32::MAX {
            return null_texel(b, width, bits);
        }
        let offset = if !matches!(dim.dim, Dim::Cube | Dim::Ms) {
            ops.next(); // Unnormalized/clamp flag.
            ops.next().filter(|&v| !zero_offset(v))
        } else {
            None
        };
        let mut component = 0;
        let mut explicit = false;
        let mut bias = None;
        let mut min_lod = None;
        if gather {
            if !dim.depth {
                component = (ops.next().and_then(Value::constant_uint).unwrap_or(0) & 3) as u8;
            }
        } else if let Some((_, _, min)) = gradients {
            min_lod = min;
        } else {
            explicit = ops
                .next()
                .and_then(Value::constant_uint)
                .is_some_and(|n| n != 0);
            bias = ops.next().filter(|v| v.constant_float() != Some(0.0));
            min_lod = ops.next();
        }
        self.record(tex.slot, dim);
        coord = widen(b, coord);
        if let Some(index) = array {
            coord = layer(b, coord, index, true)?
        }
        let op = if gather {
            Op::Gather
        } else if grad {
            Op::Grad
        } else if !self.fragment || explicit {
            Op::Level
        } else if bias.is_some() {
            Op::Bias
        } else {
            Op::Sample
        };
        // Resolve the clamp first but put its source in the last slot.
        let clamp = min_lod
            .filter(|v| v.is_float() && v.constant_float() != Some(0.0))
            .map(|v| widen(b, self.plain(v)));
        let ty = dest_type(name, float);
        let mut spec = dim.texture(tex.slot, op, ty);
        spec.sampler = sampler.slot;
        spec.shadow = compare;
        spec.coords = dim.base + u8::from(dim.array);
        spec.component = component;
        let mut sources = vec![Source(Input::Coord, coord)];
        if let Some(cmp) = comparison {
            sources.push(Source(Input::Compare, widen(b, cmp)))
        }
        if let Some(offset) = offset {
            sources.push(Source(Input::Offset, self.plain(offset)))
        }
        if let Some((dx, dy, _)) = gradients {
            self.gradients = true;
            sources.push(Source(Input::Ddx, widen(b, dx)));
            sources.push(Source(Input::Ddy, widen(b, dy)));
        } else if matches!(op, Op::Level) {
            let level = bias.map_or_else(|| b.imm_float(0.0), |v| self.plain(v));
            sources.push(Source(Input::Lod, widen(b, level)));
        } else if matches!(op, Op::Bias) {
            sources.push(Source(Input::Bias, widen(b, self.plain(bias.unwrap()))));
        }
        if let Some(clamp) = clamp {
            sources.push(Source(Input::MinLod, clamp))
        }
        let mut result = b.texture(&spec, &sources, if compare && !gather { 1 } else { 4 });
        if !gather && dim.depth && !compare && width == 1 {
            result = b.channel(result, 0);
        }
        Ok(narrow(b, result, bits, ty))
    }

    fn read(&mut self, dim: Dimension) -> Result<Def<'a>> {
        let b = self.b;
        let inst = self.inst;
        let tex = self.resource();
        let cube = dim.dim == Dim::Cube;
        let count = inst.argument_count() as usize;
        let mut ops = inst.operands().take(count).skip(1).peekable();
        // Simulator calls omit the read sampler and the offset.
        let sampler = ops.peek().is_some_and(|v| v.is_pointer());
        if sampler {
            ops.next();
        }
        if dim.depth && ops.peek().is_some_and(|v| !v.is_vector()) {
            ops.next();
        }
        let mut coord = self.plain(ops.next().unwrap());
        let (width, bits, float) = texture_shape(inst.value());
        let ty = dest_type(inst.callee_name(), float);
        let mut spec = dim.texture(tex.slot, Op::Fetch, ty);
        let tail = if dim.dim == Dim::Ms {
            let sample = ops.next().map(|v| self.plain(v));
            if tex.kind != TEXTURE || sample.is_none() {
                return Err(
                    b"read of a multisample texture with a non-argument texture or no sample index",
                );
            }
            if tex.slot == u32::MAX {
                return null_texel(b, width, bits);
            }
            self.record(tex.slot, dim);
            if coord.bits() != 32 {
                coord = b.u2u32(coord)
            }
            spec.op = Op::FetchMs;
            spec.coords = 2;
            Source(Input::Sample, b.u2u32(sample.unwrap()))
        } else {
            let mut index = (dim.array || cube).then(|| self.plain(ops.next().unwrap()));
            let cube_index = (dim.array && cube).then(|| self.plain(ops.next().unwrap()));
            if sampler && !cube {
                ops.next();
            }
            let lod = ops.next().map(|v| self.plain(v));
            if tex.kind != TEXTURE {
                return Err(b"read_texture with non-argument texture");
            }
            if tex.slot == u32::MAX {
                return null_texel(b, width, bits);
            }
            if coord.bits() != 32 {
                coord = b.u2u32(coord)
            }
            // A cube array's index selects six consecutive 2D faces.
            if let Some(cube_index) = cube_index {
                index = Some(b.iadd(b.imul_imm(b.u2u32(cube_index), 6), b.u2u32(index.unwrap())));
            }
            if let Some(index) = index {
                coord = layer(b, coord, index, false)?
            }
            self.record(tex.slot, dim);
            if cube {
                spec.dim = Dim::D2
            }
            spec.array = dim.array || cube;
            spec.coords = if cube {
                3
            } else {
                dim.base + u8::from(dim.array)
            };
            Source(Input::Lod, lod.map_or_else(|| b.imm_int(0), |v| b.u2u32(v)))
        };
        let mut result = b.texture(&spec, &[Source(Input::Coord, coord), tail], 4);
        if dim.depth && width == 1 {
            result = b.channel(result, 0)
        }
        Ok(narrow(b, result, bits, ty))
    }

    fn write(&mut self, dim: Dimension) -> Result<Output<'a>> {
        let b = self.b;
        let tex = self.resource();
        let cube = dim.dim == Dim::Cube;
        let mut ops = self
            .inst
            .operands()
            .take(self.inst.argument_count() as usize)
            .skip(1);
        let mut coord = self.plain(ops.next().unwrap());
        let mut index = (dim.array || cube).then(|| self.plain(ops.next().unwrap()));
        let cube_index = (dim.array && cube).then(|| self.plain(ops.next().unwrap()));
        let mut value = self.plain(ops.next().unwrap());
        let lod = if dim.dim != Dim::D1 {
            let level = ops.next();
            if ops.next().is_some() {
                level.map(|v| self.plain(v))
            } else {
                None
            }
        } else {
            None
        };
        if tex.kind != TEXTURE {
            return Err(b"write_texture on non-texture");
        }
        if tex.slot == u32::MAX {
            return Ok(Output::Store);
        }
        if coord.bits() != 32 {
            coord = b.u2u32(coord)
        }
        if let Some(cube_index) = cube_index {
            index = Some(b.iadd(b.imul_imm(b.u2u32(cube_index), 6), b.u2u32(index.unwrap())));
        }
        if let Some(index) = index {
            coord = layer(b, coord, index, false)?
        }
        if coord.components() > 4 || value.components() > 4 {
            return Err(BAD_SHAPE);
        }
        self.record(tex.slot, dim);
        let coord = b.pad_vec4(coord);
        let lod = lod.map_or_else(
            || b.imm_int(0),
            |v| if v.bits() == 32 { v } else { b.u2u32(v) },
        );
        let name = self.inst.callee_name();
        let (kind, format) = if contains(name, b".s.") {
            (Texel::Int, 20)
        } else if contains(name, b".u.") {
            (Texel::Uint, 16)
        } else {
            (Texel::Float, 24)
        };
        if value.bits() != 32 {
            value = match kind {
                Texel::Float => b.f2f32(value),
                Texel::Int => b.i2i32(value),
                Texel::Uint => b.u2u32(value),
            };
        }
        let pixel = b.pad_vec4(value);
        let src = [b.imm_int(tex.slot as i32), coord, b.imm_int(0), pixel, lod];
        image_store(b, src, tex.slot, dim.dim as u32, dim.array, format, kind);
        Ok(Output::Store)
    }

    fn size(&mut self, dim: Dimension, component: u32) -> Result<Def<'a>> {
        let b = self.b;
        let tex = self.resource();
        let lod = (self.inst.argument_count() > 1)
            .then(|| self.plain(self.inst.operands().nth(1).unwrap()));
        if tex.kind != TEXTURE {
            return Err(b"texture query on non-argument texture");
        }
        if tex.slot == u32::MAX {
            return Ok(b.imm_int(0));
        }
        self.record(tex.slot, dim);
        let n = dim.size_components() + u32::from(dim.array);
        let spec = dim.texture(tex.slot, Op::Size, Texel::Int);
        let lod = lod.map_or_else(|| b.imm_int(0), |v| b.i2i32(v));
        let size = b.texture(&spec, &[Source(Input::Lod, lod)], n);
        if n > 1 && component >= n {
            return Err(BAD_SHAPE);
        }
        Ok(if n > 1 {
            b.channel(size, component)
        } else {
            size
        })
    }

    fn samples(&mut self, dim: Dimension) -> Result<Output<'a>> {
        let tex = self.resource();
        if tex.kind != TEXTURE {
            return Err(b"get_num_samples on non-argument texture");
        }
        self.record(tex.slot, dim);
        Ok(Output::Value(self.b.imm_int(if tex.slot == u32::MAX {
            0
        } else {
            4
        })))
    }

    fn levels(&mut self, dim: Dimension) -> Result<Output<'a>> {
        let tex = self.resource();
        if tex.kind != TEXTURE {
            return Err(b"get_num_mip_levels on non-texture");
        }
        if tex.slot == u32::MAX {
            return Ok(Output::Value(self.b.imm_int(0)));
        }
        self.record(tex.slot, dim);
        let spec = dim.texture(tex.slot, Op::Levels, Texel::Int);
        Ok(Output::Value(self.b.texture(&spec, &[], 1)))
    }

    fn lod(&mut self, dim: Dimension, unclamped: bool) -> Result<Output<'a>> {
        let b = self.b;
        let tex = self.resource();
        let sampler = self.sampler_arg(tex);
        if tex.kind != TEXTURE || sampler.kind != SAMPLER {
            return Err(b"%s without a texture and a sampler");
        }
        if tex.slot == u32::MAX {
            return Ok(Output::Value(b.imm_float(0.0)));
        }
        self.record(tex.slot, dim);
        let mut spec = dim.texture(tex.slot, Op::Lod, Texel::Float);
        spec.sampler = sampler.slot;
        spec.coords = dim.base;
        let coord = self.plain(self.inst.operands().nth(2).unwrap());
        let value = b.texture(&spec, &[Source(Input::Coord, coord)], 2);
        Ok(Output::Value(b.channel(value, u32::from(unclamped))))
    }

    pub(super) fn reference(&mut self) -> Option<Result<Output<'a>>> {
        let b = self.b;
        let name = self.inst.callee_name();
        let dimension = |prefix: &[u8]| Dimension::parse(name.strip_prefix(prefix)?);
        let result = if let Some(suffix) = name
            .strip_prefix(b"air.sample_")
            .or_else(|| name.strip_prefix(b"air.gather_"))
        {
            let compare = suffix.starts_with(b"compare_");
            let dim = Dimension::parse(suffix.strip_prefix(b"compare_").unwrap_or(suffix))?;
            self.sample(dim, compare, name.starts_with(b"air.gather_"))
                .map(Output::Sample)
        } else if let Some(dim) = dimension(b"air.read_") {
            self.read(dim).map(Output::Sample)
        } else if let Some(dim) = dimension(b"air.write_") {
            self.write(dim)
        } else if let Some(dim) = dimension(b"air.get_width_") {
            self.size(dim, 0).map(Output::Value)
        } else if let Some(dim) = dimension(b"air.get_height_") {
            self.size(dim, 1).map(Output::Value)
        } else if name == b"air.get_depth_texture_3d" {
            self.size(Dimension::parse(b"texture_3d")?, 2)
                .map(Output::Value)
        } else if let Some(dim) = dimension(b"air.get_array_size_") {
            self.size(dim, dim.size_components()).map(Output::Value)
        } else if let Some(dim) = dimension(b"air.get_num_samples_").filter(|d| d.dim == Dim::Ms) {
            self.samples(dim)
        } else if name == b"air.get_num_samples.i32" && self.fragment {
            Ok(Output::Value(b.raster_samples()))
        } else if let Some(dim) = dimension(b"air.get_num_mip_levels_") {
            self.levels(dim)
        } else if let Some(dim) = dimension(b"air.calculate_unclamped_lod_") {
            self.lod(dim, true)
        } else if let Some(dim) = dimension(b"air.calculate_clamped_lod_") {
            self.lod(dim, false)
        } else if name == b"air.get_read_sampler" {
            Ok(Output::Sampler)
        } else if name.starts_with(b"air.get_null_texture_")
            || name.starts_with(b"air.get_null_depth_")
        {
            Ok(Output::Texture)
        } else if name.starts_with(b"air.is_null_texture_")
            || name.starts_with(b"air.is_null_depth_")
        {
            let tex = self.tex;
            let result = if tex.kind == TEXTURE
                && let Some(nn) = tex.nonnull
            {
                b.bit_not(nn)
            } else if tex.kind != TEXTURE || tex.slot == u32::MAX {
                b.imm_true().def()
            } else {
                b.imm_false().def()
            };
            Ok(Output::Value(result))
        } else {
            return None;
        };
        Some(result)
    }
}
