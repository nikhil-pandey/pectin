//! FEAT_LSE2 emulation from kernel/translation/unaligned.c and unaligned.h.
//! Includes work from Cam396's Project Malum. See ACKNOWLEDGMENTS.md.

use crate::arithmetic;
use crate::context::Context;
use crate::hardware::El1;
use crate::memory::{self, Fault};

// Yield back to EL0 under contention so the thread can be stopped.
const ATOMIC_TRIES: usize = 64;

pub fn without_tag(address: u64) -> u64 {
    if address & (1 << 55) == 0 {
        address & 0x00ff_ffff_ffff_ffff
    } else {
        address
    }
}

pub fn is_unaligned_atomic(address: u64, width: u32) -> bool {
    address & u64::from(width - 1) != 0
        && (address & 15) + u64::from(width) <= 16
        && address < 1 << 47
}

#[derive(PartialEq, Eq)]
enum Operation {
    Add,
    Clear,
    Xor,
    Set,
    SignedMax,
    SignedMin,
    Max,
    Min,
    Swap,
    CompareSwap,
    Store,
    Load,
}

// Only decode constructs an access. Its full span fits in one aligned
// 16-byte block in the user address range, including any signed offset.
pub struct Access {
    operation: Operation,
    width: u32,
    operand: u32,
    result: u32,
    sign_extend: u32,
    address: u64,
}

impl Access {
    fn decode(state: &Context, word: u32) -> Option<Self> {
        let size = word >> 30;
        let width = 1 << size;
        let mut offset = 0;
        let mut sign_extend = 0;
        let operation = if word & 0x3f20_8c00 == 0x3820_0000 {
            match (word >> 12) & 7 {
                0 => Operation::Add,
                1 => Operation::Clear,
                2 => Operation::Xor,
                3 => Operation::Set,
                4 => Operation::SignedMax,
                5 => Operation::SignedMin,
                6 => Operation::Max,
                _ => Operation::Min,
            }
        } else if word & 0x3f20_fc00 == 0x3820_8000 {
            Operation::Swap
        } else if word & 0x3fa0_7c00 == 0x08a0_7c00 {
            Operation::CompareSwap
        } else if word & 0x3fff_fc00 == 0x089f_fc00 {
            Operation::Store // STLR
        } else if matches!(word & 0x3fff_fc00, 0x08df_fc00 | 0x38bf_c000) {
            Operation::Load // LDAR, LDAPR
        } else if word & 0x3f20_0c00 == 0x1900_0000 {
            // STLUR, LDAPUR and the signed LDAPURS forms.
            let opc = (word >> 22) & 3;
            if opc >= 2 {
                if size + opc >= 5 {
                    return None;
                }
                sign_extend = opc;
            }
            offset = i64::from(((word >> 12) & 511) ^ 256) - 256;
            if opc == 0 {
                Operation::Store
            } else {
                Operation::Load
            }
        } else {
            return None;
        };
        let address = without_tag(state.base(word >> 5).wrapping_add_signed(offset));
        if !is_unaligned_atomic(address, width) {
            return None;
        }
        let result = word & 31;
        let operand = if operation == Operation::Store {
            result
        } else {
            (word >> 16) & 31
        };
        Some(Self {
            operation,
            width,
            operand,
            result,
            sign_extend,
            address,
        })
    }

    pub fn pair(&self) -> bool {
        (self.address & 7) + u64::from(self.width) > 8
    }

    pub fn base(&self) -> u64 {
        self.address & if self.pair() { !15 } else { !7 }
    }

    fn replacement(&self, old: u64, operand: u64, swap: u64) -> u64 {
        // Compare only the selected bytes with their sign at bit 63.
        let unused = 64 - 8 * self.width;
        let a = old << unused;
        let b = operand << unused;
        match self.operation {
            Operation::Add => old.wrapping_add(operand),
            Operation::Clear => old & !operand,
            Operation::Xor => old ^ operand,
            Operation::Set => old | operand,
            Operation::SignedMax if (a as i64) > (b as i64) => old,
            Operation::SignedMin if (a as i64) < (b as i64) => old,
            Operation::Max if a > b => old,
            Operation::Min if a < b => old,
            Operation::CompareSwap if a == b => swap,
            Operation::CompareSwap | Operation::Load => old,
            _ => operand,
        }
    }

    fn execute(&self, el1: &El1, operand: u64, swap: u64) -> Option<u64> {
        let load = self.operation == Operation::Load;
        let shift = 8 * (self.address - self.base());
        let mask = u64::MAX >> (64 - 8 * self.width);
        let mut before = el1.user_read(self)?;
        for _ in 0..ATOMIC_TRIES {
            let old = (before >> shift) as u64 & mask;
            if load && !self.pair() {
                return Some(old); // One LDAR.
            }
            let now = if usable(el1.at_el0(self.address, true)) {
                let new = self.replacement(old, operand, swap) & mask;
                let value = (before & !(u128::from(mask) << shift)) | (u128::from(new) << shift);
                el1.user_swap(self, before, value)?
            } else if load {
                // A pair needs CASP for a single atomic observation. On read-only
                // memory two equal reads can miss a change undone in between.
                el1.user_read(self)?
            } else {
                return None;
            };
            if now == before {
                return Some(old);
            }
            before = now;
        }
        None
    }
}

// Other memory types can cause an external abort during compare-and-swap.
fn usable(par: u64) -> bool {
    par & 1 == 0 && par >> 56 == 0xff
}

pub fn emulate(el1: &El1, state: &mut Context) -> Result<(), Fault> {
    if el1.translated() {
        return Err(Fault::Unhandled);
    }
    let word = el1.copy_instruction(state.pc).ok_or(Fault::Unhandled)?;
    let access = Access::decode(state, word).ok_or(Fault::Unhandled)?;
    let store = access.operation != Operation::Load;
    let par = el1.at_el0(access.address, store);
    if par & 1 != 0 {
        // The alignment fault preceded a demand page or copy-on-write fault.
        return Err(Fault::Abort {
            address: access.address,
            syndrome: memory::syndrome(par, store),
        });
    }
    if !usable(par) {
        return Err(Fault::Unhandled);
    }

    let Some(mut old) = access.execute(el1, state.reg(access.operand), state.reg(access.result))
    else {
        return Ok(()); // Retry at the original PC after a race or fault.
    };
    if access.sign_extend != 0 {
        old = arithmetic::extend_load(old, access.width, access.sign_extend);
    }
    match access.operation {
        Operation::CompareSwap => state.set_reg(access.operand, old),
        Operation::Store => {}
        _ => state.set_reg(access.result, old),
    }
    state.pc = state.pc.wrapping_add(4);
    Ok(())
}
