//! Tile formats and clear words from Pectin's job_reference.inc at da5541d7,
//! adapted from Mesa 26.3.2 v3dvx_formats.c, v3dvx_device.c and v3d_packet.xml.
//! See third_party/licenses/mesa.txt.
use super::super::layout::binary16;

// SAFETY: job_packets.h exposes Mesa's inline reference directly. It
// reads three floats synchronously and retains no pointer.
unsafe extern "C" {
    safe static pectin_mesa_rgb9e5: extern "C" fn(&[f32; 3]) -> u32;
}

pub(super) fn image(format: u32) -> u32 {
    // V3D71_Output_Image_Format in native mf_format order. Compressed
    // textures are skipped between RGBA8_SNORM and RGB9E5.
    #[rustfmt::skip]
    const IMAGES: [u32; 52] = [
        27, 27, 17, 18, 36, 40, 43, 42, 19, 20,
        9, 10, 11, 30, 29, 3, 0, 0, 25, 17,
        3, 44, 8, 7, 6, 4, 45, 33, 35, 32,
        34, 31, 26, 23, 22, 24, 21, 14, 16, 13,
        15, 12, 2, 26, 25, 24, 23, 22, 21, 33,
        32, 31,
    ];
    if format == 58 {
        17
    } else {
        IMAGES[format as usize]
    }
}

pub(super) fn class(format: u32) -> u32 {
    match format {
        10 | 40 | 41 => 2,
        3 | 11 | 15..=17 | 20 | 22 | 35 | 36 | 38 | 39 | 42 | 45 | 48 => 1,
        _ => 0,
    }
}

pub(super) fn clamp(format: u32) -> u32 {
    match format {
        46..=48 => 1,
        37 | 39 | 41 => 2,
        2 | 19 | 38 | 40 | 58 => 6,
        3 | 8 | 9 => 9,
        10..=12 => 10,
        27 | 29 | 31 | 49..=51 => 16,
        33 | 34 | 36 => 17,
        4 | 28 | 30 => 20,
        18 | 32 | 35 | 42..=45 => 21,
        15..=17 | 20 => 24,
        22 => 25,
        _ => 8,
    }
}

pub(super) fn clear(format: u32, color: [f64; 4]) -> [u32; 4] {
    let mut words = [0; 4];
    let mode = clamp(format);
    let count = 1 << class(format);
    if format == 19 {
        for &channel in &color[..3] {
            // The C reference contracts the multiply-add on ARM64 only.
            #[cfg(target_arch = "aarch64")]
            let code = channel.mul_add(510.0, 384.0);
            #[cfg(not(target_arch = "aarch64"))]
            let code = channel * 510.0 + 384.0;
            words[0] = (words[0] << 10) | (code.clamp(0.0, 1023.0) + 0.5) as u32;
        }
    } else if format == 58 {
        words[0] = pectin_mesa_rgb9e5(&[color[0] as f32, color[1] as f32, color[2] as f32]);
    } else if mode == 8 {
        words[0] = u32::from_le_bytes(color.map(|v| (v.clamp(0.0, 1.0) * 255.0 + 0.5) as u8));
    } else if matches!(mode, 9 | 24 | 25) {
        for (index, value) in color.into_iter().enumerate() {
            let channel = match mode {
                24 => (value as f32).clamp(0.0, 1.0),
                25 => (value as f32).max(0.0),
                _ => value as f32,
            };
            words[index / 2] |= u32::from(binary16(channel)) << ((index % 2) * 16);
        }
    } else if mode == 10 {
        for i in 0..count {
            words[i] = (color[i] as f32).to_bits();
        }
    } else {
        let signed = matches!(mode, 1 | 2 | 16 | 17);
        let width = match mode {
            16 | 20 => 8,
            1 | 17 | 21 => 16,
            _ => 32,
        };
        let normalized = (43..=51).contains(&format);
        for (i, value) in color.into_iter().enumerate().take(32 * count / width) {
            let bits = if format == 42 {
                if i == 3 { 2 } else { 10 }
            } else {
                width
            };
            let max = ((1u64 << (bits - usize::from(signed))) - 1) as f64;
            let min = if !signed {
                0.0
            } else if normalized {
                -max
            } else {
                -max - 1.0
            };
            let value = if normalized {
                (value * max).round()
            } else {
                value
            };
            let integer = value.clamp(min, max) as i64 as u32;
            words[i * width / 32] |= (integer & (u32::MAX >> (32 - width))) << (i * width % 32);
        }
    }
    words
}
