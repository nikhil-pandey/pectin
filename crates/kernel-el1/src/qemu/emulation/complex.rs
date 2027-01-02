//! Independent per-instruction results for the five forms in the original
//! complex_float.h workload at e89d05e4. Derived from Cam396's Project Malum.
//! See ACKNOWLEDGMENTS.md and third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use super::*;

const MULTIPLY: u32 = 0x6ec0_c400;
const ROTATE: u32 = 0x6ec0_cc00;
const ADD: u32 = 0x6e80_e400;
const ELEMENT: u32 = 0x2f40_1000;
const WIDEN: u32 = 0x4fb0_0000;
const WORDS: [u32; 5] = [MULTIPLY, ROTATE, ADD, ELEMENT, WIDEN];

// Integer widening preserves signaling NaNs until the FMLA instruction.
fn widen(half: u16, fpcr: u32) -> u32 {
    let sign = u32::from(half & 0x8000) << 16;
    let exponent = u32::from((half >> 10) & 31);
    let fraction = u32::from(half & 0x3ff);
    if exponent == 31 {
        return sign | 0x7f80_0000 | (fraction << 13);
    }
    if exponent != 0 {
        return sign | ((exponent + 112) << 23) | (fraction << 13);
    }
    if fraction == 0 || fpcr & (1 << 19) != 0 {
        return sign;
    }
    let top = fraction.ilog2();
    sign | ((top + 103) << 23) | ((fraction << (23 - top)) & 0x7f_ffff)
}

fn reference(frame: &mut Frame, base: u32, word: u32) {
    // The random register indices are all below eight, including the
    // four-bit Vm field of FMLAL by element.
    let d = (word & 31) as usize;
    let n = frame.v[((word >> 5) & 31) as usize];
    let m = frame.v[((word >> 16) & 7) as usize];
    let dst = &mut frame.v[d];
    let (size, left, right) = match base {
        MULTIPLY => (3, [n[0]; 2], m),
        ROTATE => (3, [n[1]; 2], [m[1] ^ (1 << 63), m[0]]),
        ADD => (2, n, m.map(|pair| pair.rotate_left(32) ^ (1 << 31))),
        ELEMENT => {
            // Four half lanes. Broadcast the real part of each Vn pair
            // and multiply by the first complex pair in Vm.
            dst[1] = 0;
            let real = n[0] & 0x0000_ffff_0000_ffff;
            let pair = m[0] & 0xffff_ffff;
            (1, [real | (real << 16), 0], [pair | (pair << 32), 0])
        }
        WIDEN => {
            // FMLAL Vd.4S, Vn.4H, Vm.H[3].
            let from = |bits: u64| u64::from(widen(bits as u16, frame.fpcr));
            let left = [n[0], n[0] >> 32].map(|pair| from(pair) | (from(pair >> 16) << 32));
            let factor = from(m[0] >> 48);
            (2, left, [factor | (factor << 32); 2])
        }
        _ => unreachable!(),
    };
    let fpcr = frame.fpcr & ((15 << 22) | (1 << 19));
    frame.fpsr |= native::vector(base == ADD, size, dst, &left, &right, fpcr);
}

pub(super) fn check_runs(rng: &mut Random) {
    // The next virtual page is deliberately noncontiguous in physical RAM.
    map(CODE_END + 1, PAGES - 1, ReadOnly);
    for round in 0..2000 {
        let mut code = [0; 13];
        let count = 1 + round % 12;
        let at = if round & 1 != 0 {
            PAGE - 4 * (1 + round % 7)
        } else {
            64
        };
        let mut got = rng.frame();
        for half in got.v.as_flattened_mut() {
            *half = rng.next();
        }
        got.neon_flavor = 0x17;
        got.fpcr = (rng.next() as u32 & 15) << 22;
        got.fpsr = rng.next() as u32 & 0x9f;
        got.pc = user_page(CODE_END) + at as u64;
        let mut want = got;
        for word in &mut code[..count] {
            let base = WORDS[(rng.next() % 5) as usize];
            *word = base
                | ((rng.next() as u32 & 7) << 16)
                | ((rng.next() as u32 & 7) << 5)
                | (rng.next() as u32 & 7);
            reference(&mut want, base, *word);
        }
        code[count] = SVC;
        want.pc += 4 * (count as u64 + 1);
        let first = (count + 1).min((PAGE - at) / 4);
        native::set_code(CODE_END, at, &code[..first]);
        native::set_code(PAGES - 1, 0, &code[first..count + 1]);
        // The physically adjacent page must never extend a run.
        for i in 0..13 {
            native::write(CODE_END + 1, 4 * i, &MULTIPLY.to_le_bytes());
        }
        if round % 4 == 3 {
            let mut step = got;
            step.cpsr |= 1 << 21;
            let pc = step.pc;
            check(
                native::handle(&mut step, 1 << 25) == HANDLED && step.pc == pc + 4,
                "single step",
            );
        }
        check(
            run(&mut got) == DONE && got.pc == want.pc && got.x == want.x,
            "run of complex instructions",
        );
        check(
            got.v == want.v && got.fpsr == want.fpsr && got.fpcr == want.fpcr,
            "complex results",
        );
    }
}
