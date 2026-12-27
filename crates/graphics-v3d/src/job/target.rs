//! Tile-buffer formats and clear colors. Adapted from mfv3d_job.c and
//! Mesa 26.3.2 v3dvx_formats.c, v3dvx_device.c and v3d_packet.xml.
//! See third_party/licenses/mesa.txt.

use super::format::*;
use super::setup::bpp_class;

// V3D71_Output_Image_Format, including the integer backing stores used by
// shaders that implement blending for normalized and packed formats.
pub(super) fn image_format(format: u32) -> u8 {
    match format {
        RGBA8_SRGB | BGRA8_SRGB => 0,
        RGB10A2_UINT => 2,
        RGB10A2_UNORM | BGR10A2_UNORM => 3,
        RGB5A1 => 4,
        RGBA4 => 6,
        RGB565 => 7,
        RG11B10F => 8,
        RGBA32F => 9,
        RG32F => 10,
        R32F => 11,
        RGBA32_SINT => 12,
        RG32_SINT => 13,
        R32_SINT => 14,
        RGBA32_UINT => 15,
        RG32_UINT => 16,
        R32_UINT | BGR10_XR | RGB9E5 => 17,
        RGBA16F => 18,
        RG16F => 19,
        R16F => 20,
        RGBA16_SINT | RGBA16_SNORM => 21,
        RG16_SINT | RG16_SNORM => 22,
        R16_SINT | R16_SNORM => 23,
        RGBA16_UINT | RGBA16_UNORM => 24,
        RG16_UINT | RG16_UNORM => 25,
        R16_UINT | R16_UNORM => 26,
        RG8_UNORM => 29,
        R8_UNORM => 30,
        RGBA8_SINT | RGBA8_SNORM => 31,
        RG8_SINT | RG8_SNORM => 32,
        R8_SINT | R8_SNORM => 33,
        RGBA8_UINT => 34,
        RG8_UINT => 35,
        R8_UINT => 36,
        D32F => 40,
        D16 => 42,
        D24S8 => 43,
        S8 => 44,
        BGR5A1 => 45,
        _ => 27, // RGBA8
    }
}

// V3D71_Render_Target_Type_Clamp.
#[derive(Copy, Clone)]
#[repr(u8)]
enum Clamp {
    I16 = 1,
    I32 = 2,
    U8 = 4,
    U32 = 6,
    Unorm8 = 8,
    F16 = 9,
    F32 = 10,
    ClampedI8 = 16,
    ClampedI16 = 17,
    ClampedU8 = 20,
    ClampedU16 = 21,
    NormalizedF16 = 24,
    PositiveF16 = 25,
}

fn clamp(format: u32) -> Clamp {
    match format {
        R8_SINT | RG8_SINT | RGBA8_SINT | R8_SNORM | RG8_SNORM | RGBA8_SNORM => Clamp::ClampedI8,
        R8_UINT | RG8_UINT | RGBA8_UINT => Clamp::ClampedU8,
        R16_SINT | RG16_SINT | RGBA16_SINT => Clamp::ClampedI16,
        // The fragment shader writes snorm without sign extension.
        R16_SNORM | RG16_SNORM | RGBA16_SNORM => Clamp::I16,
        R16_UINT | RG16_UINT | RGBA16_UINT | R16_UNORM | RG16_UNORM | RGBA16_UNORM
        | RGB10A2_UINT => Clamp::ClampedU16,
        R32_SINT | RG32_SINT | RGBA32_SINT => Clamp::I32,
        R32_UINT | RG32_UINT | RGBA32_UINT | BGR10_XR | RGB9E5 => Clamp::U32,
        R32F | RG32F | RGBA32F => Clamp::F32,
        R16F | RG16F | RGBA16F => Clamp::F16,
        RG11B10F => Clamp::PositiveF16,
        BGR10A2_UNORM | RGB10A2_UNORM | RGBA8_SRGB | BGRA8_SRGB => Clamp::NormalizedF16,
        _ => Clamp::Unorm8,
    }
}

// IEEE binary16 with round-to-nearest-even and canonical signed NaNs.
pub(crate) fn half(value: f32) -> u16 {
    let bits = value.to_bits();
    let sign = ((bits >> 16) & 0x8000) as u16;
    let exponent = ((bits >> 23) & 0xff) as i32 - 112;
    let fraction = bits & 0x7f_ffff;
    if exponent >= 31 {
        return sign | if value.is_nan() { 0x7e00 } else { 0x7c00 };
    }
    if exponent < -10 {
        return sign;
    }
    let (mantissa, shift) = if exponent <= 0 {
        (fraction | 0x80_0000, 14 - exponent)
    } else {
        (((exponent as u32) << 23) | fraction, 13)
    };
    let retained = mantissa >> shift;
    let remainder = mantissa & ((1 << shift) - 1);
    let halfway = 1 << (shift - 1);
    let up = remainder > halfway || (remainder == halfway && retained & 1 != 0);
    sign | (retained as u16 + u16::from(up))
}

fn unorm8(color: [f64; 4]) -> u32 {
    // Scale in double precision. A float intermediate can turn 0.3f * 255 into a tie.
    u32::from_le_bytes(color.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8))
}

fn integer(value: f64, bits: u32, signed: bool, normalized: bool) -> u32 {
    let max = (1i64 << (bits - u32::from(signed))) - 1;
    let min = if !signed {
        0
    } else if normalized {
        -max
    } else {
        -max - 1
    };
    let value = if normalized {
        value * max as f64
    } else {
        value
    };
    if value.is_nan() || value <= min as f64 {
        return min as u32;
    }
    if value >= max as f64 {
        return max as u32;
    }
    let truncated = value as i64;
    if normalized {
        // C round() rounds halfway cases away from zero.
        let fraction = value - truncated as f64;
        return (truncated + i64::from(fraction >= 0.5) - i64::from(fraction <= -0.5)) as u32;
    }
    truncated as u32
}

// The native build chooses floating-point contraction and provides the
// Mesa RGB9E5 packer. Neither operation has pointer preconditions.
#[derive(Clone, Copy)]
pub(crate) struct ClearMath {
    pub xr_scale: extern "C" fn(f64) -> f64,
    pub rgb9e5: extern "C" fn(f32, f32, f32) -> u32,
}

pub(super) struct TargetConfig {
    pub class: u32,
    pub clamping: u8,
    pub clear: [u32; 4],
}

impl TargetConfig {
    pub(super) fn general(format: u32, color: [f64; 4], math: ClearMath) -> Self {
        let mode = clamp(format);
        let class = bpp_class(format);
        let mut words = [0; 4];
        match mode {
            Clamp::U32 if format == BGR10_XR => {
                // Keep the packed 30-bit code integral. XR has no alpha channel.
                for &channel in &color[..3] {
                    let code = (((math.xr_scale)(channel) + 0.5) as u32).min(1023);
                    words[0] = (words[0] << 10) | code;
                }
            }
            Clamp::U32 if format == RGB9E5 => {
                words[0] = (math.rgb9e5)(color[0] as f32, color[1] as f32, color[2] as f32);
            }
            Clamp::Unorm8 => words[0] = unorm8(color),
            Clamp::F32 => {
                for (word, channel) in words[..1 << class].iter_mut().zip(color) {
                    *word = (channel as f32).to_bits();
                }
            }
            Clamp::F16 | Clamp::NormalizedF16 | Clamp::PositiveF16 => {
                let values = color.map(|channel| {
                    let v = channel as f32;
                    let limited = match mode {
                        Clamp::F16 => v,
                        _ if v.is_nan() || v <= 0.0 => 0.0,
                        Clamp::NormalizedF16 => v.min(1.0),
                        _ => v,
                    };
                    u32::from(half(limited))
                });
                words[0] = values[0] | (values[1] << 16);
                words[1] = values[2] | (values[3] << 16);
            }
            _ => {
                let signed = matches!(
                    mode,
                    Clamp::ClampedI8 | Clamp::I16 | Clamp::ClampedI16 | Clamp::I32
                );
                let width = match mode {
                    Clamp::ClampedI8 | Clamp::ClampedU8 => 8,
                    Clamp::I16 | Clamp::ClampedI16 | Clamp::ClampedU16 => 16,
                    _ => 32,
                };
                let normalized = (R16_UNORM..=RGBA8_SNORM).contains(&format);
                for (i, channel) in color.into_iter().enumerate().take((32 << class) / width) {
                    // RGB10A2_UINT occupies four 16-bit channels in the tile buffer.
                    let bits = if format != RGB10A2_UINT {
                        width as u32
                    } else if i < 3 {
                        10
                    } else {
                        2
                    };
                    let code = integer(channel, bits, signed, normalized);
                    words[i * width / 32] |=
                        (code & (u32::MAX >> (32 - width))) << (i * width % 32);
                }
            }
        }
        Self {
            class,
            clamping: mode as u8,
            clear: words,
        }
    }

    pub(super) fn simple(format: u32, color: [f32; 4], math: ClearMath) -> Self {
        if format == BGR10A2_UNORM {
            return Self::general(format, color.map(f64::from), math);
        }
        // The compositor path clears half-float targets to zero.
        if format == RGBA16F {
            return Self {
                class: 1,
                clamping: Clamp::F16 as u8,
                clear: [0; 4],
            };
        }
        let mode = if format == R32_UINT {
            Clamp::U32
        } else {
            Clamp::Unorm8
        };
        Self {
            class: 0,
            clamping: mode as u8,
            clear: [unorm8(color.map(f64::from)), 0, 0, 0],
        }
    }

    pub(super) fn second(format: u32) -> Self {
        let mode = if format == R8_UINT {
            Clamp::U8
        } else {
            Clamp::Unorm8
        };
        Self {
            class: 0,
            clamping: mode as u8,
            clear: [0; 4],
        }
    }
}
