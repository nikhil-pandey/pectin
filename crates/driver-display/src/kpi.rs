// SPDX-License-Identifier: MIT
//! DDC and HDMI effects from vc_mailbox.cpp and display_bcm2712.cpp at fc81d365.
#![allow(
    unsafe_code,
    reason = "XNU time, mapping, allocation and log interfaces"
)]

use crate::ddc::discovery::{Effects, Failure};
use crate::link::completion::ModeSetResult;
use crate::modes::Timing;
use core::ffi::{c_char, c_void};

// SAFETY: The signatures match kernel/runtime/darwin_abi.hpp for 26B131.
unsafe extern "C" {
    pub(crate) fn kpi_ml_io_map(address: u64, bytes: u64) -> usize;
    pub(crate) fn kpi_PE_parse_boot_argn(
        key: *const c_char,
        output: *mut c_void,
        bytes: i32,
    ) -> i32;
    pub(crate) fn kpi_IOMallocData(bytes: usize) -> *mut c_void;
    fn kpi_IOSleep(ms: u32);
    fn kpi_clock_get_uptime(absolute: *mut u64);
    fn kpi_absolutetime_to_nanoseconds(absolute: u64, ns: *mut u64);
    #[cfg(not(target_os = "none"))]
    fn kpi_IOLog(format: *const c_char, ...);
}

// Darwin expects the variadic arguments on the stack in the freestanding
// driver. Hosted builds follow their target C calling convention.
macro_rules! log {
    ($format:expr $(, $argument:expr)* $(,)?) => {{
        #[cfg(target_os = "none")]
        pectin_kernel_iokit::log_words($format, &[$($argument as u64),*]);
        #[cfg(not(target_os = "none"))]
        kpi_IOLog($format.as_ptr() $(, $argument)*);
    }};
}

pub(crate) fn sleep(ms: u32) {
    // SAFETY: DDC discovery and HDMI programming run on ordinary threads.
    unsafe { kpi_IOSleep(ms) }
}

pub(crate) fn now_us() -> u64 {
    let (mut absolute, mut ns) = (0, 0);
    // SAFETY: Both outputs are live for their synchronous XNU calls.
    unsafe {
        kpi_clock_get_uptime(&mut absolute);
        kpi_absolutetime_to_nanoseconds(absolute, &mut ns);
    }
    ns / 1000
}

pub(crate) struct Diagnostics;

impl Effects for Diagnostics {
    fn sleep(&self, ms: u32) {
        sleep(ms)
    }

    fn unstable(&self, port: u32, attempt: u32, changed: bool) {
        let format = if changed {
            c"[pectin:disp] DDC%u EDID changed during attempt %u\n"
        } else {
            c"[pectin:disp] DDC%u EDID confirmation failed on attempt %u\n"
        };
        // SAFETY: Both formats take the port and attempt as unsigned words.
        unsafe { log!(format, port, attempt) }
    }

    fn recovered(&self, port: u32, attempt: u32, limit: u32, length: u32, ms: u64) {
        // SAFETY: The elapsed milliseconds occupy the last 64-bit slot.
        unsafe {
            log!(
                c"[pectin:disp] DDC%u EDID probe succeeded on attempt %u/%u (%uB, %llu ms)\n",
                port,
                attempt,
                limit,
                length,
                ms,
            );
        }
    }

    fn failed(&self, port: u32, attempts: u32, limit: u32, ms: u64, failure: &Failure) {
        let h = failure.header;
        // SAFETY: Keep the elapsed time at 64 bits and widen the read flag
        // and the eight header bytes to their promoted argument widths.
        unsafe {
            log!(
                c"[pectin:disp] DDC%u probe failed after %u/%u attempts (%llu ms): init_ctl=0x%x ctlhi=0x%x en=0x%x \
                  rd_ok=%u st=0x%x hdr=%02x%02x%02x%02x %02x%02x%02x%02x\n",
                port, attempts, limit, ms,
                failure.control, failure.format, failure.enable, u32::from(failure.read), failure.status,
                u32::from(h[0]), u32::from(h[1]), u32::from(h[2]), u32::from(h[3]),
                u32::from(h[4]), u32::from(h[5]), u32::from(h[6]), u32::from(h[7]),
            );
        }
    }
}

pub(crate) fn block(port: u32, index: u32, kind: u8, status: u32) {
    let result = if kind == 0 { c"unreadable" } else { c"ok" };
    // SAFETY: The outcome string is static and terminated. All other
    // arguments are unsigned words matching the diagnostic format.
    unsafe {
        log!(
            c"[pectin:disp] DDC%u EDID block %u: %s type 0x%x st=0x%x\n",
            port,
            index,
            result.as_ptr(),
            u32::from(kind),
            status,
        );
    }
}

pub(crate) fn unconfirmed_hdr(port: u32) {
    // SAFETY: This format takes only the unsigned connector index.
    unsafe {
        log!(
            c"[pectin:kms] port %u: no confirmation for the HDR metadata\n",
            port
        )
    }
}

pub(crate) fn report(
    port: u32,
    timing: &Timing,
    chip: u8,
    out: &ModeSetResult,
    high: bool,
    acknowledged: bool,
) {
    // SAFETY: Every argument is an unsigned word. The result and timing
    // snapshots are read synchronously, with the pixel rate converted to kHz.
    unsafe {
        log!(
            c"[pectin:kms] port %u %ux%u %u mHz pixel %u kHz chip %02x div %u mult %u \
              SCDC required %u accepted %u ctrl0 %08x hdr %u\n",
            port,
            u32::from(timing.width),
            u32::from(timing.height),
            timing.refresh,
            timing.detail.pclk_hz / 1000,
            u32::from(chip),
            out.vco_div,
            out.rm_offset,
            u32::from(high),
            u32::from(acknowledged),
            out.hvs_ctrl0,
            u32::from(timing.hdr_peak),
        );
    }
}
