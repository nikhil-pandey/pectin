//! Integer-only emulation from kernel/translation/{flagm,rounding,scalar,x86_float}.h
//! at a97cc21. FlagM and FRINT derive from Cam396's Project Malum.
//! See ACKNOWLEDGMENTS.md and third_party/licenses/cam396.txt.

// Both the RCpc and unaligned load paths supply a zero-extended scalar.
// Signed loads targeting W registers also clear the upper 32 bits of X.
#[cfg(any(test, target_os = "none"))]
pub fn extend_load(value: u64, width: u32, operation: u32) -> u64 {
    if operation == 1 {
        return value;
    }
    let sign = 1 << (8 * width.clamp(1, 8) - 1);
    let extended = (value ^ sign).wrapping_sub(sign);
    if operation == 3 {
        extended & 0xffff_ffff
    } else {
        extended
    }
}

pub(crate) const N: u32 = 8;
pub(crate) const Z: u32 = 4;
pub(crate) const C: u32 = 2;
pub(crate) const V: u32 = 1;

pub fn flags(word: u32, nzcv: u32, reg: u64, translated: bool) -> Option<u32> {
    let zero = nzcv & Z != 0;
    let carry = nzcv & C != 0;
    let overflow = nzcv & V != 0;
    match word {
        0xd500_401f => Some(nzcv ^ C), // CFINV
        0xd500_403f => Some(
            // XAFLAG
            (u32::from(!carry && !zero) * N)
                | (u32::from(zero && carry) * Z)
                | (u32::from(carry || zero) * C)
                | u32::from(!carry && zero),
        ),
        0xd500_405f => {
            // AXFLAG preserves V for Rosetta's UCOMISD parity flag.
            let parity = if translated { nzcv & V } else { 0 };
            Some((u32::from(zero || overflow) * Z) | (u32::from(carry && !overflow) * C) | parity)
        }
        _ if word & 0xffff_bc1f == 0x3a00_080d => {
            // SETF8 or SETF16. V compares the sign bit and the bit above it.
            let width = if word & 0x4000 != 0 { 16 } else { 8 };
            let sign = (reg >> (width - 1)) as u32 & 1;
            let next = (reg >> width) as u32 & 1;
            let zero = reg & ((1 << width) - 1) == 0;
            Some((sign * N) | (u32::from(zero) * Z) | (nzcv & C) | (sign ^ next))
        }
        _ if word & 0xffe0_7c10 == 0xba00_0400 => {
            let mask = word & 15; // RMIF
            let rotated = reg.rotate_right((word >> 15) & 63) as u32;
            Some((nzcv & !mask) | (rotated & mask))
        }
        _ => None,
    }
}

pub(crate) const FPSR_IOC: u32 = 0x01;
const FPSR_IXC: u32 = 0x10;
const FPSR_IDC: u32 = 0x80;
const FPCR_FZ: u32 = 1 << 24;
const TOWARD_ZERO: u32 = 3;

#[derive(Clone, Copy)]
struct Format {
    fraction: u32,
    exponent: u32,
}

const SINGLE: Format = Format {
    fraction: 23,
    exponent: 8,
};
const DOUBLE: Format = Format {
    fraction: 52,
    exponent: 11,
};

// FRINT32/64. The result stays in the input floating-point format. Invalid
// conversions return -2^limit with IOC, including NaNs and infinities.
fn round_float(
    value: u64,
    format: Format,
    limit: u32,
    mode: u32,
    flush: bool,
    flags: &mut u32,
) -> u64 {
    let bits = format.fraction;
    let sign_bit = 1 << (bits + format.exponent);
    let sign = value & sign_bit;
    let negative = sign != 0;
    let bias = (1 << (format.exponent - 1)) - 1;
    let fraction_mask = (1 << bits) - 1;
    let fraction = value & fraction_mask;
    let biased = (value >> bits) & ((1 << format.exponent) - 1);
    let exponent = biased as i32 - bias;
    let least = sign_bit | ((bias as u64 + u64::from(limit)) << bits);

    if biased == 0 {
        if fraction == 0 {
            return value;
        }
        if flush {
            *flags |= FPSR_IDC;
            return sign;
        }
    }
    if exponent > limit as i32
        || (exponent == limit as i32 && exponent >= bits as i32 && value != least)
    {
        *flags |= FPSR_IOC;
        return least;
    }
    if exponent >= bits as i32 {
        return value;
    }

    // Below 0.5, every remaining input is nonzero but rounds to zero in
    // nearest-even mode. Larger magnitudes have at most bits+1 low bits.
    let (mut integer, inexact, nearest_up) = if exponent < -1 {
        (0, true, false)
    } else {
        let mantissa = (1 << bits) | fraction;
        let shift = (bits as i32 - exponent) as u32;
        let integer = mantissa >> shift;
        let half = 1 << (shift - 1);
        let low = mantissa & (2 * half - 1);
        (
            integer,
            low != 0,
            low > half || (low == half && integer & 1 != 0),
        )
    };
    if inexact {
        integer += u64::from(match mode {
            0 => nearest_up,
            1 => !negative,
            2 => negative,
            _ => false,
        });
    }
    if integer > (1u64 << limit) - u64::from(!negative) {
        *flags |= FPSR_IOC;
        return least;
    }
    if inexact {
        *flags |= FPSR_IXC;
    }
    if integer == 0 {
        return sign;
    }
    let top = 63 - integer.leading_zeros();
    sign | ((bias as u64 + u64::from(top)) << bits) | ((integer << (bits - top)) & fraction_mask)
}

// FJCVTZS truncates to the low 32 bits. Z denotes an exact int32 conversion,
// excluding negative zero. At 2^84 and above the low 32 bits are all zero.
fn javascript_int(bits: u64, flush: bool, flags: &mut u32) -> (u32, bool) {
    let negative = bits >> 63 != 0;
    let exponent = ((bits >> 52) & 0x7ff) as i32 - 1023;
    if exponent >= 84 {
        *flags |= FPSR_IOC;
        return (0, false);
    }
    if exponent < 0 {
        if bits << 1 == 0 {
            return (0, !negative);
        }
        *flags |= if exponent == -1023 && flush {
            FPSR_IDC
        } else {
            FPSR_IXC
        };
        return (0, false);
    }
    let fraction = bits & ((1 << 52) - 1);
    let mantissa = (1 << 52) | fraction;
    let magnitude = if exponent >= 52 {
        mantissa << (exponent - 52)
    } else {
        mantissa >> (52 - exponent)
    } as u32;
    let inexact = exponent < 52 && mantissa & ((1 << (52 - exponent)) - 1) != 0;
    let in_range = exponent < 31 || (exponent == 31 && negative && fraction >> 21 == 0);
    if !in_range {
        *flags |= FPSR_IOC;
    } else if inexact {
        *flags |= FPSR_IXC;
    }
    let value = if negative {
        magnitude.wrapping_neg()
    } else {
        magnitude
    };
    (value, in_range && !inexact)
}

pub fn is_rounding(word: u32) -> bool {
    word & 0xffff_fc00 == 0x1e7e_0000
        || word & 0xffbe_7c00 == 0x1e28_4000
        || word & 0x9fbf_ec00 == 0x0e21_e800
}

// fast_path.S and shim.rs consume the rounding result: destination in
// bits 7:0, accumulated FPSR bits in 15:8 and FJCVTZS's Z result in bit 16.
#[repr(u32)]
enum Destination {
    None,
    Vector,
    General,
}

// Preserve the original rounding.h codes checked by the Rosetta workload.
const _: () = {
    assert!(FPSR_IOC == 1 && FPSR_IXC == 16);
    assert!(Destination::None as u32 == 0);
    assert!(Destination::Vector as u32 == 1);
    assert!(Destination::General as u32 == 2);
};

pub fn round_registers(word: u32, value: &mut [u64; 2], fpcr: u32) -> u32 {
    let flush = fpcr & FPCR_FZ != 0;
    let mut flags = 0;
    if word & 0xffff_fc00 == 0x1e7e_0000 {
        let (integer, exact) = javascript_int(value[0], flush, &mut flags);
        value[0] = u64::from(integer);
        return Destination::General as u32 | (flags << 8) | (u32::from(exact) << 16);
    }
    let scalar = word & 0xffbe_7c00 == 0x1e28_4000;
    let wide = word & (1 << 22) != 0;
    let q = word & (1 << 30) != 0;
    if !scalar && (word & 0x9fbf_ec00 != 0x0e21_e800 || (wide && !q)) {
        return Destination::None as u32;
    }
    let (mode_bit, range_bit) = if scalar { (15, 16) } else { (29, 12) };
    let mode = if word & (1 << mode_bit) != 0 {
        (fpcr >> 22) & 3
    } else {
        TOWARD_ZERO
    };
    let limit = if word & (1 << range_bit) != 0 { 63 } else { 31 };
    for (index, half) in value.iter_mut().enumerate() {
        let input = *half;
        if index == 1 && (scalar || !q) {
            *half = 0;
        } else if wide {
            *half = round_float(input, DOUBLE, limit, mode, flush, &mut flags);
        } else {
            *half = round_float(input & 0xffff_ffff, SINGLE, limit, mode, flush, &mut flags);
            if !scalar {
                *half |= round_float(input >> 32, SINGLE, limit, mode, flush, &mut flags) << 32;
            }
        }
    }
    Destination::Vector as u32 | (flags << 8)
}
