use crate::Random;
use crate::float::{self, Operands};
use crate::native::{self, FloatState};

// The marking applied by the Rosetta hook.
fn changed(word: u32) -> u32 {
    if word >> 24 == 0x1e {
        word | (1 << 31)
    } else if word & (1 << 29) != 0 {
        (word & !(1 << 29)) | (1 << 11)
    } else {
        word | (1 << 23)
    }
}

fn number(rng: &mut Random, bits: u32, exponent: u32) -> u64 {
    let bias = (1 << (exponent - 1)) - 1;
    let mask = (1 << bits) - 1;
    let fraction = rng.next() & mask;
    let sign = (rng.next() & 1) << (bits + exponent);
    let some = if rng.next() & 1 != 0 {
        fraction
    } else if rng.next() & 1 != 0 {
        0
    } else {
        fraction & (u64::MAX << (rng.next() % u64::from(bits)))
    };
    let ones = mask ^ (rng.next() & 3);
    let (power, mantissa) = match rng.next() % 11 {
        0 => (0, some),                         // zero or subnormal
        1 => (2 * bias + 1, some),              // infinity or NaN
        2 => (1 + rng.next() % 4, some),        // near underflow
        3 => (2 * bias - rng.next() % 4, some), // near overflow
        4 => (rng.next() % (2 * bias + 1), some),
        5 => (bias / 2 + rng.next() % 60, some), // products near the limits
        6 => (bias, 0),                          // one
        7 => (rng.next() % 3, ones),             // rounds to the smallest normal
        8 => (bias - 127 + rng.next() % 3, ones), // the same as a single
        _ => (bias - 3 + rng.next() % 60, some),
    };
    sign | (power << bits) | mantissa
}

#[test]
fn scalar() {
    const FPCR_AH: u64 = 1 << 1;
    const FPCR_NEP: u64 = 1 << 2;
    if !native::has_afp() {
        println!("SKIP x86 floating point: this Mac has no FEAT_AFP");
        return;
    }
    let mut rng = Random::new();
    let mut checked = 0;
    let mut underflows = 0;
    for entry in native::x86() {
        let word = entry.word();
        let wide = word & (1 << 22) != 0;
        let marked = changed(word);
        for _ in 0..400_000 {
            let input = FloatState {
                fpcr: (rng.next() & 3) << 22,
                fpsr: 0,
                v: std::array::from_fn(|_| std::array::from_fn(|_| rng.half(wide, number))),
            };
            let mut mac = input;
            mac.fpcr |= FPCR_AH | FPCR_NEP;
            entry.run(&mut mac);
            let mut operands = Operands {
                vd: input.v[0],
                vn: input.v[((word >> 5) & 31) as usize],
                vm: input.v[0],
            };
            let result = float::registers(
                marked,
                &mut operands,
                input.fpcr as u32,
                true,
                native::scalar,
            );
            let mut flags = u64::from(result >> 8);
            // x86_float.S may detect underflow before rounding to the smallest normal.
            let smallest = if !wide || word >> 10 == 0x1e62_4000 >> 10 {
                operands.vd[0] & 0x7fff_ffff == 0x0080_0000
            } else {
                operands.vd[0] & !(1 << 63) == 0x0010_0000_0000_0000
            };
            if flags ^ mac.fpsr == 8 && smallest {
                flags ^= 8;
                underflows += 1;
            }
            assert_eq!(
                (mac.v[0], mac.fpsr & 0x1f, 1),
                (operands.vd, flags, result & 0xff),
                "{word:08x} -> {marked:08x} {input:x?} Mac FPSR {:x}",
                mac.fpsr
            );
            checked += 1;
        }
    }
    println!(
        "PASS {checked} x86 floating point results match this Mac, {underflows} with another underflow flag"
    );
}
