//! Metal storage formats and CPU texel conversion from graphics/metal/pixels.h at 1082000a.
#![forbid(unsafe_code)]

use crate::transfer::BlockSize;

#[repr(C)]
pub(crate) struct Format {
    pub block: BlockSize,
    pub bytes: u8,
    pub pvrtc: bool,
    pub decoded: u8,
    pub texel: u8,
    pub readable: bool,
}

fn block(format: usize) -> BlockSize {
    const ASTC: [(u8, u8); 15] = [
        (4, 4),
        (5, 4),
        (5, 5),
        (6, 5),
        (6, 6),
        (1, 1),
        (8, 5),
        (8, 6),
        (8, 8),
        (10, 5),
        (10, 6),
        (10, 8),
        (10, 10),
        (12, 10),
        (12, 12),
    ];
    let (width, height) = match format {
        130..=135 | 140..=143 | 150..=153 | 170 | 172 | 174 | 176 | 178..=183 => (4, 4),
        160..=167 => (if format & 2 != 0 { 4 } else { 8 }, 4),
        186..=200 => ASTC[format - 186],
        204..=218 => ASTC[format - 204],
        _ => (1, 1),
    };
    BlockSize { width, height }
}

impl Format {
    pub fn new(format: usize) -> Self {
        let block = block(format);
        let pvrtc = (160..=167).contains(&format);
        // Byte widths refer to a stored block or to plane zero for Y'CbCr.
        let bytes = match format {
            1 | 10..=14 | 253 | 500 | 502 | 503 => 1,
            20 | 22..=25 | 30..=34 | 40..=43 | 240 | 241 | 250 | 501 | 505 | 543 | 562 => 2,
            103..=105 | 110 | 112..=115 | 260 | 552 | 553 => 8,
            130 | 131 | 140 | 141 | 160..=167 | 170 | 172 | 180..=183 => 8,
            123..=125 => 16,
            _ if block.width > 1 => 16,
            _ => 4,
        };
        let decoded = match format {
            150 | 151 => 115,
            152 => 70,
            153 => 71,
            _ => 0,
        };
        let texel = match format {
            _ if format < 160 || block.width == 1 => 0,
            170 => 20,
            172 => 22,
            174 => 60,
            176 => 62,
            160..=183 if format & 1 != 0 => 71,
            184..=203 => 71,
            _ => 70,
        };
        let readable = matches!(format,
            1 | 10 | 11 | 30 | 31 | 70 | 71 | 80 | 81 | 90 | 94 | 110 | 113..=115 | 550..=555);
        Self {
            block,
            bytes,
            pvrtc,
            decoded,
            texel,
            readable,
        }
    }

    pub fn same_block(&self, other: &Self) -> bool {
        self.block.width == other.block.width
            && self.block.height == other.block.height
            && self.pvrtc == other.pvrtc
    }
}

pub(crate) fn half_byte(h: u16) -> u32 {
    if h & 0x8000 != 0 {
        return 0;
    }
    if h >= 0x3c00 {
        return 255;
    }
    let shift = 25 - (h >> 10);
    let significand = 1024 + u32::from(h & 1023);
    (significand * 255 + (1 << (shift - 1))) >> shift
}

// Keep the intermediate RGBA16F mantissa truncated to ten bits.
pub(crate) fn byte_half(value: u8) -> u16 {
    match value {
        0 => 0,
        255 => 0x3c00,
        _ => {
            let bit = value.ilog2();
            let normalized = (u32::from(value) << (18 - bit)) / 255;
            (((7 + bit) << 10) | (normalized & 1023)) as u16
        }
    }
}

pub(crate) fn xr_byte(bits: u32) -> u32 {
    ((bits & 1023).saturating_sub(384) >> 1).min(255)
}

pub(crate) fn byte_xr(bits: u32) -> u32 {
    384 + 2 * (bits & 255)
}

fn swap_rb(color: u32) -> u32 {
    let [b, g, r, a] = color.to_le_bytes();
    u32::from_le_bytes([r, g, b, a])
}

#[derive(Clone, Copy)]
pub(crate) struct Pixel {
    pub format: usize,
    pub bytes: usize,
}

impl Pixel {
    pub fn new(format: usize) -> Self {
        Self {
            format,
            bytes: Format::new(format).bytes.into(),
        }
    }

    pub fn planar(self) -> bool {
        matches!(self.format, 550 | 551)
    }

    pub fn decode(self, raw: u64, mask: Option<u8>) -> u32 {
        let word = raw as u32;
        match self.bytes {
            1 => word * 0x01010101,
            2 => ((word & 255) * 0x010101) | ((word >> 8) << 24),
            8 => {
                let channels = core::array::from_fn(|index| {
                    let lane = (raw >> (16 * index)) as u16;
                    match self.format {
                        552 | 553 => xr_byte(u32::from(lane >> 6)) as u8,
                        115 => half_byte(lane) as u8,
                        _ => (lane >> 8) as u8,
                    }
                });
                let packed = u32::from_le_bytes(channels);
                if matches!(self.format, 552 | 553) {
                    packed
                } else {
                    swap_rb(packed)
                }
            }
            _ => match self.format {
                70 | 71 => swap_rb(word),
                90 | 94 => {
                    let packed = u32::from_le_bytes([
                        (word >> 2) as u8,
                        (word >> 12) as u8,
                        (word >> 22) as u8,
                        ((word >> 30) * 85) as u8,
                    ]);
                    if self.format == 90 {
                        swap_rb(packed)
                    } else {
                        packed
                    }
                }
                550 | 551 | 554 | 555 => {
                    let [b, g, r] = [word, word >> 10, word >> 20].map(|v| xr_byte(v) as u8);
                    let alpha = if self.planar() {
                        mask.unwrap_or(255)
                    } else {
                        255
                    };
                    if alpha == 0 || (self.planar() && mask.is_none() && b | g | r < 4) {
                        0
                    } else {
                        u32::from_le_bytes([b, g, r, alpha])
                    }
                }
                _ => word,
            },
        }
    }

    pub fn encode(self, color: u32) -> u64 {
        match self.bytes {
            1 => u64::from(color >> 24),
            2 => u64::from(color >> 16),
            8 => {
                let xr = matches!(self.format, 552 | 553);
                let packed = if xr { color } else { swap_rb(color) };
                let mut result = 0;
                for (i, c) in packed.to_le_bytes().into_iter().enumerate() {
                    let lane = match self.format {
                        552 | 553 => byte_xr(c.into()) << 6,
                        115 => byte_half(c).into(),
                        _ => u32::from(c) * 257,
                    };
                    result |= u64::from(lane) << (16 * i);
                }
                result
            }
            _ => u64::from(match self.format {
                70 | 71 => swap_rb(color),
                90 | 94 => {
                    let packed = if self.format == 90 {
                        swap_rb(color)
                    } else {
                        color
                    };
                    let mut word = (((packed >> 24) * 3 + 127) / 255) << 30;
                    for i in 0..3 {
                        let component = (packed >> (8 * i)) & 255;
                        word |= ((component * 1023 + 127) / 255) << (10 * i);
                    }
                    word
                }
                550 | 551 if color >> 24 == 0 => 0,
                550 | 551 | 554 | 555 => {
                    byte_xr(color) | byte_xr(color >> 8) << 10 | byte_xr(color >> 16) << 20
                }
                _ => color,
            }),
        }
    }
}

// Two disjoint lanes per accumulator. Round each weight independently,
// including the last tap when both coordinates name the same texel.
pub(crate) fn bilerp(pixels: [u32; 4], x: u32, y: u32) -> u32 {
    const MASK: u32 = 0x00ff00ff;
    let mut br = 0x00800080_u32;
    let mut ga = 0x00800080_u32;
    for (i, pixel) in pixels.into_iter().enumerate() {
        let wx = if i & 1 != 0 {
            x
        } else {
            256u32.wrapping_sub(x)
        };
        let wy = if i & 2 != 0 {
            y
        } else {
            256u32.wrapping_sub(y)
        };
        let weight = wx.wrapping_mul(wy) >> 8;
        br = br.wrapping_add((pixel & MASK).wrapping_mul(weight));
        ga = ga.wrapping_add(((pixel >> 8) & MASK).wrapping_mul(weight));
    }
    ((br >> 8) & MASK) | (ga & !MASK)
}
