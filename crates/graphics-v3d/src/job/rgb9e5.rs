//! Shared-exponent clear words, adapted from Mesa 26.3.2
//! src/util/format_rgb9e5.h (EXT_texture_shared_exponent).
//! Preserve the bitwise clamps, exponent carry and round-up ties.
//! SPDX-License-Identifier: MIT.

/*
 * Copyright (C) 2011 Marek Olšák <maraeo@gmail.com>
 *
 * Permission is hereby granted, free of charge, to any person obtaining a
 * copy of this software and associated documentation files (the "Software"),
 * to deal in the Software without restriction, including without limitation
 * the rights to use, copy, modify, merge, publish, distribute, sublicense,
 * and/or sell copies of the Software, and to permit persons to whom the
 * Software is furnished to do so, subject to the following conditions:
 *
 * The above copyright notice and this permission notice (including the next
 * paragraph) shall be included in all copies or substantial portions of the
 * Software.
 *
 * THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR
 * IMPLIED, INCLUDING BUT NOT LIMITED TO THE WARRANTIES OF MERCHANTABILITY,
 * FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT.  IN NO EVENT SHALL
 * THE AUTHORS OR COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER
 * LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR OTHERWISE, ARISING
 * FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER
 * DEALINGS IN THE SOFTWARE.
 */

fn clamp(value: f32) -> u32 {
    // Unsigned order rejects every negative and every NaN. Positive
    // infinity saturates at the maximum finite RGB9E5 channel.
    let bits = value.to_bits();
    if bits > f32::INFINITY.to_bits() {
        0
    } else {
        bits.min(65_408.0_f32.to_bits())
    }
}

pub(super) fn pack(rgb: [f32; 3]) -> u32 {
    let channels = rgb.map(clamp);
    let [red, green, blue] = channels;
    let largest = red.max(green).max(blue);
    // Add the first discarded bit before selecting the shared exponent.
    // A carry increments the exponent when a channel would round to 512.
    let rounded = largest + (largest & (1 << (23 - 9)));
    const BIAS: u32 = 15;
    const MIN_EXPONENT: u32 = 127 - BIAS - 1;
    let exponent = (rounded >> 23).max(MIN_EXPONENT) - MIN_EXPONENT;
    debug_assert!(exponent <= 31);

    // Keep one extra bit in the scaled integer and add that bit back
    // after shifting. This rounds exact halves upward.
    let scale = f32::from_bits((127 + BIAS + 9 + 1 - exponent) << 23);
    let [r, g, b] = channels.map(|bits| {
        let scaled = (f32::from_bits(bits) * scale) as i32;
        let channel = (scaled & 1) + (scaled >> 1);
        debug_assert!((0..=511).contains(&channel));
        channel as u32
    });
    (exponent << 27) | (b << 18) | (g << 9) | r
}
