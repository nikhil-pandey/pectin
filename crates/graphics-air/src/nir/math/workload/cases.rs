//! Original operation tables, iteration order and edge cases.
#![forbid(unsafe_code)]
use super::{CStr, Probe};

const INTEGER: &[(&CStr, usize)] = &[
    (c"abs", 1),
    (c"abs_diff", 2),
    (c"add_sat", 2),
    (c"sub_sat", 2),
    (c"hadd", 2),
    (c"rhadd", 2),
    (c"mul_hi", 2),
    (c"mad_hi", 3),
    (c"mad_sat", 3),
];
const FLOATING: &[(&CStr, usize)] = &[
    (c"acosh", 1),
    (c"asinh", 1),
    (c"cbrt", 1),
    (c"erf", 1),
    (c"erfc", 1),
    (c"expm1", 1),
    (c"log1p", 1),
    (c"logb", 1),
    (c"lgamma", 1),
    (c"tgamma", 1),
    (c"hypot", 2),
    (c"mad", 3),
    (c"nextafter", 2),
    (c"pow", 2),
    (c"pown", 2),
    (c"rootn", 2),
    (c"unknown", 1),
];
const PRECISE: &[(&CStr, usize)] = &[
    (c"sin", 1),
    (c"cos", 1),
    (c"tan", 1),
    (c"sinpi", 1),
    (c"cospi", 1),
    (c"tanpi", 1),
    (c"asin", 1),
    (c"acos", 1),
    (c"asinpi", 1),
    (c"acospi", 1),
    (c"atan", 1),
    (c"atanpi", 1),
    (c"atanh", 1),
    (c"acosh", 1),
    (c"sign", 1),
    (c"fract", 1),
    (c"atan2", 2),
    (c"atan2pi", 2),
    (c"fmod", 2),
    (c"remainder", 2),
    (c"unknown", 2),
];

impl Probe {
    fn new(op: &'static CStr, count: usize, bits: u32, width: u32) -> Self {
        Self {
            op,
            count,
            bits,
            width,
            precise: false,
            signed: false,
            unstructured: false,
            to: 0,
            to_signed: false,
            round: 0,
        }
    }
}

pub(super) fn visit(mut check: impl FnMut(Probe)) {
    for width in [1, 2, 3, 4, 8, 16] {
        for signed in [false, true] {
            for (op, count) in [(c"mul24", 2), (c"mad24", 3), (c"mul24", 4), (c"mad24", 4)] {
                check(Probe {
                    signed,
                    ..Probe::new(op, count, 32, width)
                });
            }
            for bits in [8, 16, 32, 64] {
                for &(op, count) in INTEGER {
                    check(Probe {
                        signed,
                        ..Probe::new(op, count, bits, width)
                    });
                }
                for to in [8, 16, 32, 64] {
                    for to_signed in [false, true] {
                        check(Probe {
                            signed,
                            to,
                            to_signed,
                            ..Probe::new(c"int_sat", 1, bits, width)
                        });
                    }
                }
                for &round in b"epnz" {
                    check(Probe {
                        to: bits,
                        to_signed: signed,
                        round,
                        ..Probe::new(c"float_to_int", 1, 32, width)
                    });
                }
            }
        }
        for &round in b"epnz" {
            check(Probe {
                round,
                ..Probe::new(c"round_half", 1, 32, width)
            });
        }
        check(Probe::new(c"gamma_sign", 1, 32, width));
        for bits in [16, 32] {
            for &(op, count) in FLOATING {
                check(Probe::new(op, count, bits, width));
            }
            for &(op, count) in PRECISE {
                check(Probe {
                    precise: true,
                    ..Probe::new(op, count, bits, width)
                });
            }
            for (op, count) in [(c"sin", 1), (c"fmod", 2)] {
                check(Probe {
                    precise: true,
                    unstructured: true,
                    ..Probe::new(op, count, bits, width)
                });
            }
        }
        for unstructured in [false, true] {
            check(Probe {
                unstructured,
                ..Probe::new(c"remquo", 2, 32, width)
            });
        }
    }
    for unstructured in [false, true] {
        check(Probe {
            unstructured,
            ..Probe::new(c"control", 1, 32, 1)
        });
    }
    check(Probe {
        to: 1,
        to_signed: true,
        ..Probe::new(c"int_sat", 1, 8, 1)
    });
    check(Probe {
        to: 1,
        to_signed: true,
        round: b'z',
        ..Probe::new(c"float_to_int", 1, 32, 1)
    });
    check(Probe::new(c"unknown", 0, 32, 1));
    check(Probe {
        precise: true,
        ..Probe::new(c"sin", 3, 32, 1)
    });
    check(Probe {
        precise: true,
        ..Probe::new(c"sin", 1, 8, 1)
    });
    check(Probe::new(c"hypot", 2, 64, 1));
}
