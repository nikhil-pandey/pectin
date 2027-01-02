//! Compare the emitted words with the EL1 decoder and arithmetic on ARM64.
use super::{AXFLAG, Code, NOP, Random};
use pectin_kernel_el1::{Operands, Vector, flags, registers};
use std::vec;
use std::vec::Vec;

#[path = "native.rs"]
mod native;

const POOL_SIZE: usize = 1 << 18;
const FPSR_IOC: u64 = 1;
const FPSR_IXC: u64 = 16;

#[repr(C)]
#[derive(Clone, Copy, Debug)]
struct State {
    v: [Vector; 32],
    nzcv: u64,
    fpsr: u64,
    fpcr: u64,
}

impl Random {
    fn number(&mut self, wide: bool) -> u64 {
        let (fraction, exponent) = if wide { (52, 11) } else { (23, 8) };
        let bias = (1u32 << (exponent - 1)) - 1;
        let bits = (u64::from(self.next()) << 32) | u64::from(self.next());
        let sign = (bits >> 63) << (fraction + exponent);
        let some = if self.next() & 1 != 0 {
            bits
        } else {
            bits & (u64::MAX << (self.next() % fraction))
        } & ((1 << fraction) - 1);
        let (power, mantissa) = match self.next() % 9 {
            0 => (0, if self.next() & 1 != 0 { 0 } else { some }),
            1 if self.next() & 1 != 0 => {
                (2 * bias + 1, if self.next() & 1 != 0 { 0 } else { some })
            }
            1 => (0, some),
            2 => (self.next() % (2 * bias + 1), some),
            3 => (
                bias + 30 + self.next() % 3,
                if self.next() & 1 != 0 { 0 } else { some },
            ),
            4 => (
                bias + 62 + self.next() % 3,
                if self.next() & 1 != 0 { 0 } else { some },
            ),
            5 => (bias, 0),
            _ => (bias - 3 + self.next() % 40, some),
        };
        sign | (u64::from(power) << fraction) | mantissa
    }
}

struct Inputs {
    rng: Random,
    pool: [Vec<u64>; 2],
}

impl Inputs {
    fn new(mut rng: Random) -> Self {
        // Continue the mark check's stream. Interleave both precisions and
        // preserve the original pool initialization sentinel in the first word.
        let mut pool = [vec![0; POOL_SIZE], vec![0; POOL_SIZE]];
        for i in 0..POOL_SIZE {
            pool[0][i] = rng.number(false) | (rng.number(false) << 32) | u64::from(i == 0);
            pool[1][i] = rng.number(true);
        }
        Self { rng, pool }
    }

    fn state(&mut self, wide: usize) -> State {
        let at = self.rng.next() as usize % (POOL_SIZE - 64);
        let mut v = [[0; 2]; 32];
        v.as_flattened_mut()
            .copy_from_slice(&self.pool[wide][at..at + 64]);
        if self.rng.next().is_multiple_of(4) {
            v[1] = v[0];
        }
        State {
            v,
            nzcv: u64::from(self.rng.next() & 15) << 28,
            fpcr: u64::from(self.rng.next() & 3) << 22,
            fpsr: 0,
        }
    }
}

// Shared by ordinary comparisons and the native SIGILL path. Return an
// out-of-band value on an invalid destination so the signal handler can fail
// without allocation, diagnostic formatting or unwinding.
fn emulate(word: u32, v: &mut [Vector; 32], fpcr: u32) -> Option<u32> {
    let d = (word & 31) as usize;
    let mut operands = Operands {
        vd: v[d],
        vn: v[((word >> 5) & 31) as usize],
        vm: v[((word >> 16) & 31) as usize],
    };
    let result = registers(word, &mut operands, fpcr, true, native::scalar);
    if result & 255 != 1 {
        return None;
    }
    v[d] = operands.vd;
    Some((result >> 8) & 255)
}

struct Probe<'a, 'b> {
    marks: &'a mut Code<'b>,
    runner: native::Runner,
    inputs: Inputs,
}

impl Probe<'_, '_> {
    fn result(&mut self, word: u32, words: usize, times: usize) {
        // Independent masks from rounding.h, separate from EL1 dispatch.
        let rounding = word & 0xffff_fc00 == 0x1e7e_0000
            || word & 0xffbe_7c00 == 0x1e28_4000
            || word & 0x9fbf_ec00 == 0x0e21_e800;
        let mut entry = self.runner.prepare(None, word, words);
        let mark = if rounding {
            word
        } else {
            self.marks.marked(word)
        };
        for _ in 0..times {
            let input = self.inputs.state(((word >> 22) & 1) as usize);
            let mut want = input;
            let mut got = input;
            want.fpsr =
                u64::from(emulate(mark, &mut want.v, input.fpcr as u32).expect("expected Vd"));
            entry.execute(&mut got);
            // FRINTX also reports inexact for results outside the integer range.
            if rounding && want.fpsr & FPSR_IOC != 0 {
                got.fpsr &= !FPSR_IXC | want.fpsr;
            }
            if input.v[30..] != want.v[30..]
                || got.v[..30] != want.v[..30]
                || got.nzcv != input.nzcv
                || got.fpsr != want.fpsr
            {
                let d = (word & 31) as usize;
                let n = ((word >> 5) & 31) as usize;
                let m = ((word >> 16) & 31) as usize;
                panic!(
                    "FAIL {word:08x}: n {:016x} {:016x} m {:016x} {:016x}\n got {:016x} {:016x} flags {:x}\nwant {:016x} {:016x} flags {:x}",
                    input.v[n][1],
                    input.v[n][0],
                    input.v[m][1],
                    input.v[m][0],
                    got.v[d][1],
                    got.v[d][0],
                    got.fpsr,
                    want.v[d][1],
                    want.v[d][0],
                    want.fpsr
                );
            }
        }
    }

    fn results(&mut self) -> usize {
        let mut forms = 0;
        for wide in 0..2 {
            let size = wide << 22;
            for opcode in 0..6 {
                let word = 0x1e20_0800 | size | (opcode << 12);
                let words = if opcode < 4 { 6 } else { 3 };
                self.result(word | (1 << 16), words, 100_000);
                self.result(word | (1 << 5), words + 1, 50_000);
                self.result(word | 2 | (1 << 16), words + 1, 50_000);
                self.result(word | 24 | (24 << 5) | (15 << 16), words, 50_000);
                self.result(word | 3 | (3 << 5) | (3 << 16), words, 20_000);
                forms += 5;
            }
            for opcode in 3..16 {
                if (0xdf38 >> opcode) & 1 == 0 || opcode == 4 + wide {
                    continue;
                }
                self.result(
                    0x1e20_4000 | size | (opcode << 15) | (7 << 5) | 7,
                    if opcode == 3 { 6 } else { 2 },
                    100_000,
                );
                forms += 1;
            }
            for compare in [0x5e20_e400, 0x7e20_e400, 0x7ea0_e400] {
                self.result(compare | size | (1 << 5), 2, 100_000);
                self.result(compare | size, 2, 20_000);
                forms += 2;
            }
            for exact in 0..2 {
                for far in 0..2 {
                    for same in 0..2 {
                        let regs = if same != 0 {
                            24 | (24 << 5)
                        } else {
                            24 | (1 << 5)
                        };
                        self.result(
                            0x1e28_4000 | size | (exact << 15) | (far << 16) | regs,
                            6,
                            100_000,
                        );
                        // Keep the original reported count. The single-precision
                        // far scalar trial runs before the vector skip.
                        if wide == 0 && far != 0 {
                            continue;
                        }
                        let vector = 0x0e21_e800 | size | (exact << 29) | (far << 12) | regs;
                        self.result(
                            vector | (1 << 30),
                            if wide != 0 && far == 0 { 9 } else { 6 },
                            100_000,
                        );
                        if wide == 0 {
                            self.result(vector, 6, 100_000);
                        }
                        forms += if wide != 0 { 2 } else { 3 };
                    }
                }
            }
        }
        // Rosetta never emits FRINT64Z V0.4S or this reserved encoding.
        assert_eq!(self.marks.last_after(&[], 0x4e21_f800), 0x4e21_f800);
        assert_eq!(self.marks.last_after(&[], 0x0e61_e800), 0x0e61_e800);
        forms
    }

    fn comparison_flags(&mut self) {
        for (wide, compare) in [0x1e21_2000, 0x1e61_2010].into_iter().enumerate() {
            for _ in 0..20_000 {
                let input = self.inputs.state(wide);
                let mut plain = input;
                let mut got = input;
                self.runner
                    .prepare(Some(compare), NOP, 1)
                    .execute(&mut plain);
                self.runner
                    .prepare(Some(compare), AXFLAG, 3)
                    .execute(&mut got);
                let flags = flags(AXFLAG, (plain.nzcv >> 28) as u32, 0, true).unwrap();
                assert_eq!(got.nzcv >> 28, u64::from(flags));
                assert_eq!(got.fpsr, plain.fpsr);
                assert_eq!(got.v, input.v);
            }
        }
        assert_eq!(self.marks.last_after(&[NOP], AXFLAG), AXFLAG);
    }
}

pub(super) fn run(marks: &mut Code<'_>, rng: Random) -> usize {
    let mut probe = Probe {
        marks,
        runner: native::Runner::new(),
        inputs: Inputs::new(rng),
    };
    let forms = probe.results();
    assert!(probe.runner.traps() > 0);
    probe.comparison_flags();
    forms
}
