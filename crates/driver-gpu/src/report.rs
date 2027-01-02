//! PerformanceStatistics and AppUsage from drivers/gpu/v3d_service.cpp at 789c6344.
#![allow(
    unsafe_code,
    reason = "XNU object ownership, shared counters and service lifetime"
)]

use crate::performance::{self, BusyTime, Clients};
use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;
use pectin_driver_display::stats::{Counters, Presentation};
use pectin_platform_mailbox_channel::{Channel, Mailbox, Reply};

type Object = *mut c_void;

// SAFETY: Direct imports match kernel/runtime/darwin_abi.hpp. The driver
// link checks the exact import set in both EL2 diagnostic configurations.
unsafe extern "C" {
    fn kpi_clock_get_uptime(time: &mut u64);
    fn kpi_absolutetime_to_nanoseconds(time: u64, ns: &mut u64);
    fn kpi_IOLockLock(lock: Object);
    fn kpi_IOLockUnlock(lock: Object);
    fn kpi_OSObject_retain(object: Object);
    fn kpi_OSObject_release(object: *const c_void);
    fn kpi_OSNumber_withNumber(value: u64, bits: u32) -> Object;
    fn kpi_OSString_withCString(value: *const c_char) -> Object;
    fn kpi_OSDictionary_withCapacity(capacity: u32) -> Object;
    fn kpi_OSDictionary_setObject(dict: Object, key: *const c_char, value: Object) -> bool;
    fn kpi_OSArray_withCapacity(capacity: u32) -> Object;
    fn kpi_OSArray_setObject(array: Object, value: Object) -> bool;
    fn kpi_IORegistryEntry_setPropObj(entry: Object, key: *const c_char, value: Object) -> bool;
}

#[derive(Default)]
#[repr(C)]
struct Hardware {
    cl_us: u64,
    csd_us: u64,
    tfu_us: u64,
    alloc_bytes: u64,
    recoveries: u64,
    failed_resets: u64,
    address_bytes: u64,
    address_holes: u64,
    address_lost_bytes: u64,
    deadline_extensions: u64,
    timeouts: u64,
    page_faults: u64,
    out_of_memory: u64,
}

#[derive(Default)]
#[repr(C)]
struct Scanout {
    armed: u64,
    confirmed: u64,
    uncertain: u64,
    presentation: Presentation<u64>,
}

#[repr(C)]
pub struct Sources {
    service: Object,
    lock: Object,
    clients: *mut Clients,
    mailbox: &'static Channel,
    counters: unsafe extern "C" fn(&mut Hardware),
    scanout: unsafe extern "C" fn(u32, &mut Scanout) -> *const Counters,
    classes: Option<unsafe extern "C" fn(u64, Object)>,
    ready: bool,
}

const _: () = {
    assert!(size_of::<Sources>() == 64 && align_of::<Sources>() == 8);
    assert!(offset_of!(Sources, service) == 0 && offset_of!(Sources, lock) == 8);
    assert!(offset_of!(Sources, clients) == 16 && offset_of!(Sources, mailbox) == 24);
    assert!(offset_of!(Sources, counters) == 32 && offset_of!(Sources, scanout) == 40);
    assert!(offset_of!(Sources, classes) == 48 && offset_of!(Sources, ready) == 56);
    assert!(size_of::<Hardware>() == 104 && align_of::<Hardware>() == 8);
    assert!(offset_of!(Hardware, cl_us) == 0 && offset_of!(Hardware, csd_us) == 8);
    assert!(offset_of!(Hardware, tfu_us) == 16 && offset_of!(Hardware, alloc_bytes) == 24);
    assert!(offset_of!(Hardware, recoveries) == 32 && offset_of!(Hardware, failed_resets) == 40);
    assert!(offset_of!(Hardware, address_bytes) == 48 && offset_of!(Hardware, address_holes) == 56);
    assert!(
        offset_of!(Hardware, address_lost_bytes) == 64
            && offset_of!(Hardware, deadline_extensions) == 72
    );
    assert!(offset_of!(Hardware, timeouts) == 80 && offset_of!(Hardware, page_faults) == 88);
    assert!(offset_of!(Hardware, out_of_memory) == 96);
    assert!(size_of::<Scanout>() == 176 && align_of::<Scanout>() == 8);
    assert!(offset_of!(Scanout, presentation) == 24);
};

// One owned reference. The native collection and registry setters retain
// successfully inserted objects, so release the temporary even on failure.
struct Owned(Object);

impl Drop for Owned {
    fn drop(&mut self) {
        // SAFETY: Constructors accept only non-null references obtained from
        // an XNU factory or an explicit retain while the client lock is held.
        unsafe { kpi_OSObject_release(self.0) }
    }
}

struct Dictionary {
    object: Owned,
}

impl Dictionary {
    fn new(capacity: u32) -> Option<Self> {
        // SAFETY: A successful allocation returns one owned dictionary.
        let value = unsafe { kpi_OSDictionary_withCapacity(capacity) };
        (!value.is_null()).then(|| Self {
            object: Owned(value),
        })
    }

    fn number(&self, key: &'static CStr, value: u64) {
        // SAFETY: Use an owned 64-bit OSNumber and a permanent C string.
        let number = unsafe { kpi_OSNumber_withNumber(value, 64) };
        if !number.is_null() {
            self.insert(key, Owned(number));
        }
    }

    fn insert(&self, key: &'static CStr, value: Owned) {
        // SAFETY: Both objects stay live across this synchronous setter.
        unsafe { kpi_OSDictionary_setObject(self.object.0, key.as_ptr(), value.0) };
    }
}

struct Client {
    service: Owned,
    gpu_ns: u64,
    last_ns: u64,
}

impl Client {
    fn publish(&self) {
        // SAFETY: The factory returns a new array or null.
        let array = unsafe { kpi_OSArray_withCapacity(1) };
        if array.is_null() {
            return;
        }
        let array = Owned(array);
        if self.gpu_ns != 0
            && let Some(entry) = Dictionary::new(3)
        {
            // SAFETY: The input is static and the returned string is owned.
            let api = unsafe { kpi_OSString_withCString(c"Metal".as_ptr()) };
            if !api.is_null() {
                entry.insert(c"API", Owned(api));
            }
            entry.number(c"lastSubmittedTime", self.last_ns);
            entry.number(c"accumulatedGPUTime", self.gpu_ns);
            // SAFETY: Both owned references outlive the insertion.
            unsafe { kpi_OSArray_setObject(array.0, entry.object.0) };
        }
        // SAFETY: The lock-protected capture retained this particular client
        // for publication, even if it detached since the sample.
        unsafe { kpi_IORegistryEntry_setPropObj(self.service.0, c"AppUsage".as_ptr(), array.0) };
    }
}

impl Sources {
    fn publish_clients(&self) {
        if self.lock.is_null() || self.clients.is_null() {
            return;
        }
        let mut batch: [Option<Client>; 64] = [const { None }; 64];
        let mut slots = batch.iter_mut();
        // SAFETY: The same permanent lock guards client registration, removal
        // and accounting. Capture retains under lock and publishes after unlock.
        unsafe {
            kpi_IOLockLock(self.lock);
            performance::collect(&mut *self.clients, |slot| {
                // One destination per table entry. No more than 64 are live.
                if let Some(next) = slots.next() {
                    kpi_OSObject_retain(slot.service);
                    *next = Some(Client {
                        service: Owned(slot.service),
                        gpu_ns: slot.gpu_ns,
                        last_ns: slot.last_ns,
                    });
                }
            });
            kpi_IOLockUnlock(self.lock);
        }
        for client in batch.iter_mut().filter_map(Option::take) {
            client.publish();
        }
    }

    fn display(&self, index: u32, out: &mut Scanout) {
        // SAFETY: The native function copies the locked flip counters and
        // lends a permanent atomic presentation block, or returns null for
        // an unregistered display. The result never aliases the output.
        if let Some(counters) = unsafe { (self.scanout)(index, out).as_ref() } {
            counters.snapshot(&mut out.presentation);
        }
    }
}

pub struct Reporter {
    sources: &'static Sources,
    previous: BusyTime,
    previous_us: u64,
}

impl Reporter {
    /// # Safety
    /// Supply the permanent, immutable service record after V3D registration
    /// and mailbox initialization. All operations must stay live and must not
    /// unwind. Keep the 64-entry client table under its matching IOLock, with
    /// a valid service for every occupied slot. Serialize samples for boot.
    pub unsafe fn new(sources: &'static Sources) -> Self {
        Self {
            sources,
            previous: BusyTime {
                cl_us: 0,
                csd_us: 0,
                tfu_us: 0,
            },
            previous_us: 0,
        }
    }

    pub fn update(&mut self) {
        let inputs = self.sources;
        if inputs.service.is_null() {
            return;
        }
        let (mut time, mut ns) = (0, 0);
        // SAFETY: XNU writes the two separate, initialized local words.
        unsafe {
            kpi_clock_get_uptime(&mut time);
            kpi_absolutetime_to_nanoseconds(time, &mut ns);
        }
        let now = ns / 1000;
        if now <= self.previous_us {
            return;
        }
        let elapsed = if self.previous_us == 0 {
            0
        } else {
            now - self.previous_us
        };
        self.previous_us = now;
        if let Some(classes) = inputs.classes {
            // SAFETY: Only the diagnostics configuration provides this
            // synchronous EL2 sample operation and retains the service.
            unsafe { classes(now, inputs.service) };
        }
        let mut cur = Hardware::default();
        // SAFETY: The V3D owner reads its hardware counters synchronously
        // into an exclusive record matching v3d71_hw.hpp.
        unsafe { (inputs.counters)(&mut cur) };
        let current = BusyTime {
            cl_us: cur.cl_us,
            csd_us: cur.csd_us,
            tfu_us: cur.tfu_us,
        };
        let usage = current.utilization(self.previous, elapsed);
        self.previous = current;
        let mut display_stats = Scanout::default();
        let mut second_stats = Scanout::default();
        inputs.display(0, &mut display_stats);
        inputs.display(1, &mut second_stats);
        let Some(dict) = Dictionary::new(44) else {
            return;
        };
        dict.number(c"Device Utilization %", usage.device.into());
        dict.number(c"Renderer Utilization %", usage.renderer.into());
        dict.number(c"Tiler Utilization %", usage.tiler.into());
        // Firmware readiness is fixed before registration. Issue the same
        // six live reads as the native mailbox telemetry request.
        let tel = pectin_platform_mailbox_channel::readings(
            |words| matches!(inputs.mailbox.exchange(words), Reply::Received),
            inputs.ready,
        );
        if tel.temperature != 0 {
            dict.number(c"Temperature(C)", u64::from(tel.temperature / 1000));
        }
        if tel.v3d != 0 {
            dict.number(c"Core Clock(MHz)", u64::from(tel.v3d / 1_000_000));
        }
        dict.number(c"In use system memory", cur.alloc_bytes);
        dict.number(c"Alloc system memory", cur.alloc_bytes);
        dict.number(c"In use system memory (driver)", cur.alloc_bytes);
        dict.number(c"PectinPrimaryFlipsArmed", display_stats.armed);
        dict.number(c"PectinPrimaryFlipsConfirmed", display_stats.confirmed);
        dict.number(c"PectinPrimaryFlipsUncertain", display_stats.uncertain);
        dict.number(c"PectinSecondFlipsArmed", second_stats.armed);
        dict.number(c"PectinSecondFlipsConfirmed", second_stats.confirmed);
        dict.number(
            c"PectinSecondCopiesStarted",
            second_stats.presentation.copies,
        );
        dict.number(
            c"PectinSecondPresentationFailures",
            second_stats.presentation.failures,
        );
        let p = &display_stats.presentation;
        dict.number(c"PectinPrimaryCopiesRejected", p.rejected);
        dict.number(c"PectinPrimaryCopiesStarted", p.copies);
        dict.number(c"PectinPrimaryPresentationFailures", p.failures);
        dict.number(c"PectinPrimaryExpired", p.expired);
        dict.number(c"PectinPrimarySuperseded", p.superseded);
        dict.number(c"PectinPrimaryEarlySwaps", p.early);
        dict.number(c"PectinPrimaryEarlySuperseded", p.early_superseded);
        dict.number(c"PectinPrimaryOtherHeld", p.other_held);
        dict.number(c"PectinPrimaryInvalidTarget", p.rejection.invalid);
        dict.number(c"PectinPrimaryMissingSurface", p.rejection.missing);
        dict.number(c"PectinPrimaryUnsupportedSource", p.rejection.unsupported);
        dict.number(c"PectinPrimaryNoConversion", p.rejection.unconverted);
        dict.number(c"PectinPrimaryBeforeAcquire", p.rejection.before_acquire);
        dict.number(c"PectinPrimaryMappingFailed", p.rejection.mapping);
        dict.number(c"PectinPrimaryRejectPresentUs", p.rejection.present_us);
        dict.number(c"PectinPrimaryRejectAcquireUs", p.rejection.acquire_us);
        dict.number(c"PectinPrimaryRejectHardwareUs", p.rejection.hardware_us);
        dict.number(c"PectinPrimaryRejectBuffersUs", p.rejection.buffers_us);
        dict.number(c"PectinPrimaryRejectResolveUs", p.rejection.resolve_us);
        dict.number(c"recoveryCount", cur.recoveries);
        dict.number(c"V3DFailedResetCount", cur.failed_resets);
        dict.number(c"V3DAddressBytes", cur.address_bytes);
        dict.number(c"V3DAddressHoles", cur.address_holes);
        dict.number(c"V3DAddressLostBytes", cur.address_lost_bytes);
        dict.number(c"V3DDeadlineExtensions", cur.deadline_extensions);
        dict.number(c"V3DJobTimeouts", cur.timeouts);
        dict.number(c"V3DJobPageFaults", cur.page_faults);
        dict.number(c"V3DJobOutOfMemory", cur.out_of_memory);

        // SAFETY: The registered service remains live for boot. Release our
        // dictionary before publishing individual client samples.
        unsafe {
            kpi_IORegistryEntry_setPropObj(
                inputs.service,
                c"PerformanceStatistics".as_ptr(),
                dict.object.0,
            )
        };
        drop(dict);
        inputs.publish_clients();
    }
}
