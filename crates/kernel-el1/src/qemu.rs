//! Freestanding Cortex-A76 fixtures. Only test archives include this module.
use core::mem::offset_of;

#[cfg(qemu_device_memory)]
pub(crate) mod device_memory;
#[cfg(qemu_emulation)]
pub(crate) mod emulation;
#[cfg(qemu_fast_path)]
mod fast_path;

// Independent description of the entire frame from tests/cpu/context.h at e89d05e4.
// The last word pads the assembly save area to the stack alignment.
#[repr(C)]
#[derive(Clone, Copy, Default)]
struct Frame {
    flavor: u32,
    count: u32,
    x: [u64; 31],
    sp: u64,
    pc: u64,
    cpsr: u32,
    pad: u32,
    far: u64,
    esr: u32,
    gap: [u8; 12],
    neon_flavor: u64,
    neon_gap: u64,
    v: [[u64; 2]; 32],
    fpsr: u32,
    fpcr: u32,
    end: u64,
}

const _: () = {
    assert!(offset_of!(Frame, x) == 8);
    assert!(offset_of!(Frame, pc) == 0x108);
    assert!(offset_of!(Frame, cpsr) == 0x110);
    assert!(offset_of!(Frame, far) == 0x118);
    assert!(offset_of!(Frame, esr) == 0x120);
    assert!(offset_of!(Frame, neon_flavor) == 0x130);
    assert!(offset_of!(Frame, v) == 0x140);
    assert!(offset_of!(Frame, fpsr) == 0x340);
    assert!(offset_of!(Frame, fpcr) == 0x344);
    assert!(size_of::<Frame>() == 0x350 && align_of::<Frame>() == 8);
};

#[cfg(not(qemu_fast_path))]
const HANDLED: i32 = 0;
#[cfg(qemu_device_memory)]
const UNHANDLED: i32 = 1;

#[cfg(any(qemu_fast_path, qemu_emulation))]
struct Random(u64);

#[cfg(any(qemu_fast_path, qemu_emulation))]
impl Random {
    fn new() -> Self {
        Self(0x2545_f491_4f6c_dd1d)
    }

    fn next(&mut self) -> u64 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        self.0
    }
}

#[allow(unsafe_code, reason = "freestanding compiler memory intrinsics")]
mod intrinsics {
    use core::ffi::c_void;
    use core::mem::MaybeUninit;

    // Keep the byte loops from the native images. In particular, the generic
    // soft-float memcpy in compiler_builtins can use the reserved x18.
    // SAFETY: This is the image's sole strong definition of the memcpy ABI.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn memcpy(to: *mut c_void, from: *const c_void, size: usize) -> *mut c_void {
        for i in 0..size {
            // SAFETY: The compiler supplies disjoint ranges of at least size
            // bytes. Transfer raw bytes, including any uninitialized padding.
            unsafe {
                let byte = from.cast::<MaybeUninit<u8>>().add(i).read();
                to.cast::<MaybeUninit<u8>>().add(i).write_volatile(byte);
            }
        }
        to
    }

    // SAFETY: This is the image's sole strong definition of the memset ABI.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn memset(to: *mut c_void, value: i32, size: usize) -> *mut c_void {
        for i in 0..size {
            // SAFETY: The compiler supplies a writable range of size bytes.
            unsafe { to.cast::<u8>().add(i).write_volatile(value as u8) }
        }
        to
    }
}

#[allow(unsafe_code, reason = "virt PL011 console and idle instruction")]
mod console {
    pub fn byte(value: u8) {
        // SAFETY: virt maps its PL011 data register here for EL1.
        unsafe { core::ptr::write_volatile(0x0900_0000 as *mut u32, value.into()) }
    }

    pub fn print(text: &str) {
        for value in text.bytes() {
            byte(value);
        }
    }

    #[cfg(not(qemu_fast_path))]
    pub fn idle() -> ! {
        loop {
            // SAFETY: The fixture has no work left. EL1 may wait for events.
            unsafe { core::arch::asm!("wfe", options(nostack)) }
        }
    }
}
