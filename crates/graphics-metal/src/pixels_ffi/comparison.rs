//! Component checks used only by tests/graphics/test_pixels.c.
use crate::pixels;

// SAFETY: Sole comparison archive entry for a scalar half encoding.
#[unsafe(no_mangle)]
extern "C" fn pectin_half_byte(value: u16) -> u32 {
    pixels::half_byte(value)
}

// SAFETY: Sole comparison archive entry for a scalar channel.
#[unsafe(no_mangle)]
extern "C" fn pectin_byte_half(value: u8) -> u16 {
    pixels::byte_half(value)
}

// SAFETY: Sole comparison archive entry for an XR channel.
#[unsafe(no_mangle)]
extern "C" fn pectin_xr_byte(bits: u32) -> u32 {
    pixels::xr_byte(bits)
}

// SAFETY: Sole comparison archive entry for a scalar channel.
#[unsafe(no_mangle)]
extern "C" fn pectin_byte_xr(bits: u32) -> u32 {
    pixels::byte_xr(bits)
}
