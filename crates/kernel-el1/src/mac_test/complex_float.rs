use crate::Random;
use crate::complex::{self, Operation, VectorOperation};
use crate::float::{Operands, Vector};
use crate::native::{self, FloatState};

// Match the original complex_float.h discriminants and complex_float.S table.
const _: () = {
    assert!(size_of::<Operation>() == 4);
    assert!(Operation::None as u32 == 0);
    assert!(Operation::Multiply as u32 == 1);
    assert!(Operation::MultiplyElement as u32 == 2);
    assert!(Operation::Add as u32 == 3);
    assert!(Operation::WidenMultiply as u32 == 4);
    assert!(Operation::WidenMultiplyElement as u32 == 5);
    assert!(size_of::<VectorOperation>() == 4);
    assert!(VectorOperation::MultiplyAdd as u32 == 0);
    assert!(VectorOperation::Add as u32 == 1);
};

// Mostly near one so that sums cancel and round, plus infinities, NaNs, zeros,
// subnormals and values near a limit.
fn number(rng: &mut Random, size: u32) -> u64 {
    let fraction_bits = match size {
        1 => 10,
        2 => 23,
        3 => 52,
        _ => panic!("invalid lane size {size}"),
    };
    let bits = 8 << size;
    let top = (1 << (bits - 1 - fraction_bits)) - 1;
    let quiet = 1 << (fraction_bits - 1);
    let power = top / 2 - 8 + rng.next() % 16;
    let fraction = rng.next() & (2 * quiet - 1);
    let (power, fraction) = match rng.next() % 12 {
        0 => (top, 0),
        1 => (top, fraction | quiet),
        2 => (top, (fraction & !quiet) | 1),
        3 => (0, 0),
        4 => (0, fraction),
        5 => (top - 1, fraction),
        6 => (1 + rng.next() % 3, fraction),
        7 => (rng.next() % top, fraction),
        _ => (power, fraction),
    };
    ((rng.next() & 1) << (bits - 1)) | (power << fraction_bits) | fraction
}

fn fill(rng: &mut Random, size: u32) -> Vector {
    let mut vector = [0; 2];
    for lane in 0..(16usize >> size) {
        let at = lane * (8 << size);
        vector[at / 64] |= number(rng, size) << (at % 64);
    }
    vector
}

#[test]
fn complex_and_widening() {
    let mut rng = Random::new();
    let (mut checked, mut forms, mut reserved) = (0, 0, 0);
    for entry in native::complex() {
        let word = entry.word();
        let kind = complex::operation(word);
        assert_eq!(
            entry.runs(),
            kind != Operation::None,
            "{word:08x} Mac and emulation disagree on instruction support"
        );
        if kind == Operation::None {
            reserved += 1;
            continue;
        }
        forms += 1;
        let (size, source) = match kind {
            Operation::WidenMultiply | Operation::WidenMultiplyElement => (2, 1),
            _ => {
                let size = (word >> 22) & 3;
                (size, size)
            }
        };
        // Every rounding mode with FZ, DN and FZ16 on and off.
        for mode in 0..32 {
            for _ in 0..1_000 {
                let input = FloatState {
                    fpcr: ((mode & 15) << 22) | ((mode >> 4) << 19),
                    fpsr: 0,
                    v: [
                        fill(&mut rng, size),
                        fill(&mut rng, source),
                        fill(&mut rng, source),
                    ],
                };
                let [vd, vn, vm] = input.v;
                let mut operands = Operands { vd, vn, vm };
                let result =
                    complex::registers(word, &mut operands, input.fpcr as u32, native::vector);
                let mut mac = input;
                entry.run(&mut mac);
                assert_eq!(
                    (mac.v[0], 1 | ((mac.fpsr as u32) << 8)),
                    (operands.vd, result),
                    "{word:08x} {input:x?}"
                );
                checked += 1;
            }
        }
    }
    println!(
        "PASS {checked} complex and widening results in {forms} forms match this Mac, {reserved} reserved"
    );
}
