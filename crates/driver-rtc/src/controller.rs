//! IORTC service and PMIC diagnostics from drivers/rtc/rtc_bcm2712.cpp and
//! platform/bcm2712/vc_mailbox.cpp at d5565395.
#![allow(
    unsafe_code,
    reason = "boot-owned XNU service and serialized IORTC methods"
)]

use crate::battery;
use crate::calendar;
use crate::clock::{Adjustment, Calendar, Change, Clock, Sample, Snapshot};
use crate::kpi::*;
use crate::mailbox::{Frame, Reply, Transport};
use core::ffi::{CStr, c_void};
use core::mem::MaybeUninit;
use core::ptr;
use pectin_kernel_iokit::{class::MetaClass, service::Service};
use pectin_platform_mailbox_channel::{Channel, Mailbox as _};

const NAME: &CStr = c"PectinRTC";
static mut CLASS: MetaClass = MetaClass::EMPTY;
static mut SERVICE: Object = ptr::null_mut();
static mut LOCK: Object = ptr::null_mut();
static mut CHANNEL: *const Channel = ptr::null();
static mut CALENDAR: MaybeUninit<Calendar> = MaybeUninit::uninit();

pub(super) struct Mailbox(&'static Channel);

impl Transport for Mailbox {
    fn send(&mut self, frame: &mut Frame) -> Reply {
        self.0.exchange(frame)
    }

    fn failure(&mut self, write: bool, reg: u32, value: u32, received: bool, frame: &Frame) {
        static mut READS: u32 = 0;
        static mut WRITES: u32 = 0;
        // SAFETY: Only the startup thread or the clock lock holder owns a
        // Mailbox. The channel has released its own lock. The two messages
        // consume the request fields and the same five response words.
        unsafe {
            let count = if write {
                &raw mut WRITES
            } else {
                &raw mut READS
            };
            if *count >= 8 {
                return;
            }
            *count += 1;
            let ok = u32::from(received);
            if write {
                log!(
                    c"[pectin:rtc] set_rtc_reg(reg=%u, val=%u) failed: call_ok=%u status=0x%08x tag=0x%08x resp=0x%08x val0=0x%08x val1=0x%08x\n",
                    reg, value, ok, frame[1], frame[2], frame[4], frame[5], frame[6],
                );
            } else {
                log!(
                    c"[pectin:rtc] get_rtc_reg(reg=%u) failed: call_ok=%u status=0x%08x tag=0x%08x resp=0x%08x val0=0x%08x val1=0x%08x\n",
                    reg, ok, frame[1], frame[2], frame[4], frame[5], frame[6],
                );
            }
        }
    }
}

/// # Safety
/// Only enter from the registered clock or the startup thread after lock
/// allocation. Return synchronously and never reenter the clock.
pub(super) unsafe fn locked<T>(work: impl FnOnce(&mut Calendar, &mut Mailbox) -> T) -> T {
    // SAFETY: Registration installs the lock and permanent channel before
    // publishing methods. The exclusive calendar loan ends before unlock.
    unsafe {
        kpi_IOLockLock(LOCK);
        let state = &mut *ptr::addr_of_mut!(CALENDAR).cast::<Calendar>();
        let result = work(state, &mut Mailbox(&*CHANNEL));
        kpi_IOLockUnlock(LOCK);
        result
    }
}

unsafe fn publish_time(target: Object, time: Sample) {
    if target.is_null() || !time.readable {
        return;
    }
    // SAFETY: The service remains live and property setters copy the values.
    unsafe {
        kpi_IORegistryEntry_setPropU64(target, c"RTCEpochSeconds".as_ptr(), time.raw.into(), 64);
        kpi_IORegistryEntry_setPropBool(target, c"RTCTimeValid".as_ptr(), time.valid);
    }
}

unsafe fn publish_snapshot(target: Object, state: &Snapshot, report: battery::BatteryReport) {
    let battery = &state.battery;
    // SAFETY: The attached service and property names live for the boot.
    unsafe {
        let number = |key: &CStr, value: u32| {
            kpi_IORegistryEntry_setPropU64(target, key.as_ptr(), value.into(), 32);
        };
        publish_time(target, state.time);
        kpi_IORegistryEntry_setPropBool(target, c"RTCBatteryPresent".as_ptr(), report.present);
        if battery.bbat_ok {
            number(c"RTCBatteryMicrovolts", battery.bbat_uv);
            number(c"RTCBatteryMillivolts", report.battery_mv);
        }
        if battery.chg_ok {
            number(c"RTCChargeMicrovolts", battery.chg_uv);
            number(c"RTCChargeMillivolts", report.charge_mv);
        }
        if battery.chg_range_ok {
            number(c"RTCChargeMinMicrovolts", battery.chg_min_uv);
            number(c"RTCChargeMaxMicrovolts", battery.chg_max_uv);
        }
        if state.alarm_known {
            number(c"RTCAlarmEnabled", state.alarm & 1);
        }
    }
}

fn seconds(time: Sample) -> u32 {
    if time.valid { time.raw } else { 0 }
}

unsafe extern "C" fn read_seconds(_: Object) -> i64 {
    // SAFETY: IORTC is live. Hold the clock lock from sample to publication.
    unsafe {
        locked(|_, mailbox| {
            let time = mailbox.sample();
            publish_time(SERVICE, time);
            seconds(time).into()
        })
    }
}

unsafe extern "C" fn read_utc(service: Object, sec: *mut u64, ns: *mut u32) {
    // SAFETY: XNU supplies optional, aligned outputs for this invocation.
    unsafe {
        let value = read_seconds(service);
        if !sec.is_null() {
            sec.write(value as u64);
        }
        if !ns.is_null() {
            ns.write(0);
        }
    }
}

pub(super) unsafe fn store(adjustment: Adjustment) {
    // SAFETY: All callers enter with the clock installed, outside its lock.
    // The change, publication and unsaved marker share one critical section.
    unsafe {
        let result = locked(|clock, mailbox| {
            let write = clock.store(
                mailbox,
                adjustment,
                || calendar::monotonic_usecs(),
                || {
                    let mut uptime = 0;
                    let mut ns = 0;
                    kpi_clock_get_uptime(&mut uptime);
                    kpi_absolutetime_to_nanoseconds(uptime, &mut ns);
                    ns / 1000
                },
                |raw| {
                    publish_time(
                        SERVICE,
                        Sample {
                            raw,
                            readable: true,
                            valid: true,
                        },
                    )
                },
            );
            if write.warn_unsaved {
                log!(c"[pectin:rtc] could not save the monotonic clock's start\n");
            }
            write
        });
        if result.warn_invalid {
            log!(c"[pectin:rtc] time outside PMIC range\n");
        }
        match result.change {
            Change::Failed => log!(c"[pectin:rtc] firmware write failed\n"),
            Change::Stored => log!(c"[pectin:rtc] wrote %u seconds\n", result.written),
            Change::Invalid | Change::Deferred => {}
        }
    }
}

unsafe extern "C" fn write_seconds(_: Object, sec: i64) {
    // SAFETY: IORTC is live. Negative epochs convert beyond the PMIC range.
    unsafe { store(Adjustment::Time(sec as u64, 0)) };
}

unsafe extern "C" fn write_utc(_: Object, sec: u64, ns: u32) {
    // SAFETY: IORTC calls this setter on the installed clock.
    unsafe { store(Adjustment::Time(sec, ns)) };
}

// The unused alarm register holds the start of the monotonic clock.
unsafe extern "C" fn alarm(_: Object, _: u32) {}

unsafe extern "C" fn get_meta(_: *const c_void) -> *const c_void {
    ptr::addr_of!(CLASS).cast()
}

unsafe fn retire_previous_clocks(replacement: Object) {
    // SAFETY: Match one clock at a time. XNU releases no copied reference
    // here. Asynchronous termination may leave sysctl clients using a clock,
    // so keep the reference to each terminated service for the entire boot.
    unsafe {
        for _ in 0..8 {
            let query = kpi_IOService_serviceMatching(c"IORTC".as_ptr(), ptr::null_mut());
            if query.is_null() {
                return;
            }
            let found = kpi_IOService_copyMatchingService(query);
            kpi_OSObject_release(query);
            if found.is_null() {
                return;
            }
            if found == replacement {
                kpi_OSObject_release(found);
                return;
            }
            if !kpi_IOService_terminate(found, 1) {
                return;
            }
        }
    }
}

/// # Safety
/// Call from serialized board startup. Supply the boot-lifetime mailbox when
/// ready, an optional charging voltage and the selected IORTC method indices.
// SAFETY: root_search.cpp checks each index against the release's slot count.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_rtc_register(
    channel: Option<&'static Channel>,
    charge: Option<&u32>,
    slots: &[u32; 9],
) -> bool {
    // SAFETY: Before attachment only this thread uses the channel and
    // calendar. Set the lock and initialized state before installing methods.
    unsafe {
        if !SERVICE.is_null() {
            return true;
        }
        let mut enabled = 1i32;
        if kpi_PE_parse_boot_argn(c"pectin_rtc".as_ptr(), (&raw mut enabled).cast(), 4) != 0
            && enabled == 0
        {
            return false;
        }
        let Some(channel) = channel else { return false };
        let mut mailbox = Mailbox(channel);
        if let Some(&uv) = charge
            && !mailbox.charge(uv)
        {
            log!(
                c"[pectin:rtc] firmware did not set battery charging to %u uV\n",
                uv
            );
        }
        let mut initial = Snapshot::default();
        mailbox.inspect(&mut initial);
        if !initial.time.readable {
            return false;
        }
        let resources = kpi_IOService_getResourceService();
        if resources.is_null() {
            return false;
        }
        if LOCK.is_null() {
            LOCK = kpi_IOLockAlloc();
        }
        if LOCK.is_null() {
            return false;
        }
        CHANNEL = channel;
        ptr::addr_of_mut!(CALENDAR).write(MaybeUninit::new(Calendar::default()));
        let [
            count,
            d0,
            d1,
            meta,
            gmt_read,
            gmt_write,
            utc_read,
            utc_write,
            set_alarm,
        ] = *slots;
        let controller = Service {
            name: NAME,
            class: ptr::addr_of_mut!(CLASS),
            parent: ptr::addr_of!(kpi_gMetaClass_IORTC).cast(),
            table: ptr::addr_of!(kpi_vtable_IORTC),
            count,
            destructors: [d0, d1],
            construct: kpi_IORTC_ctor,
        };
        let instance = controller.attach(
            resources,
            &[
                (meta, get_meta as *const ()),
                (gmt_read, read_seconds as *const ()),
                (gmt_write, write_seconds as *const ()),
                (utc_read, read_utc as *const ()),
                (utc_write, write_utc as *const ()),
                (set_alarm, alarm as *const ()),
            ],
        );
        if instance.is_null() {
            return false;
        }
        retire_previous_clocks(instance);
        kpi_IORegistryEntry_setName(instance, NAME.as_ptr(), ptr::null_mut());
        kpi_IORegistryEntry_setPropStr(instance, c"IOClass".as_ptr(), NAME.as_ptr());
        let mut status = [MaybeUninit::new(0); 64];
        let report = battery::report(&initial.battery, &mut status);
        publish_snapshot(instance, &initial, report);
        SERVICE = instance;
        kpi_IOService_start(instance, resources);
        kpi_IOService_registerService(instance, 0);
        kpi_IOService_publishResource(c"IORTC".as_ptr(), instance);
        log!(
            c"[pectin:rtc] DA9091 clock %u seconds, %s\n",
            seconds(initial.time),
            status.as_ptr()
        );
        calendar::register();
        if initial.time.valid {
            kpi_clock_initialize_calendar();
        }
        true
    }
}
