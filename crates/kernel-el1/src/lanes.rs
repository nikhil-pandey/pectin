//! Integer vector emulation from kernel/translation/lanes.h at 15eaedfa.
//! Retains the EL1 port's credit to Cam396's Project Malum. See
//! ACKNOWLEDGMENTS.md and third_party/licenses/cam396.txt.
//!
//! The exception handler has no live SIMD state. Vector element zero is
//! the low half of the saved register.
#![forbid(unsafe_code)]

use crate::float::Vector;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum VectorOp {
    XorThree,
    BitClearXor,
    RotateXor,
    XorRotate,
    HashFirst,
    HashSecond,
    ScheduleFirst,
    ScheduleSecond,
}

impl VectorOp {
    pub fn decode(word: u32) -> Option<Self> {
        match word & 0xffe0_0000 {
            0xce00_0000 if word & 0x8000 == 0 => Some(Self::XorThree),
            0xce20_0000 if word & 0x8000 == 0 => Some(Self::BitClearXor),
            0xce60_0000 => match word & 0xfc00 {
                0x8000 => Some(Self::HashFirst),
                0x8400 => Some(Self::HashSecond),
                0x8800 => Some(Self::ScheduleSecond),
                0x8c00 => Some(Self::RotateXor),
                _ => None,
            },
            0xce80_0000 => Some(Self::XorRotate),
            0xcec0_0000 if word & 0x001f_fc00 == 0x8000 => Some(Self::ScheduleFirst),
            _ => None,
        }
    }

    pub fn third_register(self, word: u32) -> Option<u32> {
        match self {
            Self::XorThree | Self::BitClearXor => Some(word >> 10),
            Self::RotateXor | Self::XorRotate => None,
            _ => Some(word), // Whole-register operations read the old destination.
        }
    }

    pub fn result(self, n: Vector, m: Vector, a: Vector, shift: u32) -> Vector {
        match self {
            Self::XorThree => [n[0] ^ a[0] ^ m[0], n[1] ^ a[1] ^ m[1]],
            Self::BitClearXor => [(m[0] & !a[0]) ^ n[0], (m[1] & !a[1]) ^ n[1]],
            Self::RotateXor => [m[0].rotate_left(1) ^ n[0], m[1].rotate_left(1) ^ n[1]],
            Self::XorRotate => [
                (n[0] ^ m[0]).rotate_right(shift & 63),
                (n[1] ^ m[1]).rotate_right(shift & 63),
            ],
            Self::HashFirst => {
                let high = hash_first(m[1], n[0], n[1], a[1]);
                [hash_first(high.wrapping_add(m[0]), m[1], n[0], a[0]), high]
            }
            Self::HashSecond => {
                let high = hash_second(m[0], n[0], m[1], a[1]);
                [hash_second(high, m[0], m[1], a[0]), high]
            }
            Self::ScheduleFirst => {
                let update = |x: u64| x.rotate_right(1) ^ x.rotate_right(8) ^ (x >> 7);
                [
                    a[0].wrapping_add(update(a[1])),
                    a[1].wrapping_add(update(n[0])),
                ]
            }
            Self::ScheduleSecond => {
                let update = |x: u64| x.rotate_right(19) ^ x.rotate_right(61) ^ (x >> 6);
                [
                    a[0].wrapping_add(update(n[0])).wrapping_add(m[0]),
                    a[1].wrapping_add(update(n[1])).wrapping_add(m[1]),
                ]
            }
        }
    }
}

fn hash_first(x: u64, y: u64, z: u64, d: u64) -> u64 {
    let choose = (x & y) ^ (!x & z);
    let rotated = x.rotate_right(14) ^ x.rotate_right(18) ^ x.rotate_right(41);
    choose.wrapping_add(rotated).wrapping_add(d)
}

fn hash_second(x: u64, y: u64, z: u64, d: u64) -> u64 {
    let majority = (y & z) ^ (y & x) ^ (z & x);
    let rotated = x.rotate_right(28) ^ x.rotate_right(34) ^ x.rotate_right(39);
    majority.wrapping_add(rotated).wrapping_add(d)
}
