//! Cortex-A76 instruction selection from kernel/translation/a76.h at 9c4c52b.
//! Adapted from Cam396's Project Malum for 26B131.
//! See ACKNOWLEDGMENTS.md and third_party/licenses/cam396.txt.

#![no_std]
#![forbid(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

const NOP: u32 = 0xd503_201f;
const MOVE_ZERO: u32 = 0xaa1f_03e0;

#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Space {
    Application,
    KernelImage,
}

impl Space {
    /// Select the replacement for one instruction, preserving all other words.
    pub fn instruction(self, word: u32) -> u32 {
        match word >> 24 {
            0xd5 => self.system(word),
            0xd6 if self == Self::KernelImage && word & !0x400 == 0xd69f_0bff => 0xd69f_03e0,
            0xd6 | 0xd7 => {
                if word & 0xffff_fbff == 0xd65f_0bff {
                    0xd65f_03c0
                } else if word & 0xffdf_f81f == 0xd61f_081f || word & 0xffdf_f800 == 0xd71f_0800 {
                    // Preserve Rn and the bit distinguishing calls from jumps.
                    0xd61f_0000 | (word & 0x0020_03e0)
                } else {
                    word
                }
            }
            0xda if word & 0xffff_c000 == 0xdac1_0000 || word & 0xffff_f800 == 0xdac1_4000 => NOP,
            0x9a if word & 0xffe0_fc00 == 0x9ac0_3000 => MOVE_ZERO | (word & 31),
            _ => word,
        }
    }

    fn system(self, word: u32) -> u32 {
        match word {
            0xd503_30ff => 0xd503_3fdf,
            // Only DIT and TCO immediate. SSBS immediate and DAIF stay native.
            _ if matches!(word & 0xffff_f0ff, 0xd503_405f | 0xd503_409f) => NOP,
            // Register forms of DIT, SSBS and TCO.
            _ if word & 0xffff_ffe0 == 0xd51b_42a0 || word & 0xffff_ffc0 == 0xd51b_42c0 => NOP,
            _ if word & 0xffff_ffe0 == 0xd53b_42a0 || word & 0xffff_ffc0 == 0xd53b_42c0 => {
                MOVE_ZERO | (word & 31)
            }
            _ => match self {
                Self::Application if matches!(word & !31, 0xd53b_e0c0 | 0xd53b_e0a0) => {
                    word & !0x80
                }
                Self::KernelImage if word >> 12 == 0xd5088 => match (word >> 8) & 15 {
                    6 => 0xd508_871f, // Local range stays local (TLBI VMALLE1).
                    3 | 7 => word,
                    _ => 0xd508_831f,
                },
                _ => word,
            },
        }
    }
}
