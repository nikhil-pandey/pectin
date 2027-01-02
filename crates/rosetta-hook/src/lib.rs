//! Replace instructions emitted by Rosetta that require Apple floating-point
//! behavior or other features missing on the Cortex-A76. The undefined marks
//! used for EL1 emulation come from Cam396's Project Malum.

// Only the freestanding assembly hook uses the emit_word ABI. Hosted workloads
// call translate directly with their own checked instruction buffers.
#![cfg(any(test, target_os = "none"))]
#![no_std]
#![deny(unsafe_code)]
#![deny(unsafe_op_in_unsafe_fn)]
#![deny(clippy::undocumented_unsafe_blocks)]

#[cfg(not(target_os = "none"))]
extern crate std;

#[cfg(not(test))]
mod ffi;
#[cfg(all(test, rosetta_probe))]
mod probe;
#[cfg(all(test, not(rosetta_probe)))]
mod tests;

#[cfg(not(test))]
use ffi::Code;
#[cfg(all(test, rosetta_probe))]
use probe::Code;
#[cfg(all(test, not(rosetta_probe)))]
use tests::Code;

// XMM0..15 live in v0..15. Rosetta borrows v24 and up for temporary values.
// Use v30 and v31 only when free. Rosetta never uses x30 between calls.
const MASK: u32 = 30;
const RESULT: u32 = 31;
const LINK: u32 = 30;
const ZERO: u32 = 31;
const WIDE: u32 = 1 << 22;
const MARK: u32 = 1 << 31;
const SEARCH: usize = 256;

// INS Vd.S[0], V31.S[0] or Vd.D[0], V31.D[0]. The ignored bit 11
// distinguishes our inserts from Rosetta's.
const INSERT: u32 = 0x6e000fe0;

const fn registers(d: u32, n: u32, m: u32) -> u32 {
    m << 16 | n << 5 | d
}

fn is_arithmetic(word: u32) -> bool {
    // FMUL FDIV FADD FSUB FMAX FMIN
    word & 0xffa00c00 == 0x1e200800 && (word >> 12 & 15) <= 5
}

fn is_unary(word: u32) -> bool {
    // FSQRT FCVT FRINTN/P/M/Z/A/X/I
    let opcode = word >> 15 & 63;
    word & 0xffa07c00 == 0x1e204000 && opcode <= 15 && (0xdf38 >> opcode & 1) != 0
}

fn uses_borrowed(word: u32) -> bool {
    if word & 0x0e000000 == 0x0c000000 {
        // FP loads and stores can name a second register.
        return word & 31 >= MASK || (word & 0x38000000 == 0x28000000 && word >> 10 & 31 >= MASK);
    }
    if word & 0x0e000000 != 0x0e000000 || word & 31 < MASK {
        return false;
    }
    let converts = word & 0x5f20fc00 == 0x1e200000;
    if converts && !matches!(word >> 16 & 7, 2 | 3 | 7) || word & 0xbfe0fc00 == 0x0e003c00 {
        return false; // Conversion or UMOV to a general register.
    }
    word >> 5 & 31 != LINK || !(converts || word & 0xffe0fc00 == 0x4e000c00)
}

// Recognize the spans we emitted ourselves. An incomplete span cannot establish
// that the scratch registers are free, so stop before reading past the buffer.
fn before_insert(mut history: &[u32]) -> Option<&[u32]> {
    let (&last, rest) = history.split_last()?;
    if last >> 10 == (0x4ea01c00 >> 10 | (last >> 16 & 31) << 6) {
        history = rest; // MOV before the final insert
    }
    let &before = history.last()?;
    let count = if is_arithmetic(before & !MARK) || is_unary(before & !MARK) {
        if before & MARK != 0 { 5 } else { 1 }
    } else if before & 0xffe0fc00 == 0x2e601c00 {
        2 // FCMGT and BSL
    } else {
        1
    };
    history.get(..history.len().checked_sub(count)?)
}

fn can_borrow(mut history: &[u32]) -> bool {
    let first = history.len().saturating_sub(SEARCH);
    while history.len() > first {
        let Some((&word, rest)) = history.split_last() else {
            break;
        };
        history = rest;
        if word & 0xfff3ffe0 == INSERT {
            let Some(earlier) = before_insert(history) else {
                return false;
            };
            history = earlier;
        } else if word & 0xbfffffe0 == 0x2ee01c00 | registers(0, RESULT, MASK) {
            // Walk back from a rounding BIF to its preceding FCVTZS.
            loop {
                let Some((&prior, rest)) = history.split_last() else {
                    return false;
                };
                history = rest;
                if prior & 0x7fbffc1f == 0x1e380000 | ZERO
                    || prior & 0xbfbffc1f == 0x0ea1b800 | RESULT
                {
                    break;
                }
            }
        } else if uses_borrowed(word) {
            return false;
        }
    }
    true
}

fn insert(code: &mut Code<'_>, d: u32, wide: bool) {
    code.append(INSERT | (if wide { 8 } else { 4 }) << 16 | d);
}

// Compute into v31. If the result is NaN, EL1 supplies the x86 NaN instead.
fn append_checked(code: &mut Code<'_>, word: u32) {
    code.append(word | RESULT);
    code.append(0x5e20e400 | (word & WIDE) | registers(MASK, RESULT, RESULT)); // FCMEQ
    code.append(0x1e260000 | registers(LINK, MASK, 0)); // FMOV W30, S30
    code.append(0x37000000 | 2 << 5 | LINK); // TBNZ W30, #0, .+8
    code.append(word | RESULT | MARK);
}

fn append_arithmetic(code: &mut Code<'_>, word: u32, d: u32, n: u32, m: u32) {
    let opcode = word >> 12 & 15;
    if opcode < 4 {
        append_checked(code, word & !31);
    } else {
        // x86 returns the second operand unless the comparison is true.
        let comparison = if opcode == 4 {
            registers(RESULT, n, m)
        } else {
            registers(RESULT, m, n)
        };
        code.append(0x7ea0e400 | (word & WIDE) | comparison); // FCMGT
        code.append(0x2e601c00 | registers(RESULT, n, m)); // BSL
    }
    if d != n {
        code.append(0x4ea01c00 | registers(d, n, n)); // MOV
    }
    insert(code, d, word & WIDE != 0);
}

// FRINT32 and FRINT64 return -2^31 or -2^63 for NaN and out-of-range results.
fn append_rounding(code: &mut Code<'_>, word: u32, d: u32, n: u32, vector: bool) -> bool {
    let wide = word & WIDE;
    let q = if vector { word & (1 << 30) } else { 0 };
    let exact = word >> (if vector { 29 } else { 15 }) & 1 != 0;
    let far = word >> (if vector { 12 } else { 16 }) & 1 != 0;
    if vector && (if wide != 0 { q == 0 } else { far }) {
        return false;
    }

    // FCVTZS sets exception flags. FRINTZ or FRINTX supplies the rounded value.
    let round = match (vector, exact) {
        (true, true) => 0x2e219800,
        (true, false) => 0x0ea19800,
        (false, true) => 0x1e274000,
        (false, false) => 0x1e25c000,
    } | q
        | wide
        | registers(d, n, 0);
    let from = if exact { d } else { n };
    let convert = 0x1e380000 | u32::from(far) << 31 | wide | ZERO;
    if exact {
        code.append(round);
    }
    if vector && wide != 0 && !far {
        code.append(convert | from << 5);
        code.append(0x4e183c00 | registers(LINK, from, 0)); // MOV X30, Vn.D[1]
        code.append(0x9e670000 | registers(RESULT, LINK, 0)); // FMOV D31, X30
        code.append(convert | RESULT << 5);
    } else if vector {
        code.append(0x0ea1b800 | q | wide | RESULT | from << 5);
    } else {
        code.append(convert | from << 5);
    }
    if !exact {
        code.append(round);
    }

    // Compare the magnitude of the limit with the magnitude of the result.
    let (limit, load) = if wide != 0 {
        let bits = if far { 0xc3e0 } else { 0xc1e0 };
        (
            0xd2e00000 | bits << 5,
            if vector { 0x4e080c00 } else { 0x9e670000 },
        )
    } else {
        let bits = if far { 0xdf00 } else { 0xcf00 };
        (
            0x52a00000 | bits << 5,
            if vector { 0x4e040c00 } else { 0x1e270000 },
        )
    };
    code.append(limit | LINK);
    code.append(load | registers(RESULT, LINK, 0)); // DUP or FMOV
    let compare = if vector { 0x2ea0ec00 | q } else { 0x7ea0ec00 };
    code.append(compare | wide | registers(MASK, RESULT, d)); // FACGT
    code.append(0x2ee01c00 | q | registers(d, RESULT, MASK)); // BIF
    true
}

// UBFX or SBFX of NZCV bit 26 reads Apple's parity flag. After FCMP use V
// (bit 28) instead. Stop if another instruction wrote the same register.
fn with_parity(history: &[u32], word: u32) -> u32 {
    let status = 0xd53b4200 | (word >> 5 & 31); // MRS Xn, NZCV
    for &before in history.iter().rev().take(4) {
        if before == status {
            return word + 0x00020800;
        }
        if (before ^ status) & 31 == 0 {
            break;
        }
    }
    word
}

fn translate(code: &mut Code<'_>, word: u32) {
    let d = word & 31;
    let n = word >> 5 & 31;
    let m = word >> 16 & 31;
    let wide = word & WIDE != 0;
    if is_arithmetic(word) {
        if d < MASK && n < MASK && m < MASK && can_borrow(code.history()) {
            append_arithmetic(code, word, d, n, m);
        } else {
            code.append(word | MARK);
        }
        return;
    }

    // Unary and compare instructions only have to preserve the high lanes
    // when writing an XMM register in place.
    if is_unary(word) && d == n && d < 16 {
        if !can_borrow(code.history()) {
            code.append(word | MARK);
            return;
        }
        let opcode = word >> 15 & 15;
        if opcode == 3 {
            append_checked(code, word & !31);
        } else {
            code.append(word | RESULT);
        }
        let wide_result = match opcode {
            4 => false,
            5 => true,
            _ => wide,
        };
        insert(code, d, wide_result);
        return;
    }
    let ordered = word & (1 << 29) != 0;
    if word & 0xdf20fc00 == 0x5e20e400 && d == m && d < 16 && (ordered || word & (1 << 23) == 0) {
        if n < MASK && can_borrow(code.history()) {
            code.append(word | RESULT);
            insert(code, d, wide);
        } else if ordered {
            code.append((word & !(1 << 29)) | 1 << 11); // FCMGE or FCMGT
        } else {
            code.append(word | 1 << 23); // FCMEQ
        }
        return;
    }

    let vector = word & 0x9fbfec00 == 0x0e21e800;
    if (word & 0xffbe7c00 == 0x1e284000 || vector)
        && d < MASK
        && n < MASK
        && can_borrow(code.history())
        && append_rounding(code, word, d, n, vector)
    {
        return;
    }

    // AXFLAG after FCMP keeps V set for unordered comparisons.
    if word == 0xd500405f
        && code
            .history()
            .last()
            .is_some_and(|w| w & 0xff20fc07 == 0x1e202000)
    {
        code.append(0x9a9f17fe); // CSET X30, EQ
        code.append(0xda9eb3fe); // CSINV X30, XZR, X30, LT
        code.append(0xba427bc5); // CCMN X30, #2, #5, VC
    } else if word & 0x3fbffc00 == 0x131a6800 {
        code.append(with_parity(code.history(), word));
    } else {
        code.append(word);
    }
}
