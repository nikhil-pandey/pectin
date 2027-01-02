//! Instruction-history checks from tests/cpu/rosetta_hook.c at d70ea55f.
#![forbid(unsafe_code)]

use super::translate;
use std::vec::Vec;

const NOP: u32 = 0xd503_201f;
const FMOV_V31: u32 = 0x9e67_02df;
const ADD: u32 = 0x1e21_2800;

// Mirror the probe's 512-word capacity without crossing the emit_word ABI.
pub(super) struct Code<'a>(&'a mut Vec<u32>);

impl Code<'_> {
    pub(super) fn history(&self) -> &[u32] {
        self.0
    }

    pub(super) fn append(&mut self, word: u32) {
        assert!(self.0.len() < 512);
        self.0.push(word);
    }
}

fn after(before: &[u32], word: u32) -> Vec<u32> {
    let mut words = before.to_vec();
    translate(&mut Code(&mut words), word);
    words.split_off(before.len())
}

#[test]
fn parity_after_reading_nzcv() {
    // UBFX W24, W24, #26, #1 after MRS X24, NZCV.
    let mrs = 0xd53b_4218;
    let read_parity = 0x531a_6b18;
    let read_v = 0x531c_7318;
    let mov = 0xaa00_03f8;
    assert_eq!(after(&[mrs], read_parity), [read_v]);
    assert_eq!(after(&[mrs, NOP, NOP, NOP], read_parity), [read_v]);
    assert_eq!(
        after(&[mrs, NOP, NOP, NOP, NOP], read_parity),
        [read_parity]
    );
    assert_eq!(after(&[mrs, mov], read_parity), [read_parity]);
    assert_eq!(after(&[mrs + 1], read_parity), [read_parity]);
    assert_eq!(after(&[], read_parity), [read_parity]);
    assert_eq!(after(&[mrs], 0x935a_6b18), [0x935c_7318]); // SBFX X24, X24, #26, #1
    assert_eq!(after(&[mrs], 0x531b_6f18), [0x531b_6f18]); // bit 27
}

#[test]
fn borrowed_registers() {
    // Ignore the hook's own uses of v30 and v31. A use by Rosetta still counts.
    let own = [
        ADD,
        ADD | 2,
        0x1e21_4800,
        0x1e21_4802,
        0x1e21_c000,
        0x1e62_4000,
        0x7ea0_e420,
        0x1e28_4018,
        0x1e68_4018,
        0x1e69_c018,
        0x4e21_e818,
        0x4e61_e818,
        0x6e61_e818,
        0x4e61_f818,
    ];
    let mut words = Vec::with_capacity(512);
    for word in own {
        for distance in 0..3 {
            words.clear();
            let mut code = Code(&mut words);
            for _ in 0..3 {
                translate(&mut code, word);
            }
            for _ in 0..distance {
                code.append(NOP);
            }
            let before = code.history().len();
            assert!(before >= 6);
            translate(&mut code, ADD);
            assert_eq!(code.history().len(), before + 6);

            words.clear();
            let mut code = Code(&mut words);
            translate(&mut code, word);
            code.append(FMOV_V31);
            for _ in 0..2 {
                translate(&mut code, word);
            }
            let before = code.history().len();
            translate(&mut code, ADD);
            assert_eq!(code.history().len(), before + 1);
        }
    }

    for word in [
        0x6f00_e41f,
        0x1e22_c31f,
        0x6e04_07fe,
        0x3dc0_003f,
        0x6d40_781e,
        0xbd40_07de,
        0x3d80_003f,
        0x4eb8_1f1e,
        0x0e04_0edf,
        0x5ea0_e41f,
    ] {
        let mut history = [NOP; 300];
        history[0] = word;
        assert_eq!(after(&history[..1], ADD).len(), 1);
        assert_eq!(after(&history[..256], ADD).len(), 1);
        assert_eq!(after(&history[..257], ADD).len(), 6);
    }
    for other in [
        0x1e20_23c0,
        0x9e78_001f,
        0xf940_001e,
        0xa940_7bfd,
        0x4eb8_1f1d,
        0x0e04_3fdf,
        0xaa00_03fe,
    ] {
        assert_eq!(after(&[other], ADD).len(), 6);
    }
}
