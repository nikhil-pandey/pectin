//! EL0 register and slow-path checks from tests/cpu/fast_path.c at 533d37be.
use super::Random;
use super::console::{byte, print};
use Path::{Fast, Xnu};
use core::mem::offset_of;

mod native;
mod reference;

const FP_ON: u64 = 3 << 20;
const FP_EL1: u64 = 1 << 20;
const BASE: u64 = 0x4000_0000;
const KEPT_SITES: usize = 16384;

#[repr(C)]
#[derive(Clone, Copy)]
struct User {
    x: [u64; 31],
    elr: u64,
    spsr: u64,
    esr: u64,
    fpsr: u64,
    fpcr: u64,
    v: [[u64; 2]; 32],
}

const _: () = {
    use crate::float::Operands;
    assert!(size_of::<Operands>() == 48 && align_of::<Operands>() == 8);
    assert!(offset_of!(Operands, vn) == 16 && offset_of!(Operands, vm) == 32);
    assert!(offset_of!(User, elr) == 248 && offset_of!(User, spsr) == 256);
    assert!(offset_of!(User, esr) == 264 && offset_of!(User, fpsr) == 272);
    assert!(offset_of!(User, fpcr) == 280 && offset_of!(User, v) == 288);
    assert!(size_of::<User>() == 800);
    assert!(KEPT_SITES == 0x4000);
};

fn print_hex(value: u64) {
    for i in (0..16).rev() {
        byte(b"0123456789abcdef"[((value >> (4 * i)) & 15) as usize]);
    }
    byte(b' ');
}

impl Random {
    fn registers(&mut self, elr: u64) -> User {
        let x = core::array::from_fn(|_| {
            let full = self.next() & 3 != 0;
            let value = self.next();
            if full { value } else { value & 0x1ffff }
        });
        let mut v = [[0; 2]; 32];
        for (i, slot) in v.as_flattened_mut().iter_mut().enumerate() {
            let mut r = self.next();
            if self.next() & 1 == 0 {
                r &= u64::MAX << 44;
            }
            // Random bits, or doubles and singles near 2^-4 through 2^67.
            *slot = match i % 3 {
                0 => r,
                1 => (r & !(0x7ff << 52)) | ((1019 + r % 71) << 52),
                _ => {
                    (r & !0x7f80_0000_7f80_0000)
                        | ((123 + r % 71) << 23)
                        | ((123 + (r >> 8) % 71) << 55)
                }
            };
        }
        User {
            x,
            v,
            elr,
            esr: 0,
            spsr: (self.next() & 15) << 28,
            fpsr: self.next() & 0x9f,
            fpcr: (self.next() & 7) << 22,
        }
    }
}

#[derive(Clone, Copy)]
enum Path {
    Fast,
    Xnu,
}

struct Workload {
    rng: Random,
    cases: u32,
    failures: u32,
}

impl Workload {
    fn check(&mut self, word: u32, path: Path) {
        let before = self.rng.registers(native::prepare(word));
        let mut want = before;
        reference::emulate(&mut want, word, native::translated());
        let (after, slow) = native::execute(&before);
        self.cases += 1;
        if after.elr == want.elr + 4
            && after.spsr >> 28 == want.spsr >> 28
            && after.fpsr == want.fpsr
            && after.fpcr == want.fpcr
            && slow == u32::from(matches!(path, Xnu))
            && after.x == want.x
            && after.v == want.v
        {
            return;
        }
        self.failures += 1;
        if self.failures <= 10 {
            print("FAIL ");
            print_hex(word.into());
            print(if slow != 0 {
                "in XNU\n"
            } else {
                "in the fast path\n"
            });
        }
    }

    fn flags(&mut self, path: Path) {
        for word in [0xd500_401f, 0xd500_403f, 0xd500_405f] {
            self.check(word, path);
        }
        for i in 0..128 {
            let n = (i & 31) << 5;
            self.check(0x3a00_080d | n, path);
            self.check(0x3a00_480d | n, path);
            let shift = (self.rng.next() as u32 & 63) << 15;
            let mask = self.rng.next() as u32 & 15;
            self.check(0xba00_0400 | shift | n | mask, path);
        }
    }

    fn rounding(&mut self, path: Path, rounds: u32) {
        for i in 0..32 * rounds {
            let registers = [
                ((i & 31) << 5) | (self.rng.next() as u32 & 31),
                ((self.rng.next() as u32 & 31) << 5) | (i & 31),
            ];
            for regs in registers {
                let r = self.rng.next() as u32;
                let wide = r & 1;
                self.check(0x1e7e_0000 | regs, path);
                self.check(
                    0x1e28_4000 | (wide << 22) | (((r >> 1) & 3) << 15) | regs,
                    path,
                );
                self.check(
                    0x0e21_e800
                        | (wide << 22)
                        | ((wide | ((r >> 1) & 1)) << 30)
                        | (((r >> 2) & 1) << 29)
                        | (((r >> 3) & 1) << 12)
                        | regs,
                    path,
                );
            }
        }
    }

    fn x86(&mut self, path: Path, rounds: u32) {
        for i in 0..32 * rounds {
            let wide = (self.rng.next() as u32 & 1) << 22;
            let d = i & 31;
            let n = self.rng.next() as u32 & 31;
            let m = self.rng.next() as u32 & 31;
            for op in 0..6 {
                let base = 0x9e20_0800 | wide | (op << 12);
                self.check(base | (m << 16) | (n << 5) | d, path);
                self.check(base | (d << 16) | (m << 5) | n, path);
            }
            for op in 3..16 {
                if (0xdf38 >> op) & 1 != 0 && op != 4 + (wide >> 22) {
                    self.check(0x9e20_4000 | wide | (op << 15) | (d << 5) | d, path);
                }
            }
            for base in [0x5ea0_e400, 0x5e20_ec00, 0x5ea0_ec00] {
                self.check(base | wide | (d << 16) | (n << 5) | d, path);
            }
        }
    }

    fn run(&mut self) {
        self.flags(Fast);
        self.rounding(Fast, 40);
        self.check(0, Xnu);
        self.check(0x0400_0000, Xnu);
        for r in (0..32).step_by(5) {
            self.check(0x0e61_e800 | (r << 5) | (31 - r), Xnu);
        }
        self.x86(Xnu, 1);

        // FP disabled at EL0, or at both levels.
        native::cpacr(0);
        self.rounding(Xnu, 1);
        self.check(0xd500_401f, Fast);
        native::cpacr(FP_EL1);
        self.rounding(Xnu, 1);
        native::cpacr(FP_ON);

        // Translated threads require a binding before using the fast path.
        native::thread(1, 0);
        self.flags(Xnu);
        self.rounding(Xnu, 1);
        self.x86(Xnu, 1);
        native::thread(1, u64::MAX);
        self.flags(Fast);
        self.rounding(Fast, 1);
        self.x86(Fast, 10);
        native::thread(0, 0);

        // An empty or colliding kept-site slot sends the word to the shim.
        let pa = native::publish_table();
        let slot = (((pa >> 2) ^ (pa >> 16)) as usize) & (KEPT_SITES - 1);
        self.flags(Xnu);
        self.rounding(Fast, 1);
        native::keep(slot ^ 1, pa);
        self.check(0xd500_401f, Xnu);
        native::keep(slot, pa);
        self.flags(Fast);

        // Outside the direct map, then the alternate address lookup.
        native::range_size(0x1000);
        self.check(0xd500_401f, Xnu);
        native::range_size(0);
        native::direct_map(BASE, BASE);
        self.check(0xd500_401f, Fast);
        self.rounding(Fast, 1);
        native::direct_map(BASE, 0x1000);
        self.check(0xd500_401f, Xnu);
        native::direct_map(0, BASE);
        self.check(0xd500_401f, Xnu);
        if self.failures != 0 || self.cases < 1000 {
            print("FAIL fast path\n");
        } else {
            print("PASS fast path for undefined instructions\n");
        }
    }
}
