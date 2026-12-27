//! Buffer and entry point used by tools/rosetta/hook.S and tests/cpu/rosetta_hook.c.
#![allow(
    unsafe_code,
    reason = "Rosetta's emit_word ABI and freestanding panic trap"
)]

use core::mem::{align_of, offset_of, size_of};

// The loads and stores matched by EMIT_WORD in tools/rosetta/adapt.py use
// a pointer followed by the current length and the capacity, both in bytes.
#[repr(C)]
pub struct Buffer {
    data: *mut u32,
    size: u64,
    capacity: u64,
}

const _: () = {
    assert!(size_of::<Buffer>() == 24);
    assert!(align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, data) == 0);
    assert!(offset_of!(Buffer, size) == 8);
    assert!(offset_of!(Buffer, capacity) == 16);
};

// SAFETY: hook.S restores emit_word's first instruction and branches to the
// rest of that function with its original buffer and instruction arguments.
unsafe extern "C" {
    fn append(buffer: &mut Buffer, word: u32);
}

// Only hook constructs a Code. Its caller owns the allocation, including the
// right to replace it on append. No history slice can survive a mutable borrow.
pub(super) struct Code<'a>(&'a mut Buffer);

impl Code<'_> {
    pub(super) fn history(&self) -> &[u32] {
        if self.0.size == 0 {
            return &[];
        }
        // SAFETY: hook validates the byte count and alignment. Its caller supplies
        // one initialized allocation that stays immutable until the next append.
        unsafe { core::slice::from_raw_parts(self.0.data, self.0.size as usize / 4) }
    }

    pub(super) fn append(&mut self, word: u32) {
        // SAFETY: No history borrow is live. The original emit_word owns growth
        // and updates the buffer for the next call before returning.
        unsafe { append(self.0, word) }
    }
}

/// # Safety
/// The caller must supply an exclusive, initialized emit_word buffer. Its
/// populated prefix must reside in one disjoint, readable allocation. The
/// original append routine must be able to grow the buffer as needed and
/// preserve these invariants after each synchronous call.
// SAFETY: hook.S branches here with the emit_word arguments, and the original
// C implementation is linked only in a separate reference executable.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hook(buffer: &mut Buffer, word: u32) {
    if buffer.size > buffer.capacity
        || buffer.size > isize::MAX as u64
        || !buffer.size.is_multiple_of(4)
        || (buffer.size != 0 && (buffer.data.is_null() || !buffer.data.is_aligned()))
    {
        return;
    }
    super::translate(&mut Code(buffer), word);
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The freestanding hook cannot unwind into Rosetta. Trap without
    // touching memory and repeat if resumed. The release link drops this path.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
