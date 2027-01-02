//! PL031 handoff from drivers/rtc/rtc_bcm2712.cpp at d5565395. timed
//! reads the calendar as the monotonic clock plus its writable offset.
#![allow(
    unsafe_code,
    reason = "XNU sysctl callbacks, calendar state and timestamps"
)]

use crate::clock::{Adjustment, Clock};
use crate::controller::{locked, store};
use crate::kpi::*;
use core::ffi::CStr;
use core::mem::MaybeUninit;
use core::ptr;

const INT: u32 = 2;
const QUAD: u32 = 4;
const READ: u32 = 0x8000_0000;
const WRITE: u32 = 0x4000_0000;
const ANYBODY: u32 = 0x1000_0000;
const KERNEL: u32 = 0x0100_0000;
const VERSION_2: u32 = 0x0040_0000;

// The lock serializes setup with live IORTC writers. After registration the
// clock origin is immutable and XNU owns the three permanent OID records.
static mut BASE: u64 = 0;
static mut START: u64 = 0;
static mut SECONDS: MaybeUninit<Oid> = MaybeUninit::uninit();
static mut USECS: MaybeUninit<Oid> = MaybeUninit::uninit();
static mut OFFSET: MaybeUninit<Oid> = MaybeUninit::uninit();

pub(super) unsafe fn monotonic_usecs() -> u64 {
    // SAFETY: Called with the clock locked or after the origin is published.
    unsafe {
        let mut ns = 0;
        kpi_absolutetime_to_nanoseconds(kpi_mach_continuous_time().wrapping_sub(START), &mut ns);
        BASE.wrapping_add(ns / 1000)
    }
}

unsafe extern "C" fn offset_handler(oid: *mut Oid, _: Object, _: i32, req: *mut Request) -> i32 {
    // SAFETY: XNU lends a valid request. Never hold the clock lock through
    // the sysctl operation. Only a successful write updates the PMIC.
    unsafe {
        let mut value = locked(|clock, _| clock.offset);
        let error = kpi_sysctl_handle_quad(oid, (&raw mut value).cast(), 0, req);
        if error != 0 || (*req).newptr == 0 {
            return error;
        }
        store(Adjustment::Offset(value));
    }
    0
}

unsafe extern "C" fn seconds_handler(oid: *mut Oid, _: Object, _: i32, req: *mut Request) -> i32 {
    // SAFETY: The installed origin is stable. The opaque sysctl borrows
    // exactly eight bytes for the duration of the request.
    unsafe {
        let mut seconds = monotonic_usecs() / 1_000_000;
        kpi_sysctl_handle_opaque(oid, (&raw mut seconds).cast(), 8, req)
    }
}

unsafe extern "C" fn usecs_handler(oid: *mut Oid, _: Object, _: i32, req: *mut Request) -> i32 {
    // SAFETY: XNU lends a valid request. Preserve the original threshold,
    // including callers with more than eight but fewer than sixteen bytes.
    unsafe {
        let mut sample = [monotonic_usecs(), kpi_mach_absolute_time()];
        let bytes = if (*req).oldlen > 8 { 16 } else { 8 };
        kpi_sysctl_handle_opaque(oid, sample.as_mut_ptr().cast(), bytes, req)
    }
}

fn define(
    name: &'static CStr,
    kind: u32,
    handler: Handler,
    format: &'static CStr,
    description: &'static CStr,
) -> Oid {
    Oid {
        parent: ptr::addr_of_mut!(kpi_sysctl__kern_children).cast(),
        link: ptr::null_mut(),
        number: -1,
        kind: kind | KERNEL | VERSION_2,
        arg1: ptr::null_mut(),
        arg2: 0,
        name: name.as_ptr(),
        handler,
        format: format.as_ptr(),
        description: description.as_ptr(),
        version: 1,
        refcount: 0,
    }
}

unsafe fn query(name: &CStr, current: &mut u64) -> bool {
    let mut bytes = size_of::<u64>();
    // SAFETY: The query is read-only and supplies one writable result word.
    unsafe {
        kpi_kernel_sysctlbyname(
            name.as_ptr(),
            ptr::from_mut(current).cast(),
            &mut bytes,
            ptr::null_mut(),
            0,
        ) == 0
    }
}

/// # Safety
/// Call once after publishing IORTC. The registration thread must exclusively
/// own the OIDs and may acquire the clock lock.
pub(super) unsafe fn register() {
    // SAFETY: Leave a platform clock that already provides the offset alone.
    // Serialize setup of the new origin with any concurrent IORTC writes.
    unsafe {
        let mut current = 0;
        if query(c"kern.monotoniclock_offset_usecs", &mut current) {
            return;
        }
        if !query(c"kern.monotonicclock_usecs", &mut current) {
            log!(c"[pectin:rtc] no PL031 monotonic clock, calendar offset not offered\n");
            return;
        }
        locked(|clock, mailbox| {
            let time = mailbox.sample();
            START = kpi_mach_continuous_time();
            let origin = clock.begin(mailbox, time, current);
            BASE = origin.base_usecs;
            if time.valid {
                log!(
                    c"[pectin:rtc] monotonic clock counts from %u\n",
                    origin.start
                );
            }
        });
    }

    // SAFETY: These are the release's two PL031 nodes. The replacements
    // and all strings remain live for the boot. timed is unprivileged, so
    // preserve the existing offset permissions and spelling exactly.
    unsafe {
        kpi_sysctl_unregister_oid(ptr::addr_of_mut!(kpi_pl031_sysctl_monotonicclock));
        kpi_sysctl_unregister_oid(ptr::addr_of_mut!(kpi_pl031_sysctl_monotonicclock_usecs));
        let seconds = ptr::addr_of_mut!(SECONDS).cast::<Oid>();
        let usecs = ptr::addr_of_mut!(USECS).cast::<Oid>();
        let offset = ptr::addr_of_mut!(OFFSET).cast::<Oid>();
        seconds.write(define(
            c"monotonicclock",
            INT | READ,
            seconds_handler,
            c"IU",
            c"elapsed time",
        ));
        usecs.write(define(
            c"monotonicclock_usecs",
            QUAD | READ,
            usecs_handler,
            c"Q",
            c"elapsed time",
        ));
        offset.write(define(
            c"monotoniclock_offset_usecs",
            QUAD | READ | WRITE | ANYBODY,
            offset_handler,
            c"Q",
            c"calendar time offset",
        ));
        kpi_sysctl_register_oid(seconds);
        kpi_sysctl_register_oid(usecs);
        kpi_sysctl_register_oid(offset);
    }
}
