//! Lower deferred compute imageblock slices after workgroup coarsening.
#![forbid(unsafe_code)]

use super::texel::SSBO_BASE;
use crate::sampling_nir::{Def, imageblock::Flush};

struct Slice {
    count: u32,
    bits: u32,
    float: bool,
}

impl Slice {
    fn decode(flush: &Flush<'_>) -> Option<Self> {
        // Invert the same Mesa format table used by the AIR producer.
        for (kind, rows) in pectin_graphics_air::compiler::SLICE_FORMATS
            .iter()
            .enumerate()
        {
            for (width, row) in rows.iter().enumerate() {
                if let Some(channel) = row.iter().position(|&format| format == flush.format) {
                    return Some(Self {
                        count: channel as u32 + 1,
                        bits: if width == 0 { 16 } else { 32 },
                        float: kind == 1,
                    });
                }
            }
        }
        None
    }

    fn copy<'a>(&self, flush: &Flush<'a>, offset: Def<'a>, address: Def<'a>) {
        let b = flush.builder;
        let index = b.imm_int(SSBO_BASE + b.slot() as i32);
        // Copy matching floats as raw words to preserve their exact bit patterns.
        if self.float
            && let Some(words) = b.format().imageblock_words(self.count, self.bits)
        {
            let bytes = words * 4;
            let raw = flush.shared(offset, words, 32, bytes.min(8), false, false);
            b.store(index, address, raw, bytes);
        } else {
            let align = if self.count * self.bits >= 64 { 8 } else { 4 };
            let value = flush.shared(offset, self.count, self.bits, align, self.float, true);
            b.write_at(index, address, value);
        }
    }
}

impl<'a> Flush<'a> {
    fn coordinates(&self, i: Def<'a>, width: Def<'a>, known: Option<u32>) -> (Def<'a>, Def<'a>) {
        let b = self.builder;
        match known {
            Some(w) if w.is_power_of_two() => (
                b.iand_imm(i, (w - 1).into()),
                b.ushr_imm(i, w.trailing_zeros()),
            ),
            Some(w) if w > 0 => {
                let y = b.udiv_imm(i, w.into());
                (b.isub(i, b.imul_imm(y, w as i32 as u64)), y)
            }
            _ => {
                let y = self.udiv(i, width);
                (b.isub(i, b.imul(y, width)), y)
            }
        }
    }

    pub(crate) fn lower(&self) -> bool {
        let Some(slice) = Slice::decode(self) else {
            return false;
        };
        let b = self.builder;
        let [dx, dy, sx, sy] = [0, 1, 2, 3].map(|i| b.channel(self.dst_size, i));
        let [ox, oy] = [0, 1].map(|i| b.channel(self.origin, i));
        let width = self.constant(self.dst_size, 2);
        let height = self.constant(self.dst_size, 3);
        let ox_zero = self.constant(self.origin, 0) == Some(0);
        let oy_zero = self.constant(self.origin, 1) == Some(0);
        let member_zero = self.constant(self.member, 0) == Some(0);
        let stride = self.width.max(1);
        let linear = ox_zero && oy_zero && width == Some(stride);

        // The destination parameters are invariant across the entire slice.
        let mip = b.mip(Some(self.lod));
        let [w, h, pitch, base] = [0, 1, 2, 3].map(|i| b.channel(mip, i));
        let have_base = !b.is_zero(base);
        let copy = |i| {
            let (x, y) = self.coordinates(i, sx, width);
            let tx = b.iadd(dx, x);
            let ty = b.iadd(dy, y);
            let inside = b.iand(b.ult(tx, w), b.ult(ty, h));
            b.when(inside, || {
                let pixel = if linear {
                    i
                } else {
                    let ix = if ox_zero { x } else { b.iadd(ox, x) };
                    let iy = if oy_zero { y } else { b.iadd(oy, y) };
                    b.iadd(b.imul_imm(iy, stride as i32 as u64), ix)
                };
                let bytes = b.imul_imm(pixel, self.pixel_bytes as i32 as u64);
                let mut offset = b.iadd_imm(bytes, self.base as i32 as u64);
                if !member_zero {
                    offset = b.iadd(offset, self.member);
                }
                let row = b.imul(ty, pitch);
                let mut address = b.iadd(row, b.imul_imm(tx, b.format().bytes().into()));
                if have_base {
                    address = b.iadd(base, address);
                }
                slice.copy(self, offset, address);
            });
        };

        let parallel = self.coherent && self.physical > 1;
        // Compare in 64 bits before narrowing to the shader's 32-bit loop bound.
        let area = width.zip(height).map(|(x, y)| u64::from(x) * u64::from(y));
        if parallel && let Some(n) = area.filter(|&n| n <= u64::from(self.physical)) {
            // At most one pixel per physical thread. Only a partial group
            // needs an extra guard around the destination bounds check.
            if n != 0 {
                let tid = self.invocation();
                if n < self.physical.into() {
                    b.when(b.ult_imm(tid, n), || copy(tid));
                } else {
                    copy(tid);
                }
            }
        } else {
            let total = match area {
                Some(n) => b.imm_int(n as i32),
                None => b.imul(sx, sy),
            };
            let (start, step) = if parallel {
                (self.invocation(), self.physical)
            } else {
                (b.imm_int(0), 1)
            };
            self.pixel_loop(start, total, step, copy);
        }
        true
    }
}
