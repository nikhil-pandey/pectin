//! Boot and optional diagnostics from drivers/wifi/wifi_cyw43455.cpp
//! at 0ef5b667. The selected native station owns any long-lived radio.
use super::{Card, Events, Radio, Transport, Worker};
use crate::backplane_ffi;
use crate::boot_ffi;
use crate::firmware::Descriptor;
use core::ffi::{CStr, c_char, c_void};
use core::mem::MaybeUninit;
use pectin_kernel_iokit::{Mapping, Operations, log_words};

// SAFETY: The 26B131 boot parser writes at most the provided length.
// Exactly one station provider is linked. It copies any state required
// beyond startup and retains no pointers into this stack.
unsafe extern "C" {
    fn kpi_PE_parse_boot_argn(name: *const c_char, output: *mut c_void, length: i32) -> i32;
    #[cfg(not(feature = "debug-station"))]
    fn pectin_wifi_start_station(d0: bool, image: &Mapping, descriptor: &Descriptor) -> bool;
}

fn option(name: &CStr, mut value: i32) -> i32 {
    // SAFETY: A complete local integer and its exact byte count.
    unsafe {
        kpi_PE_parse_boot_argn(
            name.as_ptr(),
            (&raw mut value).cast(),
            size_of::<i32>() as i32,
        )
    };
    value
}

/// Probe the boot-time station after the Wi-Fi enable check and telemetry.
///
/// # Safety
/// Call once from serialized root discovery. The firmware reservation and
/// native DMA operations must remain valid for the lifetime of the driver.
pub unsafe fn probe(revision: u32, d0: bool, operations: &'static Operations) {
    let processor = (revision >> 12) & 15;
    let model = (revision >> 4) & 255;
    if revision & (1 << 23) == 0 || processor != 4 || !(0x17..=0x1a).contains(&model) {
        // SAFETY: One hexadecimal revision word.
        unsafe {
            log_words(
                c"[pectin:wifi] unsupported board revision %08x\n",
                &[revision.into()],
            )
        }
        return;
    }
    let mut image = Mapping::default();
    let mut descriptor = MaybeUninit::uninit();
    // SAFETY: Boot reserved the firmware region and the local records are disjoint.
    if !unsafe { boot_ffi::map_firmware(&mut image, &mut descriptor) } {
        // SAFETY: Literal diagnostic without conversions.
        unsafe {
            log_words(
                c"[pectin:wifi] firmware handoff missing or invalid; SDIO probe skipped\n",
                &[],
            )
        }
        return;
    }
    // SAFETY: Successful verification populated all five fields.
    let descriptor = unsafe { descriptor.assume_init_ref() };
    let firmware = option(c"pi5_wifi_fw", 1) != 0;
    let debug = option(c"pi5_wifi_debug", 0) == 1;
    let native = !cfg!(feature = "debug-station");
    let start = if native {
        let enabled = option(c"pi5_wifi_native", 1) != 0;
        if enabled && debug {
            // SAFETY: Literal diagnostic without conversions.
            unsafe {
                log_words(
                    c"[pectin:wifi] choose one radio owner: pi5_wifi_native or pi5_wifi_debug\n",
                    &[],
                )
            }
            return;
        }
        enabled
    } else {
        debug
    };
    if start {
        if !firmware
            // SAFETY: Startup owns the verified firmware reservation
            // and the exclusive controller during station construction.
            || !unsafe {
                #[cfg(not(feature = "debug-station"))]
                {
                    pectin_wifi_start_station(d0, &image, descriptor)
                }
                #[cfg(feature = "debug-station")]
                {
                    super::station::debug::start(d0, &image, descriptor, operations)
                }
            }
        {
            let message = if native {
                c"[pectin:wifi] native station initialization failed before IOKit start\n"
            } else {
                c"[pectin:wifi] wifi-debug initialization failed; releasing WLAN pins\n"
            };
            // SAFETY: Both messages are literals without conversions.
            unsafe { log_words(message, &[]) }
        }
        return;
    }
    // SAFETY: The diagnostic host has exclusive use of the SDIO controller.
    unsafe { diagnostic(operations, d0, firmware, &image, descriptor) }
}

/// # Safety
/// No native station is running. The supplied image and descriptor must be
/// the paired, verified boot reservation. The DMA operations are permanent.
unsafe fn diagnostic(
    operations: &'static Operations,
    d0: bool,
    firmware: bool,
    image: &Mapping,
    descriptor: &Descriptor,
) {
    let mut host = Radio::default();
    let mut controller = Mapping::default();
    let mut card = Card {
        window: u32::MAX,
        cores: Default::default(),
    };
    // SAFETY: These separate records remain stationary through shutdown.
    if !unsafe { host.setup(&raw mut controller, operations, d0) }
        || !backplane_ffi::identify(
            super::Backplane {
                host: &mut host,
                card: &mut card,
            },
            firmware,
        )
    {
        // SAFETY: Literal diagnostic without conversions.
        unsafe {
            log_words(
                c"[pectin:wifi] SDIO probe stopped; releasing WLAN pins\n",
                &[],
            )
        }
    } else if !firmware {
        // SAFETY: Literal diagnostic without conversions.
        unsafe {
            log_words(c"[pectin:wifi] CYW43455 transport identified; ending probe before firmware upload\n", &[])
        }
    } else {
        let scan = option(c"pi5_wifi_scan", 0) == 1;
        let irq = option(c"pi5_wifi_irq", 0) == 1;
        host.begin_probe();
        let mut transport = Transport::new(&raw mut host, &raw mut card);
        let mut events = Events::new();
        let worker = Worker {
            transport: &raw mut transport,
            events: &raw mut events,
        };
        // SAFETY: This synchronous probe owns the controller, the verified
        // image, and all records through the last interrupt callback.
        let success = unsafe { super::firmware::probe_radio(worker, image, descriptor, scan, irq) };
        transport.release_buffers();
        let message = if success {
            c"[pectin:wifi] firmware probe PASS; releasing WLAN pins\n"
        } else {
            c"[pectin:wifi] firmware probe stopped; releasing WLAN pins\n"
        };
        // SAFETY: Both messages are literals without conversions.
        unsafe { log_words(message, &[]) }
    }
    // A failed initialization still releases any partially acquired pins.
    host.shutdown();
}
