//! HDR10 metadata and fixed-point pointer colors from hdr.hpp.
use crate::scanout::Light;

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct Sink {
    pub pq: bool,
    pub metadata: bool,
    pub ten_bits: bool,
    pub wide: bool,
    pub peak: u8,
    pub average: u8,
    pub darkest: u8,
}

impl Sink {
    pub fn ready(&self) -> bool {
        self.pq && self.metadata && self.ten_bits && self.wide
    }

    pub fn peak_code(&self) -> u8 {
        // Use the code for 1000 nits when no peak was reported.
        if self.peak == 0 { 138 } else { self.peak }
    }

    pub fn read(&mut self, cta: &[u8; 128]) {
        if cta[1] < 3 || cta[2] > 127 {
            return;
        }
        let Some(mut data) = cta.get(4..usize::from(cta[2])) else {
            return;
        };
        while let [header, rest @ ..] = data {
            let Some((payload, next)) = rest.split_at_checked(usize::from(header & 31)) else {
                return;
            };
            data = next;
            match (header >> 5, payload) {
                (3, [3, 12, 0, _, _, depth, ..]) => self.ten_bits = depth & 0x10 != 0,
                (7, [5, primaries, ..]) => self.wide = primaries & 0x80 != 0,
                (7, [6, eotf, kind, light @ ..]) => {
                    self.pq = eotf & 4 != 0;
                    self.metadata = kind & 1 != 0;
                    self.peak = light.first().copied().unwrap_or(0);
                    self.average = light.get(1).copied().unwrap_or(0);
                    self.darkest = light.get(2).copied().unwrap_or(0);
                }
                _ => {}
            }
        }
    }
}

pub fn nits(code: u8) -> u32 {
    let part = u32::from(code & 31);
    ((50 * (4096 + 84 * part + 11 * part * part / 8)) << (code >> 5)) >> 12
}

pub fn infoframe(peak: u8, words: &mut [u32; 9]) {
    let brightest = nits(peak) as u16;
    let values = [
        35400, 14600, 8500, 39850, 6550, 2300, 15635, 16450, brightest, 0, brightest, 0,
    ];
    let mut bytes = [0u8; 35];
    bytes[..6].copy_from_slice(&[0x87, 1, 26, 0, 2, 0]);
    for (pair, value) in bytes[6..].as_chunks_mut::<2>().0.iter_mut().zip(values) {
        pair.copy_from_slice(&value.to_le_bytes());
    }
    bytes[3] = bytes.iter().fold(0u8, |sum, &byte| sum.wrapping_sub(byte));
    // The packet RAM stores each seven-byte group as a 24-bit and a 32-bit word.
    for (pair, group) in words.chunks_mut(2).zip(bytes.as_chunks::<7>().0) {
        let [a, b, c, d, e, f, g] = *group;
        if let [first, rest @ ..] = pair {
            *first = u32::from_le_bytes([a, b, c, 0]);
            if let [second] = rest {
                *second = u32::from_le_bytes([d, e, f, g]);
            }
        }
    }
}

// The original compile-time approximation keeps both tables independent of
// the host math library. No floating-point code runs in the kernel.
const fn power(x: f64, y: f64) -> f64 {
    const fn log(mut x: f64) -> f64 {
        let mut sum = 0.0;
        while x > 1.4 {
            x /= 2.0;
            sum += core::f64::consts::LN_2;
        }
        while x < 0.7 {
            x *= 2.0;
            sum -= core::f64::consts::LN_2;
        }
        let z = (x - 1.0) / (x + 1.0);
        let sq = z * z;
        sum + 2.0 * z * (1.0 + sq * (1.0 / 3.0 + sq * (1.0 / 5.0 + sq * (1.0 / 7.0 + sq / 9.0))))
    }
    if x <= 0.0 {
        return 0.0;
    }
    let mut scaled = y * log(x);
    let mut halvings = 0;
    while scaled > 0.01 || scaled < -0.01 {
        scaled /= 2.0;
        halvings += 1;
    }
    let mut sum = 1.0 + scaled * (1.0 + scaled / 2.0 * (1.0 + scaled / 3.0 * (1.0 + scaled / 4.0)));
    while halvings > 0 {
        sum *= sum;
        halvings -= 1;
    }
    sum
}

static LIGHT: [u16; 256] = {
    let mut table = [0; 256];
    let mut i = 0;
    while i < table.len() {
        let v = i as f64 / 255.0;
        let light = if v > 0.04045 {
            power((v + 0.055) / 1.055, 2.4)
        } else {
            v / 12.92
        };
        table[i] = (65535.0 * light + 0.5) as u16;
        i += 1;
    }
    table
};

static PQ: [u8; 30 * 16] = {
    let mut table = [0; 30 * 16];
    let mut i = 0;
    while i < table.len() {
        let nits = (1u32 << (i / 16)) as f64 * (1.0 + ((i % 16) as f64 + 0.5) / 16.0) / 65535.0;
        let y = power(
            if nits < 10000.0 { nits / 10000.0 } else { 1.0 },
            0.1593017578125,
        );
        table[i] = (255.0 * power((0.8359375 + 18.8515625 * y) / (1.0 + 18.6875 * y), 78.84375)
            + 0.5) as u8;
        i += 1;
    }
    table
};

fn pq(light: u32) -> u32 {
    if light == 0 {
        return 0;
    }
    let octave = 31 - light.leading_zeros();
    let step = if octave > 4 {
        light >> (octave - 4)
    } else {
        light << (4 - octave)
    };
    u32::from(
        PQ.get((octave * 16 + (step & 15)) as usize)
            .copied()
            .unwrap_or(255),
    )
}

fn lights(pixel: u32, tint: &Light) -> [u32; 3] {
    [16, 8, 0].map(|shift| {
        let code = tint.tone((pixel >> shift) & 255u32) as u8;
        u32::from(LIGHT[usize::from(code)])
    })
}

pub fn pointer(bgra: u32, white: u32, tint: &Light) -> u32 {
    const BT2020: [[u64; 3]; 3] = [
        [41115, 21580, 2841],
        [4529, 60261, 746],
        [1074, 5768, 58694],
    ];
    let [r, g, b] = lights(bgra, tint).map(u64::from);
    let through = pq(u32::from(LIGHT[(255 - (bgra >> 24)) as usize]).wrapping_mul(white));
    let alpha = 255
        - (through * 255)
            .checked_div(pq(65535u32.wrapping_mul(white)))
            .unwrap_or(0);
    let mut light = BT2020.map(|[x, y, z]| ((r * x + g * y + b * z) >> 16) as u32);
    tint.apply(&mut light);
    light.into_iter().fold(alpha, |pixel, part| {
        pixel << 8 | pq(part.wrapping_mul(white))
    })
}

pub fn sdr_pointer(bgra: u32, tint: &Light) -> u32 {
    if !tint.on {
        return bgra;
    }
    let mut light = lights(bgra, tint);
    tint.apply(&mut light);
    let mut pixel = bgra >> 24;
    for part in light {
        let mut code = 0u8;
        let mut step = 128;
        while step > 0 {
            let next = code | step;
            if u32::from(LIGHT[usize::from(next)]) <= part {
                code = next;
            }
            step >>= 1;
        }
        let i = usize::from(code);
        if code < 255 && u32::from(LIGHT[i + 1]) - part < part - u32::from(LIGHT[i]) {
            code += 1;
        }
        pixel = pixel << 8 | u32::from(code);
    }
    pixel
}
