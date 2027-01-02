//! Decode the firmware board revision and the BCM2712 product ID.
#![forbid(unsafe_code)]

use core::ffi::CStr;
use core::slice::IterMut;

pub(crate) const MIN_PRODUCT_NAME_CAPACITY: u32 = 32;

pub(crate) struct BoardRevision(u32);

/// Select the smaller D0 pin controller from the model and PCB fields.
/// Like platform.hpp, this also accepts a revision without the new-format bit.
pub(crate) fn is_d0(revision: u32) -> bool {
    match (revision >> 4) & 0xff {
        0x17 => revision & 0xf != 0, // Pi 5 revision 1.1 and later
        0x18..=0x1a => true,         // CM5, Pi 500 and CM5 Lite
        _ => false,
    }
}

// Inlining the literal prefixes turns some copies into calls to the target's
// memcpy, which clobbers XNU's reserved x18. Keep a single bounded byte loop.
#[inline(never)]
fn append(remaining: &mut IterMut<'_, u8>, text: &[u8]) {
    let available = remaining.len().saturating_sub(1);
    for (&byte, slot) in text.iter().take(available).zip(remaining) {
        *slot = byte;
    }
}

impl BoardRevision {
    pub(crate) fn decode(revision: u32) -> Option<Self> {
        // Only new-style revision codes carry the model and processor fields.
        (revision & (1 << 23) != 0).then_some(Self(revision))
    }

    fn board_type(&self) -> u8 {
        ((self.0 >> 4) & 0xff) as u8
    }

    // Both keyboards use type 0x19. Only the 500+ ships with 16 GB.
    fn is_500_plus(&self) -> bool {
        self.board_type() == 0x19 && (self.0 >> 20) & 7 == 6
    }

    // About This Mac displays the model and parenthesized revision separately.
    pub(crate) fn format_product_name(&self, output: &mut [u8]) {
        let mut remaining = output.iter_mut();
        match self.board_type() {
            0x17 => append(&mut remaining, b"Raspberry Pi 5 (Model B, Rev 1."),
            0x18 => append(&mut remaining, b"Raspberry Pi CM5 (eMMC, Rev 1."),
            0x19 if self.is_500_plus() => append(&mut remaining, b"Raspberry Pi 500+ (Rev 1."),
            0x19 => append(&mut remaining, b"Raspberry Pi 500 (Rev 1."),
            0x1a => append(&mut remaining, b"Raspberry Pi CM5 (Lite, Rev 1."),
            board => {
                const HEX: &[u8; 16] = b"0123456789abcdef";
                append(&mut remaining, b"Raspberry Pi (Board 0x");
                let digits = [HEX[usize::from(board >> 4)], HEX[usize::from(board & 0xf)]];
                append(&mut remaining, &digits);
                append(&mut remaining, b", Rev 1.");
            }
        }
        let pcb_revision = (self.0 & 0xf) as u8;
        if pcb_revision >= 10 {
            append(&mut remaining, b"1");
        }
        append(&mut remaining, &[b'0' + pcb_revision % 10, b')']);
        if let Some(terminator) = remaining.next() {
            *terminator = 0;
        }
    }

    pub(crate) fn decode_soc_name(&self) -> Option<&'static CStr> {
        match (self.0 >> 12) & 0xf {
            0 => Some(c"Broadcom BCM2835"),
            1 => Some(c"Broadcom BCM2836"),
            2 => Some(c"Broadcom BCM2837"),
            3 => Some(c"Broadcom BCM2711"),
            4 => Some(c"Broadcom BCM2712"),
            _ => None,
        }
    }

    // MobileGestalt reads the last word. PectinTypes.bundle selects the board
    // picture by type, with bit 8 distinguishing the 500+.
    pub(crate) fn format_housing_color(&self) -> [u32; 4] {
        let mut color = u32::from(self.board_type());
        if self.is_500_plus() {
            color |= 0x100;
        }
        [0, 0, 0, color]
    }
}

// Broadcom and Apple number steppings alike. 0x21 is C1 and 0x30 is D0.
pub(crate) fn decode_chip_revision(product_id: u32) -> Option<u32> {
    (product_id >> 16 == 0x2712).then_some(product_id & 0xff)
}

#[cfg(test)]
mod tests;
