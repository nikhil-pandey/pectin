//! Kernel threadgroup variables, constexpr samplers and program-scope tables.
//! LLVM supplies the original layout, including aggregate padding.

use super::texture::{InlineSamplers, inline_sampler_slot};
use crate::llvm::ir::{
    Scalar,
    constants::{Constant, Data, Global, half_bits},
};
use crate::storage::{Allocation, Storage};

pub(crate) enum Binding<'a> {
    Shared { offset: u32, end: u32 },
    Sampler(u32),
    Table(&'a [u8]),
    Unsupported,
    Full,
    BadSize(u64),
    BadInitializer,
}

pub(crate) fn bind<'a>(
    global: Global<'_>,
    storage: &'a Storage,
    compute: bool,
    shared_size: u32,
    slots: &mut InlineSamplers,
    count: &mut u32,
) -> Binding<'a> {
    let space = global.space();
    if compute && space == Scalar::Pointer(3) {
        // Retain the unsigned rounding and 32-bit shader offsets of air2nir.c.
        let (alignment, size) = global.allocation();
        let mask = alignment.max(16) - 1;
        let offset = shared_size.wrapping_add(mask) & !mask;
        let end = offset.wrapping_add(size.wrapping_add(15) as u32 & !15);
        return Binding::Shared { offset, end };
    }
    if global.name().starts_with(b"__air_sampler_state") {
        let Some(bits) = global.first_word() else {
            return Binding::Unsupported;
        };
        // Metal reserves the first 16 slots for argument samplers.
        return inline_sampler_slot(bits, slots, count)
            .map_or(Binding::Full, |index| Binding::Sampler(16 + index));
    }
    if space != Scalar::Pointer(2) {
        return Binding::Unsupported;
    }
    let Some(init) = global.table() else {
        return Binding::Unsupported;
    };
    let size = init.size();
    let words = words(size);
    if words == 0 {
        return Binding::BadSize(size);
    }
    let Ok(Allocation(bytes)) = storage.array::<u8>(words as usize * 4) else {
        return Binding::BadInitializer;
    };
    if write(init, bytes).is_none() {
        return Binding::BadInitializer;
    }
    Binding::Table(bytes)
}

fn words(size: u64) -> u32 {
    // The translator uses an unsigned word count. Retain its narrowing
    // before the limit check and verify the full byte extent when writing.
    let words = (size.wrapping_add(3) / 4) as u32;
    if words <= 4096 { words } else { 0 }
}

fn write(value: Constant<'_>, bytes: &mut [u8]) -> Option<()> {
    let size = usize::try_from(value.size()).ok()?;
    let bytes = bytes.get_mut(..size)?;
    let bits = match value.data()? {
        // Storage zeroes all padding, null pointers, undef and poison.
        Data::Zero => return Some(()),
        Data::Integer(bits) => bits,
        Data::Half(number) => u64::from(half_bits(number as f32)),
        // A bfloat constant is exactly representable as a float.
        Data::Bfloat(number) => u64::from((number as f32).to_bits() >> 16),
        Data::Float(number) => u64::from((number as f32).to_bits()),
        Data::Double(number) => number.to_bits(),
        Data::Aggregate(elements) => {
            for i in 0..elements.len() {
                let (offset, child) = elements.get(i)?;
                let offset = usize::try_from(offset).ok()?;
                write(child, bytes.get_mut(offset..)?)?;
            }
            return Some(());
        }
    };
    bytes.copy_from_slice(bits.to_le_bytes().get(..size)?);
    Some(())
}
