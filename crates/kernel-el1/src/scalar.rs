//! Emulated scalar accesses from kernel/translation/scalar.h at 3d268fa.
//! See ACKNOWLEDGMENTS.md and third_party/licenses/cam396.txt.

// PAR_EL1 supplies the physical address above bit 11 even with 16 KiB pages.
// Resolve every required 4 KiB span before touching data in either one.
// Each transfer receives the resolved span, byte offset, access size and
// word. Widths are 1, 2, 4 and 8 bytes, in little-endian order.
pub fn access<Span: Copy, Error>(
    address: u64,
    width: u32,
    store: bool,
    value: &mut u64,
    mut resolve: impl FnMut(u64) -> Result<Span, Error>,
    mut transfer: impl FnMut(Span, u32, u32, &mut u64),
) -> Result<(), Error> {
    let first = resolve(address)?;
    if address & u64::from(width - 1) == 0 {
        transfer(first, 0, width, value);
        return Ok(());
    }

    let split = 4096 - (address as u32 & 4095);
    let second = if split < width {
        resolve(address.wrapping_add(u64::from(split)))?
    } else {
        first
    };
    let mut result = 0;
    for index in 0..width {
        let (span, offset) = if index < split {
            (first, index)
        } else {
            (second, index - split)
        };
        let shift = index * 8;
        let mut byte = (*value >> shift) & 255;
        transfer(span, offset, 1, &mut byte);
        result |= byte << shift;
    }
    if !store {
        *value = result;
    }
    Ok(())
}

#[cfg(test)]
mod tests;
