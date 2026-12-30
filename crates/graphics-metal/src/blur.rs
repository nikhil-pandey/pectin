//! QuartzCore blur taps, exposure and glass face parameters.
#![forbid(unsafe_code)]

use crate::math_ffi::finite;
use crate::vertex::half;

const NARROW3: i32 = 1;
const DS6: i32 = 2;
const DS8: i32 = 3;
const DSB2: i32 = 4;
const DSB4: i32 = 5;

pub(crate) struct Layout {
    kind: i32,
    pub(crate) offsets: usize,
    pub(crate) weights: usize,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Blur {
    pub(crate) taps: i32,
    pub(crate) symmetry: i32,
    pub(crate) divide_alpha: bool,
    pub(crate) valid: bool,
}

impl Layout {
    pub(crate) fn new(kind: i32) -> Self {
        // Counts are float2 offset pairs and half weights. The eight-tap
        // shader takes no weights from its uniform.
        let (offsets, weights) = match kind {
            NARROW3 => (4, 1),
            DS6 => (3, 3),
            DS8 => (4, 0),
            DSB2 => (3, 4),
            DSB4 => (6, 7),
            _ => (4, 4),
        };
        Self {
            kind,
            offsets,
            weights,
        }
    }

    pub(crate) fn narrow(&self) -> bool {
        self.kind == NARROW3
    }

    pub(crate) fn bytes(&self) -> usize {
        if self.narrow() { 82 } else { 80 }
    }

    pub(crate) fn decode(
        self,
        pairs: &[u8],
        weights: &[u8],
        divide: u16,
        offsets: &mut [f32; 16],
        out: &mut [f32; 8],
    ) -> Blur {
        offsets.fill(0.0);
        out.fill(0.0);
        let mirrored_center = matches!(self.kind, DSB2 | DSB4);
        let first = usize::from(mirrored_center);
        let active = &mut offsets[2 * first..][..2 * self.offsets];
        for (dst, &word) in active.iter_mut().zip(pairs.as_chunks::<4>().0) {
            *dst = f32::from_ne_bytes(word);
        }
        for (dst, &word) in out.iter_mut().zip(weights.as_chunks::<2>().0) {
            *dst = half(u16::from_ne_bytes(word), false);
        }
        let valid = active
            .iter()
            .chain(&out[..self.weights])
            .copied()
            .all(finite);
        if mirrored_center {
            // The shader samples both signs of each offset. Split the
            // centre tap between the two samples at zero.
            out[0] *= 0.5;
        } else if self.kind == DS8 {
            out[..self.offsets].fill(0.0625);
        } else if self.narrow() {
            let shared = out[0];
            out[..self.offsets].fill(shared);
        }
        Blur {
            taps: (self.offsets + first) as i32,
            symmetry: match self.kind {
                DS6 | DSB2 | DSB4 => 1,
                DS8 => 2,
                _ => 0,
            },
            divide_alpha: self.narrow() && half(divide, false) != 0.0,
            valid,
        }
    }
}

pub(crate) fn scale(value: f32, default: f32) -> f32 {
    if value > 0.0 && value < 16.0 {
        value
    } else {
        default
    }
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Glass {
    pub(crate) opacity: f32,
    pub(crate) complement: f32,
    pub(crate) valid: bool,
}

pub(crate) fn glass(words: [u16; 12], opacity: u16, matrix: &mut [f32; 12]) -> Glass {
    *matrix = words.map(|word| half(word, false));
    let opacity = half(opacity, false);
    let valid = matrix.iter().all(|v| (-8.0..=8.0).contains(v)) && (0.0..=1.0).contains(&opacity);
    Glass {
        opacity,
        valid,
        ..Glass::default()
    }
}
