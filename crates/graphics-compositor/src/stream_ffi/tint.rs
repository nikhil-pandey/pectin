//! A separate IOKit connection waits for display color changes. Holding the
//! drawing connection through this wait would block WindowServer mappings.

use core::mem::offset_of;
use core::ptr::null_mut;

const DIRECT_SCANOUT: u32 = 21; // drivers/gpu/jobs.h
const ABORTED: u32 = 0xe000_02eb;
const OPEN: i32 = -1; // mfws.h
const DONE: u32 = 0;
const LATER: u32 = 1;
const FAILED: u32 = 2;

#[repr(C)]
struct Wait {
    failed: [u64; 2],
    change: u64,
    display: u32,
    surface: u32,
    status: i32,
}

const _: () = {
    assert!(size_of::<Wait>() == 40 && align_of::<Wait>() == 8);
    assert!(offset_of!(Wait, failed) == 0 && offset_of!(Wait, change) == 16);
    assert!(offset_of!(Wait, display) == 24 && offset_of!(Wait, surface) == 28);
    assert!(offset_of!(Wait, status) == 32);
};

// SAFETY: IOKitLib.h and unistd.h on Darwin. The fixture supplies the
// identical scalar method signature with a simulated connection.
unsafe extern "C" {
    fn IOConnectCallScalarMethod(
        connection: u32,
        selector: u32,
        input: *const u64,
        inputs: u32,
        output: *mut u64,
        outputs: *mut u32,
    ) -> i32;
    safe fn usleep(microseconds: u32) -> i32;
}

impl Wait {
    fn next(&mut self, waiting: u32, previous: u32) -> bool {
        if previous == LATER {
            usleep(2_000);
        } else if previous == FAILED {
            self.failed[self.display as usize] = self.change;
        }
        let input = [8, 0, self.failed[0], self.failed[1]];
        loop {
            let mut out = [0_u64; 3];
            let mut count = 3;
            // SAFETY: Direct scanout action 8 receives four scalars and
            // returns up to three words before releasing both buffers.
            self.status = unsafe {
                IOConnectCallScalarMethod(
                    waiting,
                    DIRECT_SCANOUT,
                    input.as_ptr(),
                    4,
                    out.as_mut_ptr(),
                    &mut count,
                )
            };
            if self.status as u32 == ABORTED {
                continue;
            }
            if self.status != 0 || out[0] > 1 {
                return false;
            }
            self.display = out[0] as u32;
            self.surface = out[1] as u32;
            self.change = out[2];
            return true;
        }
    }
}

/// # Safety
/// Supply exclusive, aligned state for the lifetime of one native loop.
// SAFETY: Sole initializer for the tint.h wait record.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_tint_begin(wait: *mut Wait) {
    // SAFETY: The caller lends one uninitialized record. No display change
    // uses UINT32_MAX, so the first wait accepts both current matrices.
    unsafe {
        wait.write(Wait {
            failed: [u32::MAX.into(); 2],
            change: 0,
            display: 0,
            surface: 0,
            status: 0,
        });
    }
}

/// # Safety
/// Pass the same initialized record, unmodified between calls, and the
/// previous native draw result. Use DONE on the first request.
// SAFETY: Unique tint.h wait entry. Each draw runs outside this borrow.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_tint_next(waiting: u32, wait: &mut Wait, previous: u32) -> bool {
    wait.next(waiting, previous)
}

/// # Safety
/// Hold the scanout lock and lend the selected buffer's conversion history
/// until the synchronous handoff returns.
// SAFETY: Unique tint.h handoff with checked status and selector values.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_end_tint(
    connection: u32,
    drawn: i32,
    surface: u32,
    buffer: u32,
    job: u64,
    display: u32,
    holds: &mut u32,
) -> u32 {
    let untouched = drawn == OPEN;
    if !untouched {
        *holds = 0;
    }
    let input = [
        if drawn == 1 { 1 } else { 2 },
        surface.into(),
        buffer.into(),
        if drawn == 1 { job } else { untouched.into() },
        display.into(),
    ];
    // SAFETY: Direct scanout present and return operations both take
    // five scalars and no output. The kernel borrows only the input.
    let status = unsafe {
        IOConnectCallScalarMethod(
            connection,
            DIRECT_SCANOUT,
            input.as_ptr(),
            5,
            null_mut(),
            null_mut(),
        )
    };
    if untouched {
        LATER
    } else if drawn != 1 {
        FAILED
    } else if status == 0 {
        DONE
    } else {
        LATER
    }
}
