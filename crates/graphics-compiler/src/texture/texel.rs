//! Texture dimensions, image addressing, reads and writes on the memory path.
#![forbid(unsafe_code)]

use super::{CUBE, ONE_D, THREE_D};
use crate::pass::params::{CS_LAYERS, CS_MIP, LEVELS, PARAM_TEX};
use crate::sampling_nir::{Builder, Def};

pub(super) const SSBO_BASE: i32 = 32;

impl<'a> Builder<'a> {
    // Render stages number their own UBOs and parameter slots. Compute
    // textures use the fixed SSBO range shared by reads and writes.
    pub(crate) fn texture_binding(self) -> Def<'a> {
        let base = if self.render {
            self.memory_base
        } else {
            SSBO_BASE as u32
        };
        self.imm_int(base.wrapping_add(self.slot()) as i32)
    }

    fn size_offset(self) -> u32 {
        let slot = self.parameter_base.wrapping_add(self.slot());
        PARAM_TEX.wrapping_add(16u32.wrapping_mul(slot))
    }

    pub(crate) fn size(self) -> Def<'a> {
        self.parameter(self.size_offset(), 2)
    }

    pub(crate) fn levels(self) -> Def<'a> {
        let b = self;
        let last = if !b.render {
            b.channel(b.parameter(b.size_offset(), 4), 3)
        } else if let Some(table) = b.render_mip_offset() {
            b.parameter(table + LEVELS * 16, 1)
        } else {
            return b.imm_int(1);
        };
        b.iadd_imm(last, 1)
    }

    // The first level has a fixed parameter slot and a zero byte offset.
    // Later levels read width, height, pitch and offset from the mip table.
    pub(crate) fn mip(self, lod: Option<Def<'a>>) -> Def<'a> {
        let b = self;
        if let Some(level) = lod.filter(|&l| !b.is_zero(l)) {
            let table = if b.render {
                b.render_mip_offset()
            } else {
                Some(CS_MIP + b.slot() * LEVELS * 16)
            };
            if let Some(table) = table {
                let index = b.umin(level, b.imm_int(LEVELS as i32 - 1));
                return b.mip_load(b.iadd_imm(b.ishl_imm(index, 4), table.into()));
            }
        }
        let base = b.parameter(b.size_offset(), 3);
        b.vec4(
            b.channel(base, 0),
            b.channel(base, 1),
            b.channel(base, 2),
            b.imm_int(0),
        )
    }

    // Only 3D textures halve their depth at each level. Render stages
    // record use of the mip table only when a dynamic level needs it.
    pub(crate) fn layers(self, volume: bool, lod: Option<Def<'a>>) -> Def<'a> {
        let b = self;
        let images = if b.render {
            b.channel(b.parameter(b.size_offset(), 4), 3)
        } else {
            b.parameter(CS_LAYERS + 16 * b.slot(), 1)
        };
        let count = b.umax(images, b.imm_int(1));
        let Some(level) = lod.filter(|&l| volume && !b.is_zero(l)) else {
            return count;
        };
        let last = if !b.render {
            b.channel(b.parameter(PARAM_TEX + 16 * b.slot(), 4), 3)
        } else if let Some(table) = b.render_mip_offset() {
            b.parameter(table + LEVELS * 16, 1)
        } else {
            return count;
        };
        let shift = b.umin(b.umin(level, last), b.imm_int(LEVELS as i32 - 1));
        b.umax(b.ushr(count, shift), b.imm_int(1))
    }

    pub(crate) fn offset(
        self,
        base: Def<'a>,
        layer: Option<Def<'a>>,
        height: Def<'a>,
        pitch: Def<'a>,
    ) -> Def<'a> {
        let Some(layer) = layer else { return base };
        let b = self;
        let rows = if b.format().block_compressed() {
            b.ushr_imm(b.iadd_imm(height, 3), 2)
        } else {
            height
        };
        b.iadd(base, b.imul(layer, b.imul(rows, pitch)))
    }

    pub(crate) fn dimensions(
        self,
        lod: Option<Def<'a>>,
        dimension: u8,
        array: bool,
        count: u8,
    ) -> Def<'a> {
        let b = self;
        let size = b.mip(lod);
        let width = b.channel(size, 0);
        let mut components = [width; 3];
        let mut n = 1;
        if dimension != ONE_D {
            components[n] = b.channel(size, 1);
            n += 1;
        }
        if dimension == THREE_D || array {
            let images = b.layers(dimension == THREE_D, lod);
            components[n] = if dimension == CUBE {
                b.udiv_imm(images, 6)
            } else {
                images
            };
            n += 1;
        }
        for c in components.iter_mut().take(count.into()).skip(n) {
            *c = b.imm_int(0);
        }
        match count {
            1 => width,
            2 => b.vec2(width, components[1]),
            _ => b.vec3(width, components[1], components[2]),
        }
    }

    // Reads clamp the address before fetching and return zero outside
    // the texture. Arrays carry their image index after the coordinates.
    pub(crate) fn read(
        self,
        coord: Def<'a>,
        lod: Option<Def<'a>>,
        dimension: u8,
        array: bool,
    ) -> Def<'a> {
        let b = self;
        let one_d = dimension == ONE_D;
        let volume = dimension == THREE_D;
        let mip = b.mip(lod);
        let w = b.channel(mip, 0);
        let h = b.channel(mip, 1);
        let pitch = b.channel(mip, 2);
        let mut base = b.channel(mip, 3);
        let x = b.channel(coord, 0);
        let y = if one_d {
            b.imm_int(0)
        } else {
            b.channel(coord, 1)
        };
        let layer = (volume || array).then(|| b.channel(coord, if one_d { 1 } else { 2 }));
        let mut inside = b.iand(
            b.ult(x, w),
            if one_d { b.imm_bool(true) } else { b.ult(y, h) },
        );
        if let Some(z) = layer {
            inside = b.iand(inside, b.ult(z, b.layers(volume, lod)));
        }
        let clamp = |i, n| b.imin(b.imax(i, b.imm_int(0)), b.iadd_imm(n, u64::MAX));
        let x = clamp(x, w);
        let y = if one_d { y } else { clamp(y, h) };
        if let Some(z) = layer {
            let index = b.umin(z, b.iadd_imm(b.layers(volume, lod), u64::MAX));
            base = b.offset(base, Some(index), h, pitch);
        }
        b.bcsel(
            inside,
            b.fetch(x, y, w, pitch, base),
            b.imm_vec4(0.0, 0.0, 0.0, 0.0),
        )
    }

    // V3D stores four samples as a 2x2 group in doubled rows and columns
    // (v3d_nir_lower_txf_ms.c). Metal reads zero for an invalid sample.
    pub(crate) fn read_ms(self, coord: Def<'a>, sample: Option<Def<'a>>) -> Def<'a> {
        let b = self;
        let mip = b.mip(None);
        let w = b.channel(mip, 0);
        let h = b.channel(mip, 1);
        let pitch = b.channel(mip, 2);
        let base = b.channel(mip, 3);
        let sample = sample.unwrap_or_else(|| b.imm_int(0));
        let x = b.channel(coord, 0);
        let y = b.channel(coord, 1);
        let inside = b.iand(b.iand(b.ult(x, w), b.ult(y, h)), b.ult_imm(sample, 4));
        let x = b.umin(x, b.iadd_imm(w, u64::MAX));
        let y = b.umin(y, b.iadd_imm(h, u64::MAX));
        let sample = b.iand_imm(sample, 3);
        let sx = b.iadd(b.ishl_imm(x, 1), b.iand_imm(sample, 1));
        let sy = b.iadd(b.ishl_imm(y, 1), b.ushr_imm(sample, 1));
        let value = b.fetch(sx, sy, b.ishl_imm(w, 1), pitch, base);
        b.bcsel(inside, value, b.imm_vec4(0.0, 0.0, 0.0, 0.0))
    }

    pub(crate) fn read_swizzle(self, value: Def<'a>, count: u8) -> Def<'a> {
        let b = self;
        let mut channels = [value; 4];
        for (c, s) in channels
            .iter_mut()
            .zip(b.swizzle.to_le_bytes())
            .take(count.into())
        {
            *c = match s {
                0 => b.imm_int(0),
                1 if b.format().is_integer() => b.imm_int(1),
                1 => b.imm_float(1.0),
                s if s - 2 < count => b.channel(value, (s - 2).into()),
                5 => b.imm_float(1.0),
                _ => b.imm_float(0.0),
            };
        }
        let [r, g, blue, a] = channels;
        match count {
            1 => b.mov(r),
            2 => b.vec2(r, g),
            3 => b.vec3(r, g, blue),
            _ => b.vec4(r, g, blue, a),
        }
    }

    // The first source naming a destination wins. Unnamed channels keep
    // the corresponding source channel.
    fn write_swizzle(self, value: Def<'a>) -> Def<'a> {
        let b = self;
        if b.swizzle == 0 {
            return value;
        }
        let mut channels = [None; 4];
        for (i, s) in b.swizzle.to_le_bytes().into_iter().enumerate() {
            if let 2..=5 = s {
                channels[usize::from(s - 2)].get_or_insert_with(|| b.channel(value, i as u32));
            }
        }
        let [red, green, blue, alpha] =
            core::array::from_fn(|i| channels[i].unwrap_or_else(|| b.channel(value, i as u32)));
        b.vec4(red, green, blue, alpha)
    }

    // AIR already flattens cube array coordinates to 6 * index + face.
    pub(crate) fn write(
        self,
        coord: Def<'a>,
        lod: Def<'a>,
        value: Def<'a>,
        dimension: u8,
        array: bool,
    ) {
        let b = self;
        let one_d = dimension == ONE_D;
        let volume = dimension == THREE_D;
        let y = if one_d {
            b.imm_int(0)
        } else {
            b.channel(coord, 1)
        };
        let layer = (volume || array || dimension == CUBE)
            .then(|| b.channel(coord, if one_d { 1 } else { 2 }));
        let value = b.write_swizzle(value);
        let x = b.channel(coord, 0);
        let mip = b.mip(Some(lod));
        let mut inside = b.iand(b.ult(x, b.channel(mip, 0)), b.ult(y, b.channel(mip, 1)));
        if let Some(z) = layer {
            inside = b.iand(inside, b.ult(z, b.layers(volume, Some(lod))));
        }
        b.when(inside, || {
            let mut address = b.iadd(
                b.imul(y, b.channel(mip, 2)),
                b.imul_imm(x, b.format().bytes().into()),
            );
            let base = b.offset(
                b.channel(mip, 3),
                layer,
                b.channel(mip, 1),
                b.channel(mip, 2),
            );
            if !b.is_zero(base) {
                address = b.iadd(base, address);
            }
            b.write_at(b.imm_int(SSBO_BASE + b.slot() as i32), address, value);
        });
    }
}
