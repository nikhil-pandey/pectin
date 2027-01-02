//! Instruction-mark and execution checks from tests/cpu/rosetta_hook.c at d3a24cc5.
use super::translate;
use pectin_kernel_el1::x86_operation;

#[cfg(target_arch = "aarch64")]
mod execution;

const FMOV_V31: u32 = 0x9e67_02df; // FMOV D31, X22 forces a marked instruction.
const NOP: u32 = 0xd503_201f;
const AXFLAG: u32 = 0xd500_405f;

// Match the original append limits in words. Marks get 512 words and
// execution uses the 1024-byte prefix of the executable mapping.
pub(super) struct Code<'a> {
    words: &'a mut [u32],
    len: usize,
}

impl Code<'_> {
    pub(super) fn history(&self) -> &[u32] {
        &self.words[..self.len]
    }

    pub(super) fn append(&mut self, word: u32) {
        self.words[self.len] = word;
        self.len += 1;
    }

    fn last_after(&mut self, before: &[u32], word: u32) -> u32 {
        self.len = 0;
        for &prior in before {
            self.append(prior);
        }
        translate(self, word);
        assert_eq!(self.len, before.len() + 1);
        self.words[before.len()]
    }

    fn marked(&mut self, word: u32) -> u32 {
        self.last_after(&[FMOV_V31], word)
    }
}

struct Random(u64);

impl Random {
    fn next(&mut self) -> u32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 16) as u32
    }
}

// Independent encoding masks from the native probe. The FP groups have no
// form with bit 31 set and comparisons have no such opcode.
fn expected(word: u32) -> u32 {
    let d = word & 31;
    let n = (word >> 5) & 31;
    let m = (word >> 16) & 31;
    let opcode = (word >> 15) & 63;
    if word & 0xffa0_0c00 == 0x1e20_0800 && (word >> 12) & 15 < 6 {
        return word | (1 << 31);
    }
    if word & 0xffa0_7c00 == 0x1e20_4000
        && d == n
        && d < 16
        && opcode < 16
        && (0xdf38 >> opcode) & 1 != 0
    {
        return word | (1 << 31);
    }
    if d != m || d >= 16 {
        return word;
    }
    if word & 0xffa0_fc00 == 0x5e20_e400 {
        return word | (1 << 23);
    }
    if word & 0xff20_fc00 == 0x7e20_e400 {
        return (word & !(1 << 29)) | (1 << 11);
    }
    word
}

fn check_marks(code: &mut Code<'_>, rng: &mut Random) -> u64 {
    let mut changed = 0;
    let groups = [
        0x1e20_0000,
        0x1e60_0000,
        0x1ea0_0000,
        0x1ee0_0000,
        0x5e20_0000,
        0x5e60_0000,
        0x5ea0_0000,
        0x5ee0_0000,
        0x7e20_0000,
        0x7e60_0000,
        0x7ea0_0000,
        0x7ee0_0000,
    ];
    for group in groups {
        for low in 0..1 << 21 {
            let word = group | low;
            let marked = code.marked(word);
            assert_eq!(marked, expected(word), "{word:08x}");
            // Exclude same-precision FCVT Sd, Sn and Dd, Dn.
            if marked == word || word >> 10 == 0x1e22_4000 >> 10 || word >> 10 == 0x1e62_c000 >> 10
            {
                continue;
            }
            changed += 1;
            assert!(x86_operation(marked).is_some());
            assert!(x86_operation(word).is_none());
        }
    }
    for _ in 0..10_000_000 {
        let word = rng.next();
        if word & 0x3fbf_fc00 != 0x131a_6800 {
            assert_eq!(code.marked(word), expected(word), "{word:08x}");
        }
    }
    changed
}

#[test]
fn replacements() {
    let mut rng = Random(0x2545_f491_4f6c_dd1d);
    let mut code = Code {
        words: &mut [0; 512],
        len: 0,
    };
    let changed = check_marks(&mut code, &mut rng);
    #[cfg(target_arch = "aarch64")]
    {
        let forms = execution::run(&mut code, rng);
        std::println!(
            "PASS Rosetta hook marks {changed} instructions, and {forms} replacements match the shim"
        );
    }
    #[cfg(not(target_arch = "aarch64"))]
    {
        assert_eq!(code.last_after(&[], 0x4e21_f800), 0x4e21_f800);
        assert_eq!(code.last_after(&[], 0x0e61_e800), 0x0e61_e800);
        assert_eq!(code.last_after(&[NOP], AXFLAG), AXFLAG);
        std::println!("PASS Rosetta hook marks {changed} instructions");
    }
}
