//! XNU's 26B131 arm_context_t. The general save area is always present on
//! an AArch64 user fault. Only a 0x17 NEON header permits access to the Q slots.
#![allow(
    unsafe_code,
    reason = "volatile access to exception-frame register slots"
)]

use core::mem::{MaybeUninit, offset_of};
use core::ptr;

pub type Vector = [u64; 2];

#[repr(C)]
pub struct Context {
    pub flavor: u32,
    count: MaybeUninit<u32>,
    // x0..x30 and SP are contiguous. Encoding 31 is SP only for addresses.
    regs: [u64; 32],
    pub pc: u64,
    pub cpsr: u32,
    pad: MaybeUninit<u32>,
    far: MaybeUninit<u64>,
    esr: MaybeUninit<u32>,
    reserved: [MaybeUninit<u8>; 12],
    neon_flavor: u32,
    neon_header: [MaybeUninit<u8>; 12],
    neon: MaybeUninit<Neon>,
}

// The EL0 entry at 0xfffffe0009ece420 saves Q0..31, FPSR and FPCR here.
// XNU restores these same slots at 0xfffffe0009eceb24 on return to EL0.
#[repr(C)]
pub struct Neon {
    q: [Vector; 32],
    fpsr: u32,
    fpcr: u32,
}

const _: () = {
    assert!(offset_of!(Context, regs) == 8);
    assert!(offset_of!(Context, pc) == 0x108);
    assert!(offset_of!(Context, cpsr) == 0x110);
    assert!(offset_of!(Context, far) == 0x118);
    assert!(offset_of!(Context, esr) == 0x120);
    assert!(offset_of!(Context, neon_flavor) == 0x130);
    assert!(offset_of!(Context, neon) == 0x140);
    assert!(offset_of!(Neon, fpsr) == 0x200);
    assert!(offset_of!(Neon, fpcr) == 0x204);
    assert!(align_of::<Context>() == 8 && size_of::<Context>() == 0x348);
};

impl Context {
    pub fn reg(&self, encoding: u32) -> u64 {
        if encoding & 31 == 31 {
            0
        } else {
            self.base(encoding)
        }
    }

    pub fn base(&self, encoding: u32) -> u64 {
        self.regs[(encoding & 31) as usize]
    }

    pub fn set_reg(&mut self, encoding: u32, value: u64) {
        if encoding & 31 != 31 {
            self.set_base(encoding, value);
        }
    }

    pub fn set_base(&mut self, encoding: u32, value: u64) {
        self.regs[(encoding & 31) as usize] = value;
    }

    pub fn abort(&mut self, address: u64, syndrome: u32) {
        self.far.write(address);
        self.esr.write(syndrome);
    }

    pub fn neon(&mut self) -> Option<&mut Neon> {
        self.neon_and_pc().map(|(neon, _)| neon)
    }

    pub fn neon_and_pc(&mut self) -> Option<(&mut Neon, &mut u64)> {
        // SAFETY: The EL0 frame includes the initialized NEON flavor field.
        if unsafe { ptr::read_volatile(&self.neon_flavor) } != 0x17 {
            return None;
        }
        // SAFETY: The 26B131 arm_context_t contract above requires all Q and
        // FP slots to be initialized for this flavor. The entry owns the frame.
        Some((unsafe { self.neon.assume_init_mut() }, &mut self.pc))
    }
}

impl Neon {
    pub fn read(&self, encoding: u32) -> Vector {
        let q = &self.q[(encoding & 31) as usize];
        // SAFETY: Both naturally aligned words belong to this saved Q register.
        unsafe { [ptr::read_volatile(&q[0]), ptr::read_volatile(&q[1])] }
    }

    pub fn write(&mut self, encoding: u32, value: Vector) {
        let q = &mut self.q[(encoding & 31) as usize];
        // SAFETY: The exception owns both aligned halves until return to XNU.
        unsafe {
            ptr::write_volatile(&mut q[0], value[0]);
            ptr::write_volatile(&mut q[1], value[1]);
        }
    }

    pub fn fpcr(&self) -> u32 {
        // SAFETY: The initialized FPCR slot belongs to this validated frame.
        unsafe { ptr::read_volatile(&self.fpcr) }
    }

    pub fn add_flags(&mut self, flags: u32) {
        // SAFETY: The exception owns the initialized FPSR slot exclusively.
        unsafe {
            let old = ptr::read_volatile(&self.fpsr);
            ptr::write_volatile(&mut self.fpsr, old | flags);
        }
    }
}
