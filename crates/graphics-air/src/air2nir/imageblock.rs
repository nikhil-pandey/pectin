//! Implicit render-target tiles and explicit compute imageblocks.
//! Resolve operands in AIR order because lookups can emit instructions.

use super::analysis;
use crate::llvm::{MAX_OPS, Value, ir::PointerSource};
use crate::nir::{
    Builder, Def,
    texture::{Call, Dim, Input, Op, Source, Texel, Texture},
};

// An implicit imageblock marks a compute kernel as a tile function. Match
// bind_args' 64-argument prefix before it binds any thread coordinates.
pub(crate) fn has_implicit_imageblock(arguments: Value<'_>) -> bool {
    let mut entries = [Value::default(); MAX_OPS];
    let mut fields = [Value::default(); MAX_OPS];
    arguments.record(&mut entries).iter().any(|entry| {
        let [_, kind, layout, ..] = entry.record(&mut fields) else {
            return false;
        };
        kind.string() == Some(b"air.imageblock") && layout.string() == Some(b"implicit")
    })
}

#[repr(C)]
pub(crate) struct Allocation {
    pub base: u32,
    pub shared_size: u32,
}

// Place explicit imageblocks after the shader's shared globals. Dispatch
// can resize this initial reservation. Keep AIR's unsigned 32-bit arithmetic.
pub(crate) fn allocate(shared_size: u32, min_w: u32, min_h: u32, pixel_bytes: u32) -> Allocation {
    let base = shared_size.wrapping_add(15) & !15;
    let pixels = min_w.wrapping_mul(min_h).max(256);
    let bytes = pixels.wrapping_mul(pixel_bytes).wrapping_add(15) & !15;
    Allocation {
        base,
        shared_size: base.wrapping_add(bytes),
    }
}

// mf_air_imageblock_status in air_lower.h. The translator formats diagnostics.
#[repr(u32)]
pub(crate) enum Status {
    Other,
    Value,
    Shared,
    Null,
    Store,
    NoArgument,
    Operands,
    Variable,
    Member,
    Conflict,
    Coord,
    Integer,
    Sample,
    Arity,
    Pixel,
    Texture,
    Slice,
}

pub(crate) enum Output<'a> {
    Value(Def<'a>),
    Shared(Def<'a>),
    Null,
    Store,
}

pub(crate) struct Layout<'a, 's> {
    pub size: Option<Def<'a>>,
    pub base: Option<Def<'a>>,
    pub offsets: &'s [u32],
    pub targets: &'s [u32],
    pub pixel_bytes: u32,
    pub texture_mask: u32,
}

#[derive(Default)]
pub(crate) struct Effects {
    pub detail: u32,
    pub slot: Option<u32>,
    pub min_w: u32,
    pub min_h: u32,
}

pub(crate) struct Pixel {
    pub float: bool,
    pub count: u32,
    pub bits: u32,
}

impl Pixel {
    // The C scans consume the decimal prefix and ignore trailing text.
    fn parse(suffix: &[u8]) -> Option<Self> {
        fn number(bytes: &[u8]) -> Option<(u32, &[u8])> {
            // scanf also treats vertical tab as whitespace.
            let start = bytes
                .iter()
                .position(|b| !b.is_ascii_whitespace() && *b != 0x0b)?;
            let bytes = &bytes[start..];
            let bytes = bytes.strip_prefix(b"+").unwrap_or(bytes);
            let count = bytes.iter().take_while(|b| b.is_ascii_digit()).count();
            let (digits, rest) = bytes.split_at(count);
            Some((core::str::from_utf8(digits).ok()?.parse().ok()?, rest))
        }
        let (count, scalar) = match suffix.strip_prefix(b"v") {
            Some(vector) => number(vector)?,
            None => (1, suffix),
        };
        let (&kind, tail) = scalar.split_first()?;
        let (bits, _) = number(tail)?;
        if !(1..=4).contains(&count) || !matches!(kind, b'f' | b'i') || !matches!(bits, 16 | 32) {
            return None;
        }
        Some(Self {
            float: kind == b'f',
            count,
            bits,
        })
    }
}

struct Lower<'a, 's> {
    b: Builder<'a>,
    call: &'s mut Call<'a>,
    layout: Layout<'a, 's>,
    effects: &'s mut Effects,
}

impl<'a> Lower<'a, '_> {
    fn arg(&mut self, index: u32) -> Result<Def<'a>, Status> {
        let operand = self.call.arg(index).ok_or(Status::Operands)?;
        self.call.resolve(operand).ok_or(Status::Operands)
    }

    fn dimension(&self, index: u32) -> Def<'a> {
        let size = self.layout.size.unwrap_or_else(|| self.b.workgroup_size());
        self.b.channel(size, index)
    }

    fn tile(&mut self, load: bool) -> Result<Output<'a>, Status> {
        // load(offset, coord, sample, layer) or store(value, offset, coord, sample, layer).
        let first = u32::from(!load);
        if self.layout.offsets.is_empty() {
            return Err(Status::NoArgument);
        }
        if self.call.count != first + 4 {
            return Err(Status::Operands);
        }
        let constant = |i| self.call.arg(first + i).and_then(|v| v.constant_uint());
        let offset = constant(0).ok_or(Status::Variable)? as u32;
        if constant(2) != Some(0) || constant(3) != Some(0) {
            return Err(Status::Variable);
        }
        let Some(index) = self.layout.offsets.iter().position(|&off| off == offset) else {
            self.effects.detail = offset;
            return Err(Status::Member);
        };
        let target = self.layout.targets[index];
        // MF_AIR_TILE_RT_SLOT reserves texture slots 15 through 8.
        let slot = 15 - target;
        if self.layout.texture_mask & (1 << slot) != 0 {
            self.effects.detail = target;
            return Err(Status::Conflict);
        }
        let b = self.b;
        let coord = self.arg(first + 1)?;
        let pixel = if load { None } else { Some(self.arg(0)?) };
        if coord.components() != 2 {
            return Err(Status::Coord);
        }
        let coord = if coord.bits() == 32 {
            coord
        } else {
            b.u2u32(coord)
        };
        let size = self.layout.size.ok_or(Status::NoArgument)?;
        let origin = b.imul(b.trim_vector(b.workgroup_id(), 2), size);
        let pos = b.iadd(origin, coord);
        // Outside the tile, reads return zero and stores are discarded.
        let inside = b.iand(
            b.ult(b.channel(coord, 0), b.channel(size, 0)),
            b.ult(b.channel(coord, 1), b.channel(size, 1)),
        );
        self.effects.slot = Some(slot);
        if let Some(pixel) = pixel {
            if pixel.components() > 4 || !matches!(pixel.bits(), 16 | 32 | 64) {
                return Err(Status::Operands);
            }
            let pixel = if pixel.bits() == 32 {
                pixel
            } else {
                b.f2f32(pixel)
            };
            b.if_then(inside, || b.tile_store(slot, pos, pixel));
            return Ok(Output::Store);
        }

        let ty = self.call.inst.result_type();
        let shape = analysis::shape(ty.scalar, self.call.int64);
        if shape.as_ref().is_some_and(|s| !s.is_float) {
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
        let fetched = b.texture(&spec, &sources, 4);
        let mut result = b.bcsel(inside, fetched, b.imm_zero(4, 32));
        if ty.components < 4 {
            result = b.trim_vector(result, ty.components);
        }
        if shape.is_some_and(|s| s.bits == 16) {
            result = b.f2f16(result);
        }
        Ok(Output::Value(result))
    }

    fn data(&mut self) -> Result<Output<'a>, Status> {
        if self.layout.pixel_bytes == 0 {
            return Ok(Output::Null);
        }
        let operand = self.call.arg(0).ok_or(Status::Coord)?;
        let coord = self.call.resolve(operand).ok_or(Status::Coord)?;
        if coord.components() != 2 {
            return Err(Status::Coord);
        }
        for i in 1..self.call.count {
            if self.call.arg(i).and_then(|v| v.constant_uint()) != Some(0) {
                self.effects.detail = i;
                return Err(Status::Sample);
            }
        }
        let b = self.b;
        // Preserve the base definition itself at (0, 0). A later slice
        // flush can then recognize a zero member offset by identity.
        if operand.zero_offset() {
            return Ok(Output::Shared(
                self.layout.base.unwrap_or_else(|| b.imm_int(0)),
            ));
        }
        let x = b.channel(coord, 0);
        let y = b.channel(coord, 1);
        let width = self.dimension(0);
        let index = b.iadd(b.imul(b.u2u32(y), width), b.u2u32(x));
        let offset = b.imul_imm(index, i64::from(self.layout.pixel_bytes));
        Ok(Output::Shared(
            self.layout.base.map_or(offset, |base| b.iadd(offset, base)),
        ))
    }

    fn flush(&mut self, suffix: &[u8]) -> Result<Output<'a>, Status> {
        if self.layout.pixel_bytes == 0 {
            return Ok(Output::Store);
        }
        if self.call.count < 7 {
            return Err(Status::Arity);
        }
        let pixel = Pixel::parse(suffix).ok_or(Status::Pixel)?;
        let b = self.b;
        let texture = self.call.resource(0).and_then(|v| v.texture());
        let slice = self.call.shared_offset(1);
        let origin = self.arg(3)?;
        let size_operand = self.call.arg(4).ok_or(Status::Operands)?;
        let size = if matches!(size_operand.pointer_source(), PointerSource::Undef) {
            self.layout
                .size
                .unwrap_or_else(|| b.trim_vector(b.workgroup_size(), 2))
        } else {
            let size = self.call.resolve(size_operand).ok_or(Status::Operands)?;
            self.effects.min_w = size_operand.constant_lane(0).unwrap_or(0);
            self.effects.min_h = size_operand.constant_lane(1).unwrap_or(0);
            size
        };
        let dst = self.arg(5)?;
        let lod = b.u2u32(self.arg(6)?);
        let slot = texture.ok_or(Status::Texture)?;
        if slot == u32::MAX {
            return Ok(Output::Store);
        }
        let slice = slice.ok_or(Status::Slice)?;
        if origin.components() < 2
            || size.components() < 2
            || dst.components() < 2
            || lod.components() != 1
        {
            return Err(Status::Operands);
        }
        let origin = b.u2u32(origin);
        let size = b.u2u32(size);
        let dst = b.u2u32(dst);
        let member = match self.layout.base {
            Some(base) if base.same(slice) => b.imm_int(0),
            Some(base) => b.isub(slice, base),
            None => slice,
        };

        // mfcs.c hoists this SUBPASS store out of a single-thread guard
        // and lowers it to a parallel copy after workgroup coarsening.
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
        b.slice_store(slot, dst_size, member, origin, lod, pixel);
        Ok(Output::Store)
    }
}

pub(crate) fn emit<'a>(
    b: Builder<'a>,
    call: &mut Call<'a>,
    layout: Layout<'a, '_>,
    effects: &mut Effects,
) -> Result<Output<'a>, Status> {
    let name = call.inst.callee_name();
    let mut lower = Lower {
        b,
        call,
        layout,
        effects,
    };
    match name {
        b"air.get_imageblock_width" | b"air.get_imageblock_height" => {
            let index = u32::from(name.ends_with(b"height"));
            let bits = analysis::shape(lower.call.inst.value().scalar(), lower.call.int64)
                .filter(|s| s.supported())
                .map_or(32, |s| s.bits);
            Ok(Output::Value(b.u2u(lower.dimension(index), bits)))
        }
        b"air.imageblock_data" => lower.data(),
        _ if name.starts_with(b"air.load.implicit_imageblock.") => lower.tile(true),
        _ if name.starts_with(b"air.store.implicit_imageblock.") => lower.tile(false),
        _ if name.starts_with(b"air.write_imageblock_slice_to_texture_2d.") => {
            lower.flush(name.rsplit(|&c| c == b'.').next().unwrap_or_default())
        }
        _ => Err(Status::Other),
    }
}
