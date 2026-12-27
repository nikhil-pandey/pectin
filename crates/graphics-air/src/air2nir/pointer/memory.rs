//! AIR memory accesses. Ordinary LLVM loads and stores keep their full width.
//! OpenCL operations with a byte displacement use at most four lanes at a time.
//! Both access a 64-bit element as a pair of 32-bit words.

use super::{GLOBAL, NULL, PRIVATE, SHARED, SSBO, UBO, lower::Address};
use crate::nir::{Builder, Def, MAX_COMPONENTS, PrivateArray};
use crate::storage::{Allocation, Storage};
use core::ffi::CStr;

type Result<T> = core::result::Result<T, &'static CStr>;
const BAD_LOAD: &CStr = c"load from an unsupported pointer or of an unsupported type";
const BAD_STORE: &CStr = c"store to an unsupported pointer or type";

#[derive(Clone, Copy)]
pub(crate) struct Memory<'a> {
    pub address: Address<'a>,
    pub array: Option<PrivateArray<'a>>,
}

fn shift<'a>(b: Builder<'a>, offset: Def<'a>) -> Def<'a> {
    b.imul_imm(b.iand_imm(offset, 3), 8)
}

// Private arrays left after scalar replacement use function-local uint words.
// Narrow writes replace only the field selected by the byte offset.
fn private_load<'a>(
    b: Builder<'a>,
    array: PrivateArray<'a>,
    offset: Def<'a>,
    width: u32,
    bits: u32,
) -> Def<'a> {
    let mut values = [offset; MAX_COMPONENTS];
    for i in 0..width {
        let off = b.iadd_imm(offset, i64::from(i * (bits / 8)));
        let word = b.load_word(b.private_word(array, off));
        values[i as usize] = if bits == 32 {
            word
        } else {
            b.u2u(b.ushr(word, shift(b, off)), bits)
        };
    }
    if width == 1 {
        values[0]
    } else {
        b.vector(&values[..width as usize])
    }
}

fn private_store<'a>(b: Builder<'a>, array: PrivateArray<'a>, offset: Def<'a>, value: Def<'a>) {
    let bits = value.bits();
    for i in 0..value.components() {
        let off = b.iadd_imm(offset, i64::from(i * (bits / 8)));
        let word = b.private_word(array, off);
        let lane = b.channel(value, i);
        let stored = if bits == 32 {
            lane
        } else {
            let sh = shift(b, off);
            let mask = b.ishl(b.imm_int((1 << bits) - 1), sh);
            let kept = b.bit_and(b.load_word(word), b.bit_not(mask));
            b.ior(kept, b.ishl(b.u2u32(lane), sh))
        };
        b.store_word(word, stored);
    }
}

impl<'a> Memory<'a> {
    fn load_at(
        self,
        b: Builder<'a>,
        offset: Def<'a>,
        n: u32,
        bits: u32,
        align: u32,
    ) -> Result<Def<'a>> {
        let p = self.address;
        let align = if align == 0 { 4 } else { align };
        let value = match p.root.kind {
            PRIVATE => private_load(b, self.array.ok_or(BAD_LOAD)?, offset, n, bits),
            SHARED => b.load_shared(offset, n, bits, align),
            GLOBAL => b.load_global(b.vector(&[offset, b.imm_int(0)]), n, bits, align),
            SSBO if p.root.candidates != 0 => {
                // Read unselected buffers at offset zero and select by slot.
                let which = p.which.ok_or(BAD_LOAD)?;
                let mut mask = p.root.candidates;
                let mut result = None;
                while mask != 0 {
                    let slot = mask.trailing_zeros();
                    mask &= mask - 1;
                    let selected = b.ieq_imm(which, u64::from(slot));
                    let index = b.imm_int(slot as i32);
                    let off = b.bcsel(selected, offset, b.imm_int(0));
                    let next = b.load_ssbo(index, off, n, bits, align);
                    result = Some(match result {
                        Some(previous) => b.bcsel(selected, next, previous),
                        None => next,
                    });
                }
                result.ok_or(BAD_LOAD)?
            }
            SSBO => b.load_ssbo(b.imm_int(p.root.resource as i32), offset, n, bits, align),
            UBO => b.load_ubo(b.imm_int(p.root.resource as i32), offset, n, bits, align),
            _ => return Err(BAD_LOAD),
        };
        Ok(match p.nonnull {
            Some(nn) => b.bcsel(nn, value, b.imm_zero(n, bits)),
            None => value,
        })
    }

    pub(crate) fn load(
        self,
        b: Builder<'a>,
        n: u32,
        bits: u32,
        align: u32,
        bytes: Option<Def<'a>>,
    ) -> Result<Def<'a>> {
        let bit_field =
            bits == 1 && bytes.is_some() && matches!(self.address.root.kind, PRIVATE | GLOBAL);
        if !matches!(n, 1..=5 | 8 | 16) || (!matches!(bits, 8 | 16 | 32 | 64) && !bit_field) {
            return Err(BAD_LOAD);
        }
        if self.address.root.kind == NULL {
            return Ok(b.imm_zero(n, bits));
        }
        let offset = self.address.offset.ok_or(BAD_LOAD)?;
        if bits != 64 && bytes.is_none() {
            return self.load_at(b, offset, n, bits, align);
        }
        let mut values = [offset; MAX_COMPONENTS];
        let mut i = 0;
        while i < n {
            let base = bytes.map_or(offset, |v| b.iadd(offset, v));
            let off = b.iadd_imm(base, i64::from(i * bits / 8));
            if bits == 64 {
                let pair = self.load_at(b, off, 2, 32, 4)?;
                values[i as usize] = b.pack_64_2x32_split(b.channel(pair, 0), b.channel(pair, 1));
                i += 1;
            } else {
                let width = (n - i).min(4);
                let part = self.load_at(b, off, width, bits, bits / 8)?;
                for k in 0..width {
                    values[(i + k) as usize] = b.channel(part, k);
                }
                i += width;
            }
        }
        Ok(if n == 1 && bytes.is_none() {
            values[0]
        } else {
            b.vector(&values[..n as usize])
        })
    }

    // Return whether this operation writes through a GPU address.
    fn store_at(self, b: Builder<'a>, offset: Def<'a>, value: Def<'a>, align: u32) -> Result<bool> {
        let p = self.address;
        if p.root.kind == GLOBAL && !b.compute() {
            return Err(c"store through a pointer from an argument buffer outside a kernel");
        }
        // Unstructured control flow cannot branch around a conditional store.
        if p.nonnull.is_some() {
            return Err(c"store through a pointer that may be null");
        }
        if p.root.candidates != 0 {
            return Err(c"store through a pointer into one of several buffers");
        }
        let align = if align == 0 { 4 } else { align };
        let value = if value.bits() == 1 {
            b.b2i(value.predicate(), 8)
        } else {
            value
        };
        match p.root.kind {
            PRIVATE if value.bits() == 64 => return Err(BAD_STORE),
            PRIVATE => private_store(b, self.array.ok_or(BAD_STORE)?, offset, value),
            SHARED => b.store_shared(value, offset, align),
            GLOBAL => b.store_global(value, b.vector(&[offset, b.imm_int(0)]), align),
            // Some AIR builtins write a second result to a buffer supplied
            // as a constant pointer. LLVM store checks its destination first.
            UBO | SSBO => b.store_ssbo(value, b.imm_int(p.root.resource as i32), offset, align),
            _ => return Err(BAD_STORE),
        }
        Ok(p.root.kind == GLOBAL)
    }

    pub(crate) fn store(
        self,
        b: Builder<'a>,
        value: Def<'a>,
        align: u32,
        bytes: Option<Def<'a>>,
        split64: bool,
    ) -> Result<bool> {
        let offset = self.address.offset.ok_or(BAD_STORE)?;
        let bits = value.bits();
        let n = value.components();
        if !matches!(n, 1..=5 | 8 | 16) || !matches!(bits, 1 | 8 | 16 | 32 | 64) {
            return Err(BAD_STORE);
        }
        if (bits != 64 || !split64) && bytes.is_none() {
            return self.store_at(b, offset, value, align);
        }
        let mut result = Ok(false);
        let mut i = 0;
        while i < n {
            if bits == 64 {
                let lane = b.channel(value, i);
                let base = bytes.map_or(offset, |v| b.iadd(offset, v));
                let off = b.iadd_imm(base, i64::from(i * 8));
                let pair = b.vector(&[
                    b.unpack_64_2x32_split_x(lane),
                    b.unpack_64_2x32_split_y(lane),
                ]);
                result = self.store_at(b, off, pair, 4);
                i += 1;
            } else {
                let base = b.iadd(offset, bytes.ok_or(BAD_STORE)?);
                let off = b.iadd_imm(base, i64::from(i * (bits / 8)));
                let width = (n - i).min(4);
                let part = b.channels(value, ((1 << width) - 1) << i);
                result = self.store_at(b, off, part, bits / 8);
                i += width;
            }
            // LLVM store stops at the first failure. OpenCL materializes
            // all pieces even for a rejected destination.
            if bytes.is_none() && result.is_err() {
                break;
            }
        }
        result
    }
}

pub(crate) enum Source<'a> {
    Fill(Def<'a>),
    Copy(Memory<'a>),
    Move(Memory<'a>),
}

pub(crate) fn transfer<'a>(
    b: Builder<'a>,
    dest: Memory<'a>,
    source: Source<'a>,
    len: u32,
    alignment: u32,
) -> Result<bool> {
    let offset = dest.address.offset.ok_or(BAD_STORE)?;
    let align = if alignment >= 4 { 4 } else { 1 };
    let storage = Storage::default();
    let pending = if matches!(source, Source::Move(_)) {
        let Allocation(values) = storage
            .array::<Option<Def>>(len as usize)
            .map_err(|_| c"out of memory for memmove")?;
        values
    } else {
        &mut []
    };
    let word = match source {
        Source::Fill(byte) => Some(b.imul_imm(b.u2u32(byte), 0x01010101)),
        _ => None,
    };
    let mut i = 0;
    let mut written = false;
    while i < len {
        let (width, bits) = match (align, len - i) {
            (4, 16..) => (4, 32),
            (4, 4..) => (1, 32),
            _ => (1, 8),
        };
        let value = match source {
            Source::Fill(byte) if bits == 8 => byte,
            Source::Fill(_) => b.replicate(word.ok_or(BAD_STORE)?, width),
            Source::Copy(src) | Source::Move(src) => {
                if src.address.root.kind == NULL {
                    b.imm_zero(width, bits)
                } else {
                    let off = b.iadd_imm(src.address.offset.ok_or(BAD_LOAD)?, i64::from(i));
                    src.load_at(b, off, width, bits, align)?
                }
            }
        };
        if matches!(source, Source::Move(_)) {
            // memmove may overlap. Read the entire source before any store.
            pending[i as usize] = Some(value);
        } else {
            written = dest.store_at(b, b.iadd_imm(offset, i64::from(i)), value, align)?;
        }
        i += width * bits / 8;
    }
    for (i, value) in pending.iter().enumerate() {
        if let Some(value) = value {
            written = dest.store_at(b, b.iadd_imm(offset, i as i64), *value, align)?;
        }
    }
    Ok(written)
}

// Each work-item starts at its local index and advances by the group size.
// The device side alone uses the optional stride. The event becomes visible
// to the workgroup at the barrier emitted for air.wait_wg_events.
pub(crate) fn workgroup_copy<'a>(
    b: Builder<'a>,
    dest: Memory<'a>,
    source: Memory<'a>,
    count: Def<'a>,
    stride: Option<Def<'a>>,
    width: u32,
    bits: u32,
) -> Result<bool> {
    let group = b.workgroup_size();
    let plane = b.imul(b.channel(group, 0), b.channel(group, 1));
    let step = b.imul(plane, b.channel(group, 2));
    let count = b.u2u32(count);
    let copied = b.local(crate::nir::LocalType::Uint, 1, c"copied");
    b.store(copied, b.local_index());
    let mut result = Ok(false);
    b.loop_until(
        || {
            let index = b.load(copied);
            (b.uge(index, count), index)
        },
        |index| {
            let packed = b.imul_imm(index, i64::from(width * bits / 8));
            let spread = stride.map_or(packed, |s| b.imul(packed, b.u2u32(s)));
            let (read, write) = if source.address.root.kind == SHARED {
                (packed, spread)
            } else {
                (spread, packed)
            };
            // Finish the loop even if a conditional destination rejects the store.
            result = source
                .load(b, width, bits, 0, Some(read))
                .and_then(|value| dest.store(b, value, 0, Some(write), true));
            b.store(copied, b.iadd(index, step));
        },
    );
    result
}
