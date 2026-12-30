//! FlagM liveness from kernel/translation/flag_sites.h at 15eaedfa.
//! Derived from Cam396's Project Malum. See ACKNOWLEDGMENTS.md and
//! third_party/licenses/cam396.txt.
//!
//! Rosetta often inverts carry just before another instruction overwrites
//! it. Follow all paths until each written flag is dead. As in the original,
//! a signal handler inspecting interrupted flags can observe the difference.
#![forbid(unsafe_code)]

use crate::arithmetic::{C, N, V, Z, flags};

const ALL: u32 = N | Z | C | V;
const WINDOW: u32 = 512;
const BEHIND: u32 = 192;
const STACK: usize = 32;
const STEPS: u32 = 2048;

enum Flow {
    Next,
    Jump(u32),
    Either(u32),
    Stop,
}

struct Usage {
    reads: u32,
    writes: u32,
    flow: Flow,
}

const fn next(reads: u32, writes: u32) -> Usage {
    Usage {
        reads,
        writes,
        flow: Flow::Next,
    }
}

const NONE: Usage = next(0, 0);
const SET: Usage = next(0, ALL);
const STOP: Usage = Usage {
    reads: 0,
    writes: 0,
    flow: Flow::Stop,
};

fn condition_reads(condition: u32) -> u32 {
    [Z, C, N, V, C | Z, N | V, N | Z | V, 0][((condition >> 1) & 7) as usize]
}

// Sign-extend a branch displacement in words for wrapping addition to the index.
fn displacement(word: u32, lsb: u32, width: u32) -> u32 {
    (((word << (32 - lsb - width)) as i32) >> (32 - width)) as u32
}

fn flagm_writes(word: u32) -> u32 {
    match word {
        0xd500_401f => C,
        0xd500_403f | 0xd500_405f => ALL,
        _ if word & 0xffff_bc1f == 0x3a00_080d => N | Z | V,
        _ if word & 0xffe0_7c10 == 0xba00_0400 => word & ALL,
        _ => 0,
    }
}

fn branches(word: u32) -> Usage {
    let flow = if word & 0xfc00_0000 == 0x1400_0000 {
        Flow::Jump(displacement(word, 0, 26))
    } else if word & 0x7e00_0000 == 0x3400_0000 {
        Flow::Either(displacement(word, 5, 19))
    } else if word & 0x7e00_0000 == 0x3600_0000 {
        Flow::Either(displacement(word, 5, 14))
    } else if word & 0xff00_0000 == 0x5400_0000 {
        // B.cond with condition 14 or 15 always jumps.
        let offset = displacement(word, 5, 19);
        let flow = if word & 15 >= 14 {
            Flow::Jump(offset)
        } else {
            Flow::Either(offset)
        };
        return Usage {
            reads: condition_reads(word),
            writes: 0,
            flow,
        };
    } else if word & 0xffff_ffe0 == 0xd53b_4200 {
        return next(ALL, 0); // MRS NZCV
    } else if word & 0xffff_ffe0 == 0xd51b_4200 {
        return SET; // MSR NZCV
    } else if word & 0xffff_e01f == 0xd503_201f
        || word & 0xffd0_0000 == 0xd510_0000
        || word & 0xffd8_0000 == 0xd508_0000
    {
        return NONE; // Hints, barriers, system registers and cache maintenance.
    } else {
        return STOP;
    };
    Usage {
        reads: 0,
        writes: 0,
        flow,
    }
}

fn usage(word: u32) -> Usage {
    if flags(word, 0, 0, false).is_some() {
        let reads = match word {
            0xd500_401f => C,
            0xd500_403f => Z | C,
            0xd500_405f => Z | C | V,
            _ => 0,
        };
        return next(reads, flagm_writes(word));
    }

    let arithmetic = if word >> 29 & 1 != 0 { ALL } else { 0 };
    let logical = if word >> 29 & 3 == 3 { SET } else { NONE };
    match word >> 25 & 15 {
        8 | 9 => match word >> 23 & 7 {
            2 => next(0, arithmetic), // ADDS, SUBS
            3 => STOP,                // Memory tags, MIN and MAX
            4 => logical,             // ANDS
            _ => NONE,
        },
        10 | 11 => branches(word),
        4 | 6 | 12 | 14 => {
            // CPY and SET can change flags. Other loads and stores cannot.
            if word & 0x3b20_0c00 == 0x1900_0400 {
                STOP
            } else {
                NONE
            }
        }
        5 | 13 => match word & 0x1f00_0000 {
            0x0a00_0000 => logical, // ANDS, BICS
            0x0b00_0000 => next(0, arithmetic),
            0x1b00_0000 => NONE, // Multiply
            _ => match word >> 21 & 0xff {
                0xd0 if word & 0xfc00 == 0 => next(C, arithmetic), // ADC, SBC
                0xd2 => next(condition_reads(word >> 12), ALL),    // CCMP, CCMN
                0xd4 => next(condition_reads(word >> 12), 0),      // CSEL
                0xd6 => next(0, arithmetic),                       // One or two operands, SUBPS
                _ => STOP,
            },
        },
        7 | 15 => {
            if word & 0xff20_fc07 == 0x1e20_2000 || word & 0xffff_fc00 == 0x1e7e_0000 {
                SET // FCMP, FJCVTZS
            } else {
                match word & 0xff20_0c00 {
                    0x1e20_0400 => next(condition_reads(word >> 12), ALL),
                    0x1e20_0c00 => next(condition_reads(word >> 12), 0),
                    _ => NONE,
                }
            }
        }
        _ => STOP,
    }
}

// Both calling conventions leave the flags undefined across calls and
// returns. Recognize a BL only after Rosetta's x86 return-address push or RET.
fn call_boundary(at: u32, word: u32, read: &impl Fn(u32) -> Option<u32>) -> bool {
    let ret = |w: u32| w & 0xffff_fc1f == 0xd65f_0000;
    ret(word)
        || (word & 0xfc00_0000 == 0x9400_0000
            && at != 0
            && read(at - 1).is_some_and(|before| before == 0xf81f_8c98 || ret(before)))
}

// Both bounded tables have 32 entries. Initialize them together so EL1
// does not pull in the compiler's memset. The visited masks and pending
// branches still have independent indices. Only pending[0] starts live.
#[derive(Clone, Copy)]
struct Scratch {
    followed: u64,
    pending: (u32, u32),
}

const _: () = assert!(WINDOW as usize / 16 == STACK && size_of::<Scratch>() == 16);

/// A failed read or an unresolved path leaves the instruction in place.
/// The reader supplies one live 16 KiB page, indexed in instruction words.
pub(crate) fn prove_unused(site: u32, read: impl Fn(u32) -> Option<u32>) -> Option<()> {
    // Recognition and the initial write mask are separate volatile reads.
    flags(read(site)?, 0, 0, false)?;
    let first = site.saturating_sub(BEHIND);
    let mut scratch = [Scratch {
        followed: 0,
        pending: (site.wrapping_add(1), flagm_writes(read(site)?)),
    }; STACK];
    let mut depth = 1;
    let mut steps = 0;
    while depth != 0 {
        depth -= 1;
        let (mut at, mut live) = scratch.get(depth)?.pending;
        while live != 0 {
            let slot = at.wrapping_sub(first);
            if slot >= WINDOW || steps == STEPS {
                return None;
            }
            steps += 1;
            // Each instruction has four bits for flags already followed.
            let seen = &mut scratch[(slot >> 4) as usize].followed;
            let shift = (slot & 15) * 4;
            live &= !(*seen >> shift) as u32 & ALL;
            if live == 0 {
                break;
            }
            *seen |= u64::from(live) << shift;

            let word = read(at)?;
            let usage = usage(word);
            if matches!(usage.flow, Flow::Stop) {
                if call_boundary(at, word, &read) {
                    break;
                }
                return None;
            }
            if usage.reads & live != 0 {
                return None;
            }
            live &= !usage.writes;
            // Follow fallthrough first. A branch to an earlier instruction
            // uses the same wrapping word offset as the native scanner.
            match usage.flow {
                Flow::Jump(offset) => at = at.wrapping_add(offset),
                Flow::Either(offset) if live != 0 => {
                    scratch.get_mut(depth)?.pending = (at.wrapping_add(offset), live);
                    depth += 1;
                    at = at.wrapping_add(1);
                }
                _ => at = at.wrapping_add(1),
            }
        }
    }
    Some(())
}
