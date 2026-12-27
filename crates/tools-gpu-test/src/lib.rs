//! GPU diagnostic for Pectin.

#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(any(test, panic = "unwind"))]
extern crate std;

// The final executable is linked by the native graphics build.
#[cfg(all(not(test), panic = "abort"))]
#[panic_handler]
#[allow(
    unsafe_code,
    reason = "libSystem supplies abort for the native diagnostic"
)]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: C's abort(void) takes no arguments and never returns.
    unsafe extern "C" {
        safe fn abort() -> !;
    }
    abort()
}

mod cli;
mod ffi;

fn texel(x: u32, y: u32) -> u32 {
    u32::from_le_bytes([x as u8, y as u8, (x ^ y) as u8, 255])
}

fn channel_difference(a: u32, b: u32) -> u32 {
    a.to_le_bytes()
        .into_iter()
        .zip(b.to_le_bytes())
        .fold(0, |worst, (a, b)| worst.max(a.abs_diff(b)))
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn reference_pixel_channels() {
        for y in 0..256 {
            for x in 0..256 {
                assert_eq!(texel(x, y), 0xff000000 | ((x ^ y) << 16) | (y << 8) | x);
                for shift in [0, 8, 16, 24] {
                    assert_eq!(channel_difference(x << shift, y << shift), x.abs_diff(y));
                }
            }
        }
    }
}
