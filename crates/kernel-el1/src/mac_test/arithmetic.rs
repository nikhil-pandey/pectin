use crate::native::{self, ArithmeticState};
use crate::{Random, arithmetic};

// Integer limits, whole and half numbers, zero, subnormal, infinity and NaN.
fn number(rng: &mut Random, bits: u32, exponent: u32) -> u64 {
    let bias = (1 << (exponent - 1)) - 1;
    let fraction = rng.next() & ((1 << bits) - 1);
    let sign = (rng.next() & 1) << (bits + exponent);
    let round = if rng.next().is_multiple_of(3) {
        u64::MAX
    } else {
        u64::MAX << (rng.next() % u64::from(bits))
    };
    let few = if rng.next() & 1 != 0 {
        0
    } else {
        1 << (rng.next() % u64::from(bits))
    };
    let (power, mantissa) = match rng.next() % 6 {
        0 => (0, if rng.next() & 1 != 0 { 0 } else { fraction }),
        1 => (2 * bias + 1, if rng.next() & 1 != 0 { 0 } else { fraction }),
        2 => (bias + 29 + rng.next() % 4, fraction & round),
        3 => (bias + 61 + rng.next() % 4, few),
        4 => (bias - 3 + rng.next() % 6, few),
        _ => (bias - 4 + rng.next() % 92, fraction & round),
    };
    sign | (power << bits) | mantissa
}

#[test]
fn flags_and_rounding() {
    let mut rng = Random::new();
    let mut checked = 0;
    for entry in native::arithmetic() {
        let word = entry.word();
        let floating = arithmetic::is_rounding(word);
        let wide = word & (1 << 22) != 0;
        for _ in 0..if floating { 200_000 } else { 2_000 } {
            let x = if rng.next() & 3 != 0 {
                rng.next()
            } else {
                rng.next() & 0x1ffff
            };
            let input = ArithmeticState {
                x,
                nzcv: rng.next() & 0xf000_0000,
                fpcr: (rng.next() & 7) << 22,
                fpsr: 0,
                v: std::array::from_fn(|_| rng.half(wide, number)),
            };
            let mut emulated = input;
            if floating {
                let result = arithmetic::round_registers(word, &mut emulated.v, input.fpcr as u32);
                emulated.fpsr = u64::from((result >> 8) & 0xff);
                if result & 0xff == 2 {
                    emulated.x = emulated.v[0];
                    emulated.v[0] = input.v[0];
                    emulated.nzcv = u64::from(result >> 16) << 30;
                }
            } else {
                let reg = if word >> 29 == 6 { 0 } else { x };
                let flags = arithmetic::flags(word, (input.nzcv >> 28) as u32, reg, false)
                    .unwrap_or_else(|| panic!("unrecognized FlagM instruction {word:08x}"));
                emulated.nzcv = u64::from(flags) << 28;
            }
            let mut mac = input;
            entry.run(&mut mac);
            assert_eq!(mac, emulated, "{word:08x} {input:x?}");
            checked += 1;
        }
    }
    println!("PASS {checked} emulated flag and rounding instructions match this Mac");
}
