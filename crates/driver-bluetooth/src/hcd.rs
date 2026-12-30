//! The /chosen/pi5-bluetooth-hcd property and the CYW43455 records it describes.
#![forbid(unsafe_code)]

use pectin_kernel_io_pages::IoPages;
use pectin_platform_firmware::radio;

pub fn valid_descriptor(data: &[u8], address: u32, size: u32, crc32: u32) -> bool {
    if data.len() != 24 {
        return false;
    }
    // Both 64-bit fields must have zero high words. The final word is reserved.
    let (words, _) = data.as_chunks::<4>();
    words
        .iter()
        .copied()
        .map(u32::from_le_bytes)
        .eq([address, 0, size, 0, crc32, 0])
}

/// Only trusted boot constants and the descriptor verdict survive release of
/// the property. No controller or property bytes choose the physical range.
#[repr(C)]
pub(crate) struct Reservation {
    pub(crate) address: u32,
    pub(crate) size: u32,
    pub(crate) crc32: u32,
    pub(crate) valid: bool,
    pub(crate) page_mask: u64,
}

impl Reservation {
    pub(crate) fn verify(
        &self,
        map: impl FnOnce(&IoPages, usize) -> bool,
        read: impl FnMut(u32) -> u32,
    ) -> Option<u32> {
        if !self.valid {
            return None;
        }
        let bytes = self.size as usize;
        let pages = IoPages::covering(self.address.into(), bytes, self.page_mask);
        if !map(&pages, bytes) {
            return None;
        }
        // The final aligned word includes Stage 1 padding. Only the
        // advertised number of bytes contribute to the checksum.
        let observed = radio::firmware_crc32(read, self.size);
        (observed == self.crc32).then_some(observed)
    }
}

pub struct Record {
    pub opcode: u16,
    pub length: u8,
    pub truncated: bool,
}

/// The aligned reader has copied the header. Count it in the remaining bytes
/// before allowing the reader to fetch the command parameters.
pub fn record(header: &[u8; 3], remaining: u32) -> Record {
    let [low, high, length] = *header;
    Record {
        opcode: u16::from_le_bytes([low, high]),
        length,
        truncated: 3 + u32::from(length) > remaining,
    }
}

#[cfg(test)]
mod tests;
