//! Program-scope AIR constants become little-endian words in a private
//! array. LLVM supplies the original layout, including aggregate padding.

use crate::llvm::ir::constants::{Constant, Data, half_bits};

pub(crate) fn words(size: u64) -> u32 {
    // The translator uses an unsigned word count. Retain its narrowing
    // before the limit check and verify the full byte extent when writing.
    let words = (size.wrapping_add(3) / 4) as u32;
    if words <= 4096 { words } else { 0 }
}

pub(crate) fn write(value: Constant<'_>, bytes: &mut [u8]) -> Option<()> {
    let size = usize::try_from(value.size()).ok()?;
    let bytes = bytes.get_mut(..size)?;
    let bits = match value.data()? {
        // calloc zeroes all padding, null pointers, undef and poison.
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
