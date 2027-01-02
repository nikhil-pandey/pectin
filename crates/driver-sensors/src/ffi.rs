//! Entry points for native/fan_policy.hpp. The C++ owner initializes the
//! records and holds the fan lock during updates after startup.
#![allow(unsafe_code, reason = "C linkage and the freestanding panic trap")]

use crate::fan::{Board, Config, Controller, PollState, Program, Property, RequestResult, rp1};
use core::ffi::{c_char, c_void};
use core::mem::{align_of, offset_of, size_of};
use pectin_kernel_io_pages::IoPages;
use pectin_platform_firmware::Tree;

// The native driver owns five MmioRegions, indexed by rp1::Bank.
#[repr(C)]
pub(crate) struct Registers {
    map: unsafe extern "C" fn(u32, &IoPages, u32) -> bool,
    read: unsafe extern "C" fn(u32, u32) -> u32,
    write: unsafe extern "C" fn(u32, u32, u32),
    delay: extern "C" fn(u32),
}

const _: () = {
    assert!(size_of::<Registers>() == 32 && align_of::<Registers>() == 8);
    assert!(offset_of!(Registers, map) == 0 && offset_of!(Registers, read) == 8);
    assert!(offset_of!(Registers, write) == 16 && offset_of!(Registers, delay) == 24);
};

impl rp1::Registers for Registers {
    fn map(&self, bank: rp1::Bank, pages: &IoPages, bytes: u32) -> bool {
        // SAFETY: Startup owns the five region slots. The synchronous mapper
        // borrows only the page plan and retains the mapping for the driver.
        unsafe { (self.map)(bank as u32, pages, bytes) }
    }

    fn read(&self, register: rp1::Register) -> u32 {
        let (bank, offset) = register.address();
        // SAFETY: Startup checks each map before use. Later tach reads need
        // a successful probe. All offsets are aligned and within the mapped
        // 0x100-byte bank or 0x4000-byte RIO window. rd32 ends with DMB LD.
        unsafe { (self.read)(bank, offset) }
    }

    fn write(&self, register: rp1::Register, value: u32) {
        let (bank, offset) = register.address();
        // SAFETY: The startup owner or locked worker holds each live bank.
        // The highest alias is RIO + 0x3000. wr32 brackets its aligned word
        // store with DMB ST and DSB SY.
        unsafe { (self.write)(bank, offset, value) }
    }

    fn delay(&self, us: u32) {
        (self.delay)(us);
    }
}

/// # Safety
/// Lend a live firmware view and a separate, exclusively borrowed zeroed Config.
/// Keep the initialized firmware copy immutable throughout the call.
// SAFETY: cooling_policy.hpp passes the bounded firmware copy and a fresh local.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_discover(tree: Tree<'_>, config: &mut Config) {
    crate::cooling::discover(tree, config);
}

/// # Safety
/// Initialize the controller before publication. The immutable configuration
/// and mutable controller must be disjoint. Synchronous, non-unwinding native
/// operations access only platform services, lock storage and mapped registers.
// SAFETY: fan_rp1.cpp starts the worker only after this borrow ends.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_start(
    control: &mut Controller,
    config: &Config,
    mode: u32,
    open: extern "C" fn(*const c_char, bool) -> Board,
    io: &Registers,
) -> Program {
    control.start(config, mode, |route, valid| open(route.as_ptr(), valid), io)
}

/// # Safety
/// Exclusively lend the disjoint controller and program after thread creation
/// fails. Keep the active GPIO, RIO and pad mappings live to restore full cooling.
// SAFETY: No worker or client can access either record on this startup failure.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_worker_failed(
    control: &mut Controller,
    program: &mut Program,
    io: &Registers,
) {
    control.worker_failed(program, io);
}

/// # Safety
/// The controller must be initialized and exclusively lent for this call.
// SAFETY: Controller::request passes the client as an opaque uintptr_t.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_request(
    control: &mut Controller,
    client: usize,
    mode: bool,
    value: u32,
    privileged: bool,
) -> RequestResult {
    control.request(client, mode, value, privileged)
}

/// # Safety
/// The controller must be initialized and exclusively lent for this call.
// SAFETY: Controller::release passes only an identity and the mutable record.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_release(control: &mut Controller, client: usize) {
    control.release(client);
}

/// # Safety
/// Pass a private initialized snapshot and a live platform registry entry.
/// The native KPI functions run synchronously and must never unwind.
// SAFETY: The controller is copied under lock or owned by the startup thread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_publish(
    control: &Controller,
    platform: *mut c_void,
    flag: unsafe extern "C" fn(*mut c_void, *const c_char, bool) -> bool,
    text: unsafe extern "C" fn(*mut c_void, *const c_char, *const c_char) -> bool,
    number: unsafe extern "C" fn(*mut c_void, *const c_char, u64, u32) -> bool,
) {
    control.publish(|key, property| {
        // SAFETY: All labels have static storage. The platform service
        // remains live and each property keeps its original type and width.
        unsafe {
            match property {
                Property::Flag(value) => flag(platform, key.as_ptr(), value),
                Property::Text(value) => text(platform, key.as_ptr(), value.as_ptr()),
                Property::Number(value, width) => {
                    number(platform, key.as_ptr(), value.into(), width)
                }
            };
        }
    });
}

/// # Safety
/// Exclusively lend the initialized poll state and controller, separate from
/// the immutable configuration and startup program. Retain the mapped banks
/// required by that program and serialize all register operations.
// SAFETY: fan_rp1.cpp holds the fan lock across the call and any PWM write.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_fan_poll(
    state: &mut PollState,
    control: &mut Controller,
    config: &Config,
    program: &Program,
    io: &Registers,
    temp: u32,
    temp_ok: bool,
    initial: bool,
) -> bool {
    state.poll(
        control,
        config,
        program,
        io,
        temp_ok.then_some(temp),
        initial,
    )
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
