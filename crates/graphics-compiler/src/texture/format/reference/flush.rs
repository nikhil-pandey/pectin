//! Independent imageblock slice copying from the original mfcs.c.
//! Keep matching floating-point formats in raw words to avoid rounding.
use super::{Def, Kind};
use crate::sampling_nir::imageblock::Flush;

struct Slice {
    count: u32,
    bits: u32,
    float: bool,
}

impl Slice {
    fn decode(format: u32, named: &[u32; 17]) -> Option<Self> {
        // The fixture obtains these sixteen named pipe formats separately
        // from the AIR producer's lookup table. The final name is invalid.
        let index = named[..16].iter().position(|&value| value == format)?;
        Some(Self {
            count: (index % 4) as u32 + 1,
            bits: if index & 4 == 0 { 16 } else { 32 },
            float: index >= 8,
        })
    }

    fn copy<'a>(&self, input: &Flush<'a>, offset: Def<'a>, address: Def<'a>) {
        let b = input.builder;
        let index = b.imm_int(32 + b.slot() as i32);
        let raw = match (self.count, self.bits, self.float, b.format().kind) {
            (4, 16, true, Kind::Rgba16F) => Some((2, 8)),
            (4, 32, true, Kind::Rgba32F) => Some((4, 8)),
            (2, 16, true, Kind::Rg16F) => Some((1, 4)),
            _ => None,
        };
        if let Some((words, alignment)) = raw {
            let value = input.shared(offset, words, 32, alignment, false, false);
            b.store(index, address, value, words * 4);
        } else {
            let alignment = if self.count * (self.bits / 8) >= 8 {
                8
            } else {
                4
            };
            let value = input.shared(offset, self.count, self.bits, alignment, self.float, true);
            b.write_at(index, address, value);
        }
    }
}

struct Copy<'a> {
    slice: Slice,
    dx: Def<'a>,
    dy: Def<'a>,
    ox: Option<Def<'a>>,
    oy: Option<Def<'a>>,
    member: Option<Def<'a>>,
    width: Def<'a>,
    height: Def<'a>,
    pitch: Def<'a>,
    base: Option<Def<'a>>,
    stride: u32,
    linear: bool,
}

impl<'a> Copy<'a> {
    fn pixel(&self, input: &Flush<'a>, x: Def<'a>, y: Def<'a>, index: Def<'a>) {
        let b = input.builder;
        let tx = b.iadd(self.dx, x);
        let ty = b.iadd(self.dy, y);
        let inside = b.iand(b.ult(tx, self.width), b.ult(ty, self.height));
        b.when(inside, || {
            let pixel = if self.linear {
                index
            } else {
                let ix = self.ox.map_or(x, |ox| b.iadd(ox, x));
                let iy = self.oy.map_or(y, |oy| b.iadd(oy, y));
                b.iadd(b.imul_imm(iy, self.stride as i32 as u64), ix)
            };
            let mut offset = b.iadd_imm(
                b.imul_imm(pixel, input.pixel_bytes as i32 as u64),
                input.base as i32 as u64,
            );
            if let Some(member) = self.member {
                offset = b.iadd(offset, member);
            }
            let mut address = b.iadd(
                b.imul(ty, self.pitch),
                b.imul_imm(tx, b.format().bytes.into()),
            );
            if let Some(base) = self.base {
                address = b.iadd(base, address);
            }
            self.slice.copy(input, offset, address);
        });
    }
}

pub(crate) fn emit(input: &Flush<'_>, named: &[u32; 17]) -> bool {
    let Some(slice) = Slice::decode(input.format, named) else {
        return false;
    };
    let b = input.builder;
    let [dx, dy, sx, sy] = [0, 1, 2, 3].map(|i| b.channel(input.dst_size, i));
    let ox = b.channel(input.origin, 0);
    let oy = b.channel(input.origin, 1);
    let width = input.reference_constant(input.dst_size, 2);
    let height = input.reference_constant(input.dst_size, 3);
    let ox = (input.reference_constant(input.origin, 0) != Some(0)).then_some(ox);
    let oy = (input.reference_constant(input.origin, 1) != Some(0)).then_some(oy);
    let member = (input.reference_constant(input.member, 0) != Some(0)).then_some(input.member);
    let stride = if input.width == 0 { 1 } else { input.width };
    let linear = ox.is_none() && oy.is_none() && width == Some(stride);
    let mip = b.mip(Some(input.lod));
    let [w, h, pitch, base] = [0, 1, 2, 3].map(|i| b.channel(mip, i));
    let copy = Copy {
        slice,
        dx,
        dy,
        ox,
        oy,
        member,
        width: w,
        height: h,
        pitch,
        base: (!b.is_zero(base)).then_some(base),
        stride,
        linear,
    };
    let pixel = |index| {
        let (x, y) = if let Some(w) = width.filter(|&w| w != 0) {
            if w & (w - 1) == 0 {
                (
                    b.iand_imm(index, (w - 1) as i32 as u64),
                    b.ushr_imm(index, w.trailing_zeros()),
                )
            } else {
                let y = b.udiv_imm(index, w.into());
                (b.isub(index, b.imul_imm(y, w as i32 as u64)), y)
            }
        } else {
            let y = input.udiv(index, sx);
            (b.isub(index, b.imul(y, sx)), y)
        };
        copy.pixel(input, x, y, index)
    };
    let parallel = input.coherent && input.physical > 1;
    if let (true, Some(w), Some(h)) = (parallel, width, height)
        && u64::from(w) * u64::from(h) <= u64::from(input.physical)
    {
        let total = w * h;
        if total > 0 {
            let tid = input.invocation();
            if total < input.physical {
                b.when(b.ult_imm(tid, total.into()), || pixel(tid));
            } else {
                pixel(tid);
            }
        }
    } else {
        let total = match (width, height) {
            (Some(w), Some(h)) => b.imm_int(w.wrapping_mul(h) as i32),
            _ => b.imul(sx, sy),
        };
        let start = if parallel {
            input.invocation()
        } else {
            b.imm_int(0)
        };
        let step = if parallel { input.physical } else { 1 };
        input.pixel_loop(start, total, step, pixel);
    }
    true
}
