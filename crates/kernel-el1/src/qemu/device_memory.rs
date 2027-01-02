//! LDAPUR and STLUR of RAM and devices with the MMU off, from
//! tests/cpu/device_memory.c at 3eb82d8a. AT returns the original address.
use super::{Frame, HANDLED, UNHANDLED};
use core::sync::atomic::{AtomicU32, Ordering};

const RAM: u64 = 0x4000_0000;
const BYTES: u64 = 0x0800_0000;
const LAST: u64 = RAM + BYTES - 1;
const VALUE: u64 = 0x0102_0304_0506_0708;
const DEVICES: [u64; 5] = [
    0x0900_0000,
    RAM - 8,
    RAM + BYTES,
    0xa80c_3010,
    0x1b_8000_0000,
];

pub(crate) static GPHYS_BASE: u64 = RAM;
pub(crate) static REAL_PHYS_SIZE: u64 = BYTES;
pub(crate) static mut KEPT_SITES: *mut u64 = core::ptr::null_mut();
static PANICS: AtomicU32 = AtomicU32::new(0);
pub(crate) use native::xnu_phystokv;

fn emulate(frame: &mut Frame, instruction: u32, address: u64) -> i32 {
    native::set_code(instruction | (1 << 5) | 2); // X2, [X1]
    *frame = Frame {
        flavor: 0x15,
        pc: native::pc(),
        ..Frame::default()
    };
    frame.x[1] = address;
    frame.x[2] = VALUE;
    native::handle(frame)
}

fn test() -> Result<(), &'static str> {
    native::absent_banks();
    let mut frame = Frame::default();
    let memory = native::memory();
    for size in 0..4 {
        let store = 0x1900_0000 | (size << 30);
        let load = store | (1 << 22);
        if emulate(&mut frame, load, memory) != HANDLED || frame.pc != native::pc() + 4 {
            return Err("load");
        }
        if emulate(&mut frame, store, memory + 8) != HANDLED {
            return Err("store");
        }
        for device in DEVICES {
            for word in [store, load] {
                if emulate(&mut frame, word, device) != UNHANDLED {
                    return Err("device");
                }
                if frame.pc != native::pc() || frame.x[2] != VALUE {
                    return Err("registers");
                }
            }
        }
        if size != 0 {
            // The first byte is in RAM and the rest of the access is outside it.
            if emulate(&mut frame, load, LAST) != UNHANDLED {
                return Err("end of RAM");
            }
            native::mark_last();
            if emulate(&mut frame, store, LAST) != UNHANDLED || native::last() != 0x5a {
                return Err("partial store");
            }
        }
    }
    if native::stored() != VALUE {
        return Err("stored value");
    }
    frame.pc = DEVICES[0];
    if native::handle(&mut frame) != UNHANDLED {
        return Err("code");
    }
    if PANICS.load(Ordering::Relaxed) != 0 {
        return Err("phystokv");
    }
    Ok(())
}

#[allow(
    unsafe_code,
    reason = "single-core EL1 fixture and physical RAM aliases"
)]
mod native {
    use super::*;
    use crate::entry;
    use crate::qemu::console::{idle, print};
    use core::mem::offset_of;
    use core::ptr;

    // The 26B131 AppleARMGICv2 receiver, laid out independently of hardware.rs.
    #[repr(C)]
    struct Controller {
        reserved: [u8; 168],
        lines: u32,
        gap: [u8; 36],
        distributor: *mut u32,
        cpu: *mut u32,
    }

    const _: () = {
        assert!(offset_of!(Controller, lines) == 168);
        assert!(offset_of!(Controller, distributor) == 208);
        assert!(offset_of!(Controller, cpu) == 216);
        assert!(size_of::<Controller>() == 224 && align_of::<Controller>() == 8);
    };

    pub(super) fn absent_banks() {
        let unmapped = Controller {
            reserved: [0; 168],
            lines: 64,
            gap: [0; 36],
            distributor: ptr::null_mut(),
            cpu: ptr::null_mut(),
        };
        let receiver = ptr::from_ref(&unmapped).cast();
        // SAFETY: The checked receiver has initialized fields and null MMIO
        // pointers. Both initializers must tolerate the absent banks.
        unsafe {
            entry::configure_banked(receiver);
            entry::configure_shared(receiver);
        }
    }

    #[repr(C, align(16384))]
    struct Code(u32);

    static mut CODE: Code = Code(0);
    static mut MEMORY: [u64; 2] = [0x1122_3344_5566_7788, 0x99aa_bbcc_ddee_ff00];

    pub(super) fn pc() -> u64 {
        (&raw mut CODE) as u64
    }

    pub(super) fn set_code(word: u32) {
        // SAFETY: Only this CPU writes the first aligned word, before dispatch.
        unsafe { ptr::write_volatile((&raw mut CODE).cast(), word) }
    }

    pub(super) fn memory() -> u64 {
        (&raw mut MEMORY) as u64
    }

    pub(super) fn stored() -> u64 {
        // SAFETY: No active dispatch. Read the aligned second word of MEMORY.
        unsafe { ptr::read_volatile(&raw const MEMORY[1]) }
    }

    pub(super) fn mark_last() {
        // SAFETY: The last byte of virt's 128 MiB RAM is outside the image.
        unsafe { ptr::write_volatile(LAST as *mut u8, 0x5a) }
    }

    pub(super) fn last() -> u8 {
        // SAFETY: mark_last initialized this RAM byte before the split store.
        unsafe { ptr::read_volatile(LAST as *const u8) }
    }

    /// # Safety
    /// Only this fixture uses identity-mapped physical RAM. An out-of-range
    /// request would panic in XNU. Count it and provide two scratch words.
    #[inline(never)]
    pub(crate) unsafe fn xnu_phystokv(pa: u64) -> u64 {
        static mut NOWHERE: [u64; 2] = [0; 2];
        if pa.wrapping_sub(RAM) < BYTES {
            return pa;
        }
        PANICS.fetch_add(1, Ordering::Relaxed);
        (&raw mut NOWHERE) as u64
    }

    pub(super) fn handle(frame: &mut Frame) -> i32 {
        // SAFETY: The exclusive, complete frame has the checked XNU offsets.
        // The fixture only probes its instruction, RAM and the device boundary.
        unsafe { entry::handle(ptr::from_mut(frame).cast(), 0) as i32 }
    }

    // SAFETY: The single CPU reaches this entry from device_memory_entry.S
    // with an aligned stack and the MMU disabled.
    #[unsafe(no_mangle)]
    extern "C" fn test_main() -> ! {
        static THREAD: [u64; 0x280 / 8] = [0; 0x280 / 8];
        // SAFETY: The aligned, zeroed thread remains live throughout the test.
        unsafe {
            core::arch::asm!("msr tpidr_el1, {}", "isb", in(reg) &raw const THREAD, options(nostack))
        }
        match test() {
            Ok(()) => print("PASS emulated access to device memory"),
            Err(failure) => {
                print("FAIL ");
                print(failure);
            }
        }
        print("\n");
        idle()
    }
}
