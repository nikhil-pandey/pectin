//! APB handoff from vc_mailbox.cpp and identity_guard.hpp at 0e48919d.

use super::channel;
use crate::decoder::{self, Report};
use core::mem::MaybeUninit;
use pectin_kernel_iokit::{Mapping, log_words};

const CODEC_BASE: u64 = 0x0010_0080_0000;
const WINDOW: usize = 65536;
const VERSION: usize = 60;
const _: () = assert!(VERSION & 3 == 0 && VERSION + 4 <= WINDOW);

// SAFETY: XNU 26B131 declaration from kernel/runtime/darwin_abi.hpp.
unsafe extern "C" {
    fn kpi_ml_io_map(start: u64, length: u64) -> usize;
}

fn report(r: &Report) {
    // SAFETY: The eight unsigned fields use Darwin's stack argument order.
    unsafe {
        log_words(
            c"[pectin:hevc] clock %u result=%u state=%u/%u/%u rate=%u/%u hz=%u\n",
            &[
                r.clock.into(),
                r.result.into(),
                r.initial.into(),
                r.enabled.into(),
                r.last.into(),
                r.initial_rate.into(),
                r.last_rate.into(),
                r.measured.into(),
            ],
        );
    }
}

// SAFETY: The native engine uses the boolean result before each operation.
#[unsafe(no_mangle)]
extern "C" fn pectin_mailbox_hevc_owned() -> bool {
    decoder::owned(channel())
}

// SAFETY: The native engine also checks the temporary thermal limit.
#[unsafe(no_mangle)]
extern "C" fn pectin_mailbox_hevc_live() -> bool {
    decoder::live(channel())
}

// SAFETY: The native engine validated the device tree. It supplies
// exclusive, disjoint outputs and retains the mapping for the whole boot.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_mailbox_hevc_hold(
    version: &mut MaybeUninit<u32>,
    mapping: &mut MaybeUninit<*mut u32>,
) -> bool {
    let channel = channel();
    if !channel.claim_decoder() || !decoder::live(channel) {
        return false;
    }
    let mut registers = Mapping::EMPTY;
    // SAFETY: The complete page-aligned APB window belongs to the decoder.
    let map = |start, length| unsafe { kpi_ml_io_map(start, length) };
    if !registers.map(CODEC_BASE, WINDOW, map)
        || !decoder::hold(channel, channel.thermal_throttled(), report)
    {
        return false;
    }
    // SAFETY: Both clocks are live. VERSION is aligned and inside the map.
    version.write(unsafe { registers.read32(VERSION) });
    mapping.write(registers.raw().cast());
    true
}
