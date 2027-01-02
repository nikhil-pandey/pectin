//! Imageblock lowering from graphics/compiler/air2nir.c at c85ca96.
use super::{Builder, Def, Texel, image_store, result_bits, undef};
use crate::air2nir::imageblock::{self, Effects, Layout, Output, Status};
use crate::llvm::{
    Value,
    ir::{Instruction, wide_shape},
};
use crate::nir::{
    fixture::Shader,
    texture::{Call, Dim, Input, Lookup, Op, Operand, Source, Texture},
};
use core::marker::PhantomData;
use core::ptr::null_mut;
use std::vec::Vec;

const SHARED: u32 = 4;
const NULL: u32 = 7;
const TEXTURE: u32 = 8;

struct Context<'a> {
    b: Builder<'a>,
    inst: Instruction<'a>,
    operands: Vec<usize>,
    tex: u32,
    slice: u32,
    offset: Def<'a>,
}

impl<'a> Lookup<'a> for Context<'a> {
    fn definition(&mut self, value: Value<'a>, _keep_undef: bool) -> Option<Def<'a>> {
        self.operands.push(value.identity());
        Some(undef(self.b, value))
    }

    fn binding(&mut self, value: Value<'a>) -> Operand<'a> {
        self.operands.push(value.identity());
        if value == self.inst.operands().next().unwrap() {
            Operand {
                def: Def(null_mut(), PhantomData),
                kind: self.tex,
                slot: 3,
            }
        } else {
            Operand {
                def: self.offset,
                kind: self.slice,
                slot: 0,
            }
        }
    }
}

#[derive(PartialEq)]
struct Graph {
    operands: Vec<usize>,
    status: u32,
    detail: u32,
    min_w: u32,
    min_h: u32,
    dimensions: [u8; 16],
    bytes: Vec<u8>,
}

fn graph(inst: Instruction<'_>, mode: u32, reference: bool) -> Graph {
    let mut shader = Shader::simple(c"imageblock", false, mode == 8);
    let b = shader.builder();
    let members = if mode == 3 { 0 } else { 2 };
    let layout = Layout {
        size: (mode != 3).then(|| b.undef(2, 32)),
        base: (mode != 3).then(|| b.imm_int(12)),
        offsets: &[0, 8][..members],
        targets: &[0, 7][..members],
        pixel_bytes: if mode == 1 { 0 } else { 16 },
        texture_mask: if mode == 2 { 0xff00 } else { 0 },
    };
    let mut context = Context {
        b,
        inst,
        operands: Vec::new(),
        tex: match mode {
            4 => NULL,
            5 => 3,
            _ => TEXTURE,
        },
        slice: if mode == 6 { NULL } else { SHARED },
        offset: if mode == 7 {
            layout.base.unwrap()
        } else {
            b.undef(1, 32)
        },
    };
    let mut effects = Effects::default();
    let result = if reference {
        context.reference(&layout, &mut effects)
    } else {
        let mut call = Call {
            lookup: context,
            inst,
            count: inst.argument_count(),
            int64: true,
            fragment: false,
        };
        let result = imageblock::emit(b, &mut call, layout, &mut effects);
        context = call.lookup;
        result
    };
    let status = match result {
        Ok(Output::Value(v)) => {
            b.bit_not(v);
            1
        }
        Ok(Output::Shared(offset)) => {
            b.bit_not(offset);
            2
        }
        Ok(Output::Null) => 3,
        Ok(Output::Store) => 4,
        Err(status) => status as u32,
    };
    let mut dimensions = [0xff; 16];
    if let Some(slot) = effects.slot.filter(|&slot| slot < 16) {
        dimensions[slot as usize] = 0;
    }
    Graph {
        operands: context.operands,
        status,
        detail: effects.detail,
        min_w: effects.min_w,
        min_h: effects.min_h,
        dimensions,
        bytes: shader
            .serialize(None)
            .expect("serialize imageblock")
            .to_vec(),
    }
}

pub(crate) fn compare(inst: Instruction<'_>) -> usize {
    let name = inst.callee_name();
    if !name.starts_with(b"air.") || !name.windows(10).any(|w| w == b"imageblock") {
        return 0;
    }
    for mode in 0..9 {
        assert!(
            graph(inst, mode, true) == graph(inst, mode, false),
            "imageblock mismatch in mode {mode}, {}",
            inst.text()
        );
    }
    9
}

// The two scanf forms accepted by the original pixel type check are
// v%u%c%u and %c%u. Neither requires the bit count to end the string.
fn decimal(text: &[u8]) -> Option<(u32, &[u8])> {
    let mut rest = text;
    while rest
        .first()
        .is_some_and(|c| c.is_ascii_whitespace() || *c == 11)
    {
        rest = &rest[1..];
    }
    let negative = rest.starts_with(b"-");
    if negative || rest.starts_with(b"+") {
        rest = &rest[1..];
    }
    let mut value = 0u32;
    let mut digits = 0;
    while let [digit @ b'0'..=b'9', tail @ ..] = rest {
        value = value.wrapping_mul(10).wrapping_add(u32::from(digit - b'0'));
        digits += 1;
        rest = tail;
    }
    (digits != 0).then_some((
        if negative {
            value.wrapping_neg()
        } else {
            value
        },
        rest,
    ))
}

fn pixel_format(name: &[u8]) -> Option<u32> {
    let suffix = name.rsplit(|&b| b == b'.').next()?;
    let (count, scalar) = if let Some(vector) = suffix.strip_prefix(b"v") {
        decimal(vector)?
    } else {
        (1, suffix)
    };
    if !(1..=4).contains(&count) {
        return None;
    }
    let (&kind, width) = scalar.split_first()?;
    let (bits, _) = decimal(width)?;
    // R, RG, RGB, RGBA in pipe_format order, checked in air_math_abi.c.
    let formats = match (kind, bits) {
        (b'i', 16) => [45, 46, 47, 48],
        (b'i', 32) => [13, 14, 15, 16],
        (b'f', 16) => [53, 54, 55, 56],
        (b'f', 32) => [21, 22, 23, 24],
        _ => return None,
    };
    Some(formats[count as usize - 1])
}

impl<'a> Context<'a> {
    fn arg(&mut self, index: usize) -> Def<'a> {
        let value = self.inst.operands().nth(index).unwrap();
        self.definition(value, false).unwrap()
    }

    fn tile(
        &mut self,
        layout: &Layout<'a, '_>,
        effects: &mut Effects,
        load: bool,
    ) -> Result<Output<'a>, Status> {
        let b = self.b;
        let start = usize::from(!load);
        if self.inst.argument_count() as usize != start + 4 || layout.offsets.is_empty() {
            return Err(if layout.offsets.is_empty() {
                Status::NoArgument
            } else {
                Status::Operands
            });
        }
        let arg = |i| self.inst.operands().nth(start + i).unwrap().constant_uint();
        let offset = arg(0).ok_or(Status::Variable)? as u32;
        if arg(2) != Some(0) || arg(3) != Some(0) {
            return Err(Status::Variable);
        }
        let Some(member) = layout.offsets.iter().position(|&off| off == offset) else {
            effects.detail = offset;
            return Err(Status::Member);
        };
        let slot = 15 - layout.targets[member];
        if layout.texture_mask & (1 << slot) != 0 {
            effects.detail = layout.targets[member];
            return Err(Status::Conflict);
        }
        let mut coord = self.arg(start + 1);
        let pixel = (!load).then(|| self.arg(0));
        if coord.components() != 2 {
            return Err(Status::Coord);
        }
        if coord.bits() != 32 {
            coord = b.u2u32(coord);
        }
        let size = layout.size.unwrap();
        let origin = b.imul(b.trim_vector(b.workgroup_id(), 2), size);
        let pos = b.iadd(origin, coord);
        let inside = b.iand(
            b.ult(b.channel(coord, 0), b.channel(size, 0)),
            b.ult(b.channel(coord, 1), b.channel(size, 1)),
        );
        effects.slot = Some(slot);
        if load {
            let (_, width, bits, floating) = wide_shape(self.inst.value());
            if !floating {
                return Err(Status::Integer);
            }
            let spec = Texture {
                dim: Dim::D2,
                op: Op::Fetch,
                texel: Texel::Float,
                texture: slot,
                sampler: slot,
                array: false,
                shadow: false,
                coords: 2,
                component: 0,
            };
            let sources = [Source(Input::Coord, pos), Source(Input::Lod, b.imm_int(0))];
            let tex = b.texture(&spec, &sources, 4);
            let mut out = b.bcsel(inside, tex, b.imm_zero(4, 32));
            if width < 4 {
                out = b.trim_vector(out, width);
            }
            if bits == 16 {
                out = b.f2f16(out);
            }
            return Ok(Output::Value(out));
        }
        let mut pixel = pixel.unwrap();
        if pixel.components() > 4 || !matches!(pixel.bits(), 16 | 32 | 64) {
            return Err(Status::Operands);
        }
        if pixel.bits() != 32 {
            pixel = b.f2f32(pixel);
        }
        b.if_then(inside, || {
            let src = [
                b.imm_int(slot as i32),
                b.pad_vec4(pos),
                b.imm_int(0),
                b.pad_vec4(pixel),
                b.imm_int(0),
            ];
            image_store(b, src, slot, Dim::D2 as u32, false, 24, Texel::Float);
        });
        Ok(Output::Store)
    }

    fn data(
        &mut self,
        layout: &Layout<'a, '_>,
        effects: &mut Effects,
    ) -> Result<Output<'a>, Status> {
        let b = self.b;
        if layout.pixel_bytes == 0 {
            return Ok(Output::Null);
        }
        let nargs = self.inst.argument_count();
        if nargs == 0 {
            return Err(Status::Coord);
        }
        let coord = self.arg(0);
        if coord.components() != 2 {
            return Err(Status::Coord);
        }
        for i in 1..nargs {
            if self
                .inst
                .operands()
                .nth(i as usize)
                .unwrap()
                .constant_uint()
                != Some(0)
            {
                effects.detail = i;
                return Err(Status::Sample);
            }
        }
        if self.inst.operands().next().unwrap().null_constant() {
            return Ok(Output::Shared(layout.base.unwrap_or_else(|| b.imm_int(0))));
        }
        let x = b.channel(coord, 0);
        let y = b.channel(coord, 1);
        let width = b.channel(layout.size.unwrap_or_else(|| b.workgroup_size()), 0);
        let index = b.iadd(b.imul(b.u2u32(y), width), b.u2u32(x));
        let offset = b.imul_imm(index, i64::from(layout.pixel_bytes));
        Ok(Output::Shared(if let Some(base) = layout.base {
            b.iadd(offset, base)
        } else {
            offset
        }))
    }

    fn flush(
        &mut self,
        layout: &Layout<'a, '_>,
        effects: &mut Effects,
    ) -> Result<Output<'a>, Status> {
        if layout.pixel_bytes == 0 {
            return Ok(Output::Store);
        }
        if self.inst.argument_count() < 7 {
            return Err(Status::Arity);
        }
        let format = pixel_format(self.inst.callee_name()).ok_or(Status::Pixel)?;
        let b = self.b;
        let mut ops = self.inst.operands();
        let mut tex = self.binding(ops.next().unwrap());
        if tex.kind == NULL {
            tex.kind = TEXTURE;
            tex.slot = u32::MAX;
        }
        let slice = self.binding(ops.next().unwrap());
        let mut origin = self.arg(3);
        let size_value = ops.nth(2).unwrap();
        let mut size = if size_value.undef_or_poison() {
            layout
                .size
                .unwrap_or_else(|| b.trim_vector(b.workgroup_size(), 2))
        } else {
            let size = self.arg(4);
            if size_value.constant() {
                let lane = |i| {
                    size_value
                        .constant_element(i)
                        .and_then(Value::constant_uint)
                        .unwrap_or(0) as u32
                };
                effects.min_w = lane(0);
                effects.min_h = lane(1);
            }
            size
        };
        let mut dst = self.arg(5);
        let lod = b.u2u32(self.arg(6));
        if tex.kind != TEXTURE {
            return Err(Status::Texture);
        }
        if tex.slot == u32::MAX {
            return Ok(Output::Store);
        }
        if slice.kind != SHARED {
            return Err(Status::Slice);
        }
        if origin.components() < 2
            || size.components() < 2
            || dst.components() < 2
            || lod.components() != 1
        {
            return Err(Status::Operands);
        }
        origin = b.u2u32(origin);
        size = b.u2u32(size);
        dst = b.u2u32(dst);
        let member = match layout.base {
            Some(base) if slice.def.same(base) => b.imm_int(0),
            Some(base) => b.isub(slice.def, base),
            None => slice.def,
        };
        let dst_size = b.vec4(
            b.channel(dst, 0),
            b.channel(dst, 1),
            b.channel(size, 0),
            b.channel(size, 1),
        );
        let origin = b.vec4(
            b.channel(origin, 0),
            b.channel(origin, 1),
            b.imm_int(0),
            b.imm_int(0),
        );
        // The deferred slice flush uses a SUBPASS store to carry the format.
        let src = [b.imm_int(tex.slot as i32), dst_size, member, origin, lod];
        image_store(b, src, tex.slot, 9, false, format, Texel::Uint);
        Ok(Output::Store)
    }

    fn reference(
        &mut self,
        layout: &Layout<'a, '_>,
        effects: &mut Effects,
    ) -> Result<Output<'a>, Status> {
        let name = self.inst.callee_name();
        if name.starts_with(b"air.load.implicit_imageblock.")
            || name.starts_with(b"air.store.implicit_imageblock.")
        {
            self.tile(layout, effects, name.starts_with(b"air.load."))
        } else if matches!(
            name,
            b"air.get_imageblock_width" | b"air.get_imageblock_height"
        ) {
            let index = u32::from(name.ends_with(b"height"));
            let dim = self.b.channel(
                layout.size.unwrap_or_else(|| self.b.workgroup_size()),
                index,
            );
            Ok(Output::Value(
                self.b.u2u(dim, result_bits(self.inst.value())),
            ))
        } else if name == b"air.imageblock_data" {
            self.data(layout, effects)
        } else if name.starts_with(b"air.write_imageblock_slice_to_texture_2d.") {
            self.flush(layout, effects)
        } else {
            Err(Status::Other)
        }
    }
}
