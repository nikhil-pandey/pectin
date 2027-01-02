//! Native channel and Ethernet requests in platform/bcm2712/vc_mailbox.hpp.
#![allow(unsafe_code, reason = "C linkage and caller-owned property buffers")]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::sync::atomic::AtomicBool;

use crate::clock::{Range, Rates};
use crate::decoder::Report;
use crate::telemetry::{Startup, Telemetry};
use pectin_platform_mailbox_channel::{Channel, clock};

mod hevc;

#[repr(transparent)]
struct Shared(Channel);

// SAFETY: The boot thread publishes the permanent lock and mappings with
// ready, and the interrupt lock with irq_enabled. It alone writes the board
// revision before concurrent readers. The IOLock serializes DMA and counters,
// and all later flag access is atomic. A locked clock operation never
// lends the guard or the underlying lock to another thread.
unsafe impl Sync for Shared {}

// SAFETY: The startup archive owns this sole boot-lifetime record. Native
// clients use the checked layout in platform-mailbox-channel/native/channel.hpp.
#[unsafe(no_mangle)]
static pectin_mailbox_channel: Shared = Shared(Channel::unprepared());

pub fn channel() -> &'static Channel {
    &pectin_mailbox_channel.0
}

// SAFETY: Native startup serializes the first preparation and retains
// the same channel and both successful mappings for the entire boot.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_mailbox_prepare() -> bool {
    // SAFETY: The serialized startup caller meets the mapping contract.
    unsafe { channel().prepare() }
}

// SAFETY: The display and GPU services sample readiness without taking a lock.
#[unsafe(no_mangle)]
extern "C" fn pectin_mailbox_ready() -> bool {
    channel().ready()
}

const _: () = {
    assert!(clock::SET_STATE == 0x38001 && clock::SET_RATE == 0x38002);
    assert!(size_of::<AtomicBool>() == 1 && align_of::<AtomicBool>() == 1);
    assert!(size_of::<Startup>() == 32 && align_of::<Startup>() == 4);
    assert!(offset_of!(Startup, arm) == 0 && offset_of!(Startup, measured) == 4);
    assert!(offset_of!(Startup, v3d) == 8 && offset_of!(Startup, core) == 12);
    assert!(offset_of!(Startup, emmc) == 16 && offset_of!(Startup, temperature) == 20);
    assert!(offset_of!(Startup, maximum) == 24 && offset_of!(Startup, throttled) == 28);
    assert!(size_of::<Telemetry>() == 36 && align_of::<Telemetry>() == 4);
    assert!(offset_of!(Telemetry, revision) == 0 && offset_of!(Telemetry, arm) == 4);
    assert!(offset_of!(Telemetry, arm_measured) == 8 && offset_of!(Telemetry, arm_max) == 12);
    assert!(offset_of!(Telemetry, v3d) == 16 && offset_of!(Telemetry, v3d_measured) == 20);
    assert!(offset_of!(Telemetry, v3d_max) == 24 && offset_of!(Telemetry, temperature) == 28);
    assert!(offset_of!(Telemetry, throttled) == 32);
    assert!(size_of::<Report>() == 32 && align_of::<Report>() == 4);
    assert!(offset_of!(Report, clock) == 0 && offset_of!(Report, result) == 4);
    assert!(offset_of!(Report, initial) == 8 && offset_of!(Report, enabled) == 12);
    assert!(offset_of!(Report, last) == 16 && offset_of!(Report, initial_rate) == 20);
    assert!(offset_of!(Report, last_rate) == 24 && offset_of!(Report, measured) == 28);
    assert!(size_of::<Range>() == 8 && align_of::<Range>() == 4);
    assert!(offset_of!(Range, low) == 0 && offset_of!(Range, high) == 4);
    assert!(size_of::<Rates>() == 8 && align_of::<Rates>() == 4);
    assert!(offset_of!(Rates, arm) == 0 && offset_of!(Rates, v3d) == 4);
};

pub(crate) fn publish<T>(result: Option<T>, out: Option<&mut MaybeUninit<T>>) -> bool {
    let Some(value) = result else { return false };
    if let Some(out) = out {
        out.write(value);
    }
    true
}

// SAFETY: V3D initialization supplies two integer clock request fields.
#[unsafe(no_mangle)]
extern "C" fn pectin_mailbox_set_state(id: u32, state: u32) -> bool {
    publish(
        clock::request(clock::SET_STATE, id, state, 0, |w| channel().send(w)),
        None,
    )
}

/// # Safety
/// Lend six writable address bytes and optionally a writable status word,
/// disjoint for the duration of this call.
// SAFETY: The native board caller supplies separate storage for both outputs.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_mailbox_board_mac(
    output: Option<&mut MaybeUninit<[u8; 6]>>,
    mut response: Option<&mut MaybeUninit<u32>>,
) -> bool {
    if let Some(out) = response.as_mut() {
        out.write(0);
    }
    if !channel().ready() {
        return false;
    }
    let Some(output) = output else { return false };
    let (status, address) =
        pectin_platform_mailbox_channel::property::board_mac(|words| channel().send(words));
    if let Some(response) = response {
        response.write(status);
    }
    let Some(address) = address else { return false };
    output.write(address);
    address != [0; 6]
}

#[cfg(all(target_os = "none", feature = "native"))]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: Never unwind through native code. The driver build rejects
    // reachable panic paths. Trap again if execution resumes.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
