//! SAND10 unpacking from media/hevc/src/sand.c on the ARM64 video provider.
#![allow(
    unsafe_code,
    reason = "NEON loads and three-way interleaved stores use raw pointers"
)]

use core::arch::aarch64::*;
use core::mem::MaybeUninit;

/// Each little-endian word holds three 10-bit samples, placed high in x420.
#[inline]
pub(super) fn unpack(src: &[u8; 128], dst: &mut [MaybeUninit<u8>; 192]) {
    let inputs = src.as_chunks::<32>().0;
    let outputs = dst.as_chunks_mut::<48>().0;
    for (input, output) in inputs.iter().zip(outputs) {
        // SAFETY: ARM64 Linux and macOS have NEON. Two unaligned 16-byte loads
        // cover this input block. The unaligned interleaving store initializes
        // exactly 3 * 8 * 2 disjoint output bytes, including on a cropped row.
        unsafe {
            let a = vreinterpretq_u32_u8(vld1q_u8(input.as_ptr()));
            let b = vreinterpretq_u32_u8(vld1q_u8(input.as_ptr().add(16)));
            let high = vdupq_n_u16(0xffc0);
            let first = vuzp1q_u16(vreinterpretq_u16_u32(a), vreinterpretq_u16_u32(b));
            let second = vshrn_high_n_u32::<4>(vshrn_n_u32::<4>(a), b);
            let third = vshrn_high_n_u32::<14>(vshrn_n_u32::<14>(a), b);
            let samples = uint16x8x3_t(
                vshlq_n_u16::<6>(first),
                vandq_u16(second, high),
                vandq_u16(third, high),
            );
            vst3q_u16(output.as_mut_ptr().cast(), samples);
        }
    }
}
