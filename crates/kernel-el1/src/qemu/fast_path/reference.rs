//! Register predictions from kernel/translation/{flagm,rounding,x86_float}.h
//! at 533d37be, derived from Cam396's Project Malum. See ACKNOWLEDGMENTS.md
//! and third_party/licenses/cam396.txt. Keep these independent of the EL1
//! decoder and arithmetic under test. Only the scalar FPU runner is shared.
#![forbid(unsafe_code)]

use super::{User, native};

fn flagm(word: u32, nzcv: u64, x: u64, translated: bool) -> Option<u64> {
    match word {
        0xd500_401f => Some(nzcv ^ 2),
        // XAFLAG depends only on the incoming Z and C bits.
        0xd500_403f => Some([8, 2, 3, 6][((nzcv >> 1) & 3) as usize]),
        0xd500_405f if nzcv & 1 != 0 => Some(4 | u64::from(translated)),
        0xd500_405f => Some(nzcv & 6),
        _ if word & 0xffff_bc1f == 0x3a00_080d => {
            let top = if word & 0x4000 != 0 { 15 } else { 7 };
            let sign = (x >> top) & 1;
            let next = (x >> (top + 1)) & 1;
            let zero = x & ((2 << top) - 1) == 0;
            Some((sign << 3) | (u64::from(zero) << 2) | (nzcv & 2) | (sign ^ next))
        }
        _ if word & 0xffe0_7c10 == 0xba00_0400 => {
            let shift = (word >> 15) & 63;
            let mask = u64::from(word & 15);
            Some((nzcv & !mask) | (x.rotate_right(shift) & mask))
        }
        _ => None,
    }
}

const INVALID: u64 = 1;
const INEXACT: u64 = 16;
const DENORMAL: u64 = 128;
const FLUSH: u64 = 1 << 24;

// FJCVTZS truncates toward zero and writes only the low 32 bits. The Z
// result excludes negative zero, fractional inputs and values outside i32.
fn javascript(bits: u64, flush: bool, flags: &mut u64) -> (u32, bool) {
    let negative = bits >> 63 != 0;
    let e = ((bits >> 52) & 2047) as i32 - 1023;
    if e >= 84 {
        *flags |= INVALID;
        return (0, false);
    }
    if e < 0 {
        if bits << 1 == 0 {
            return (0, !negative);
        }
        *flags |= if e == -1023 && flush {
            DENORMAL
        } else {
            INEXACT
        };
        return (0, false);
    }
    let fraction = bits & 0x000f_ffff_ffff_ffff;
    let mantissa = (1 << 52) | fraction;
    let magnitude = if e >= 52 {
        mantissa << (e - 52)
    } else {
        mantissa >> (52 - e)
    } as u32;
    let inexact = e < 52 && mantissa & ((1 << (52 - e)) - 1) != 0;
    let in_range = e < 31 || (e == 31 && negative && fraction >> 21 == 0);
    if !in_range {
        *flags |= INVALID;
    } else if inexact {
        *flags |= INEXACT;
    }
    let result = if negative {
        magnitude.wrapping_neg()
    } else {
        magnitude
    };
    (result, in_range && !inexact)
}

// FRINT32/64. Classify the fraction as zero, below, equal to or above
// one half before choosing a direction and checking the signed range.
fn rounded(value: u64, wide: bool, limit: u32, mode: u64, flush: bool, flags: &mut u64) -> u64 {
    let (fb, exponent, bias) = if wide { (52, 11, 1023) } else { (23, 8, 127) };
    let top = (1 << exponent) - 1;
    let fraction = value & ((1 << fb) - 1);
    let biased = (value >> fb) & top;
    let sign = value & (1 << (fb + exponent));
    let negative = sign != 0;
    let least = (1 << (fb + exponent)) | (((bias + limit) as u64) << fb);
    let e = biased as i32 - bias as i32;
    if biased == 0 {
        if fraction == 0 {
            return value;
        }
        if flush {
            *flags |= DENORMAL;
            return sign;
        }
    }
    if biased == top || e > limit as i32 {
        *flags |= INVALID;
        return least;
    }
    if e >= fb {
        if e == limit as i32 && value != least {
            *flags |= INVALID;
            return least;
        }
        return value;
    }
    let mut integer = 0u64;
    let mut rest = 1;
    if e >= -1 {
        let mantissa = (1 << fb) | fraction;
        let shift = fb - e;
        let half = 1 << (shift - 1);
        let low = mantissa & (2 * half - 1);
        integer = mantissa >> shift;
        rest = if low == 0 {
            0
        } else if low < half {
            1
        } else if low == half {
            2
        } else {
            3
        };
    }
    if rest != 0 {
        let up = match mode {
            0 => rest == 3 || (rest == 2 && integer & 1 != 0),
            1 => !negative,
            2 => negative,
            _ => false,
        };
        integer += u64::from(up);
    }
    if integer > (1 << limit) - u64::from(!negative) {
        *flags |= INVALID;
        return least;
    }
    if rest != 0 {
        *flags |= INEXACT;
    }
    if integer == 0 {
        return sign;
    }
    let p = integer.ilog2();
    sign | (u64::from(bias + p) << fb) | ((integer << (fb as u32 - p)) & ((1 << fb) - 1))
}

fn rounding(user: &mut User, word: u32, d: usize, n: usize) -> bool {
    let flush = user.fpcr & FLUSH != 0;
    if word & 0xffff_fc00 == 0x1e7e_0000 {
        let (value, exact) = javascript(user.v[n][0], flush, &mut user.fpsr);
        if d != 31 {
            user.x[d] = u64::from(value);
        }
        user.spsr = (user.spsr & 0x0fff_ffff) | (u64::from(exact) << 30);
        return true;
    }
    let scalar = word & 0xffbe_7c00 == 0x1e28_4000;
    if !scalar && word & 0x9fbf_ec00 != 0x0e21_e800 {
        return false;
    }
    let wide = word & (1 << 22) != 0;
    let q = word & (1 << 30) != 0;
    if !scalar && wide && !q {
        return true; // Reserved encoding, leave the destination untouched.
    }
    let exact = word & (1 << if scalar { 15 } else { 29 }) != 0;
    let far = word & (1 << if scalar { 16 } else { 12 }) != 0;
    let mode = if exact { (user.fpcr >> 22) & 3 } else { 3 };
    let mut round = |value| {
        rounded(
            value,
            wide,
            if far { 63 } else { 31 },
            mode,
            flush,
            &mut user.fpsr,
        )
    };
    let mut dst = [0; 2];
    for (i, output) in dst
        .iter_mut()
        .enumerate()
        .take(if scalar || !q { 1 } else { 2 })
    {
        let input = user.v[n][i];
        if wide {
            *output = round(input);
        } else {
            *output = round(input & 0xffff_ffff);
            if !scalar {
                *output |= round(input >> 32) << 32;
            }
        }
    }
    user.v[d] = dst;
    true
}

fn operation(word: u32) -> Option<u32> {
    if word & 0xffa0_0c00 == 0x9e20_0800 {
        let op = (word >> 12) & 15;
        return (op <= 5).then_some(op);
    }
    if word & 0xffa0_7c00 == 0x9e20_4000 {
        let op = (word >> 15) & 63;
        let wide = (word >> 22) & 1;
        return (op <= 15 && (0xdf38 >> op) & 1 != 0 && op != 4 + wide).then_some(8 + op);
    }
    match word & 0xffa0_fc00 {
        0x5ea0_e400 => Some(24),
        0x5e20_ec00 => Some(25),
        0x5ea0_ec00 => Some(26),
        _ => None,
    }
}

fn translated_float(user: &mut User, word: u32, d: usize, n: usize) {
    let Some(op) = operation(word) else { return };
    let wide = (word >> 22) & 1;
    let (sign, infinity, quiet, mask) = if wide != 0 {
        (1 << 63, 0x7ff0_0000_0000_0000, 1 << 51, u64::MAX)
    } else {
        (1 << 31, 0x7f80_0000, 1 << 22, 0xffff_ffff)
    };
    let m = ((word >> 16) & 31) as usize;
    let mut pair = [user.v[n][0] & mask, user.v[m][0] & mask];
    let nan_n = pair[0] & !sign > infinity;
    let nan_m = pair[1] & !sign > infinity;
    if op <= 3 && (nan_n || nan_m) {
        if (nan_n && pair[0] & quiet == 0) || (nan_m && pair[1] & quiet == 0) {
            user.fpsr |= INVALID;
        }
        pair[0] = (if nan_n { pair[0] } else { pair[1] }) | quiet;
    } else {
        user.fpsr |= u64::from(native::scalar(
            op,
            wide,
            &mut pair,
            user.fpcr as u32 & (3 << 22),
        ));
        if (op <= 3 || op == 11) && !nan_n && pair[0] & !sign > infinity {
            pair[0] |= sign;
        }
    }
    if op <= 5 {
        user.v[d] = user.v[n];
    }
    if op == 13 || (wide != 0 && op != 12) {
        user.v[d][0] = pair[0];
    } else {
        user.v[d][0] = (user.v[d][0] & !0xffff_ffff) | (pair[0] & 0xffff_ffff);
    }
}

pub(super) fn emulate(user: &mut User, word: u32, translated: bool) {
    let n = ((word >> 5) & 31) as usize;
    let d = (word & 31) as usize;
    let x = if n == 31 { 0 } else { user.x[n] };
    user.elr += 4;
    if let Some(nzcv) = flagm(word, (user.spsr >> 28) & 15, x, translated) {
        user.spsr = (user.spsr & 0x0fff_ffff) | (nzcv << 28);
    } else if !rounding(user, word, d, n) && translated {
        translated_float(user, word, d, n);
    }
}
