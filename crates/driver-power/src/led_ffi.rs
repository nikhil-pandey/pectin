//! Native ACT LED interface in native/led_policy.hpp.
#![allow(
    unsafe_code,
    reason = "Boot-owned ACT LED state, XNU calls and the IOKit worker"
)]

use crate::led::{self, Action, Config, Load, Program};
use core::ffi::{c_char, c_void};
use core::mem::{align_of, offset_of, size_of};
use core::sync::atomic::Ordering;
use pectin_kernel_io_pages::IoPages;
use pectin_platform_bcm2712::aon::Activity;
use pectin_platform_firmware::Tree;

const _: () = {
    assert!(size_of::<Config>() == 5 && align_of::<Config>() == 1);
    assert!(offset_of!(Config, active_low) == 1 && offset_of!(Config, pin) == 2);
    assert!(offset_of!(Config, trigger) == 3 && offset_of!(Config, start) == 4);
};

/// # Safety
/// Lend the initialized, immutable firmware copy throughout the call.
// SAFETY: led_policy.hpp supplies the bounded firmware tree. No bytes escape.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_led_discover(tree: Tree<'_>) -> Config {
    led::discover(tree)
}

#[repr(C)]
struct Hardware {
    activity: Activity,
    map: unsafe extern "C" fn(&IoPages, usize) -> bool,
}

#[repr(u8)]
enum Startup {
    Failed,
    Input,
    Running,
    Unsupported,
}

// XNU's vm.loadavg record uses a signed LP64 scale after the three averages.
#[repr(C)]
#[derive(Default)]
struct LoadAverage {
    averages: [u32; 3],
    scale: i64,
}

const _: () = {
    assert!(size_of::<Hardware>() == 32 && align_of::<Hardware>() == 8);
    assert!(offset_of!(Hardware, activity) == 0 && offset_of!(Hardware, map) == 24);
    assert!(size_of::<LoadAverage>() == 24 && align_of::<LoadAverage>() == 8);
    assert!(offset_of!(LoadAverage, averages) == 0 && offset_of!(LoadAverage, scale) == 16);
};

// SAFETY: These are the four XNU imports of act_led.cpp at efb5b28f.
unsafe extern "C" {
    fn kpi_IOSimpleLockAlloc() -> *mut c_void;
    fn kpi_IOCreateThread(
        entry: unsafe extern "C" fn(*mut c_void),
        arg: *mut c_void,
    ) -> *mut c_void;
    fn kpi_IOSleep(millis: u32);
    fn kpi_kernel_sysctlbyname(
        name: *const c_char,
        data: *mut c_void,
        length: *mut usize,
        input: *mut c_void,
        bytes: usize,
    ) -> i32;
}

fn read_load() -> Load {
    let mut load = LoadAverage::default();
    let mut bytes = size_of::<LoadAverage>();
    // SAFETY: This read-only request lends the entire record and its length
    // to XNU synchronously. A failed or short sample has no usable scale.
    let result = unsafe {
        kpi_kernel_sysctlbyname(
            c"vm.loadavg".as_ptr(),
            (&raw mut load).cast(),
            &mut bytes,
            core::ptr::null_mut(),
            0,
        )
    };
    let ok = result == 0 && bytes == size_of::<LoadAverage>();
    Load {
        average: load.averages[0],
        scale: if ok { load.scale } else { 0 },
    }
}

/// # Safety
/// Only the dedicated thread started below may enter. Its argument points
/// to the initialized boot-lifetime activity record, which stays immutable.
unsafe extern "C" fn blink(arg: *mut c_void) {
    // SAFETY: Thread creation publishes the record after mapping succeeds.
    let state = unsafe { &*arg.cast::<Activity>() };
    // SAFETY: The shared lock and both GPIO words are live for the entire boot.
    let gpio = unsafe { (*state.bank).mapped() };
    let program = Program {
        mask: state.mask,
        levels: state.levels,
        action: if state.heartbeat {
            Action::Heartbeat
        } else {
            Action::Timer
        },
    };
    led::blink(
        program,
        read_load,
        |mask, bits| gpio.write_data(mask, bits),
        // SAFETY: The worker sleeps only after the GPIO lock is released.
        |ms| unsafe { kpi_IOSleep(ms) },
    );
}

// SAFETY: Board discovery runs once before SD starts. It supplies exclusive
// hardware storage and a valid shared lock slot. The mapped bank, callbacks
// and activity record outlive all SD operations and the dedicated thread.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_led_start(
    config: Config,
    hardware: *mut Hardware,
    physical: u64,
    page_mask: u64,
) -> Startup {
    // SAFETY: This is the single initialization of the boot-owned record.
    let hardware = unsafe { &mut *hardware };
    let state = &mut hardware.activity;
    // SAFETY: Both banks share one lock slot. SD has not started using it.
    let bank = unsafe { &*state.bank };
    // SAFETY: XNU returns a live simple lock or null.
    if !config.valid || !unsafe { bank.initialize(kpi_IOSimpleLockAlloc) } {
        return Startup::Failed;
    }
    const BYTES: usize = 0x40;
    let pages = IoPages::covering(physical, BYTES, page_mask);
    // SAFETY: The mapping callback borrows the page plan synchronously.
    if !unsafe { (hardware.map)(&pages, BYTES) } {
        return Startup::Failed;
    }
    // SAFETY: The 64-byte window covers the direction and data words.
    let gpio = unsafe { bank.mapped() };
    let program = led::start(
        config,
        gpio.direction(),
        || gpio.data(),
        |mask, bits| gpio.write_data(mask, bits),
    );
    state.mask = program.mask;
    state.levels = program.levels;
    match program.action {
        Action::Input => Startup::Input,
        Action::Ready => Startup::Running,
        Action::Unsupported => Startup::Unsupported,
        Action::Sd => {
            state.follows_sd.store(true, Ordering::Release);
            Startup::Running
        }
        Action::Heartbeat | Action::Timer => {
            state.heartbeat = matches!(program.action, Action::Heartbeat);
            let arg = core::ptr::from_mut(state).cast();
            // SAFETY: This is the final access to the configured record.
            // The worker receives the immutable mapping for the rest of this boot.
            if unsafe { kpi_IOCreateThread(blink, arg) }.is_null() {
                Startup::Failed
            } else {
                Startup::Running
            }
        }
    }
}
