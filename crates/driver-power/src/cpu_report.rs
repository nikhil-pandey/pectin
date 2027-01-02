//! CPU complex IOReport provider from drivers/power/cpu_report.cpp at 98f2af4b.
//! XNU accounts for the one shared A76 clock across transitions and reads.
#![allow(
    unsafe_code,
    reason = "IOService construction, generated virtual method slots and IOReport callbacks"
)]

use crate::dvfs::{MAX_LEVELS, OperatingPoint, Table};
use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};

type Object = *mut c_void;
type Method = unsafe extern "C" fn(Object, Object, u32, Object, Object) -> i32;

const CHANNEL: u64 = 0x5043_5055_0000_0000; // PCPU
const HARDWARE_TICKS: u64 = (1 << 56) | (1 << 48); // IOReportTypes.h
const PERFORMANCE: u16 = 1 << 3;
const UNSUPPORTED: i32 = 0xe000_02c7_u32 as i32;

// SAFETY: Signatures follow darwin_abi.hpp and the IOReport declarations
// in cpu_report.cpp at 98f2af4b. The linker validates this exact import set.
unsafe extern "C" {
    fn kpi_IORegistryEntry_getPlane(name: *const c_char) -> Object;
    fn kpi_IORegistryEntry_fromPath(
        path: *const c_char,
        plane: Object,
        residual: *mut c_char,
        length: *mut i32,
        from: Object,
    ) -> Object;
    fn kpi_IORegistryEntry_setName(entry: Object, name: *const c_char, plane: Object);
    fn kpi_IORegistryEntry_setPropObj(entry: Object, key: *const c_char, value: Object) -> bool;
    fn kpi_OSData_withBytes(bytes: *const c_void, count: u32) -> Object;
    fn kpi_OSObject_release(object: Object);
    fn kpi_IOMallocData(bytes: usize) -> Object;
    fn kpi_IOFreeData(storage: Object, bytes: usize);
    fn kpi_IOService_alloc(meta: *const c_void) -> Object;
    fn kpi_IOService_init(service: Object, props: Object) -> bool;
    fn kpi_IOService_attach(service: Object, manager: Object) -> bool;
    fn kpi_IOService_start(service: Object, manager: Object) -> bool;
    fn kpi_IOService_detach(service: Object, manager: Object);
    fn kpi_IOService_registerService(service: Object, options: u32);
    fn kpi_IOStateReporter_with(service: Object, category: u16, states: i32, units: u64) -> Object;
    fn kpi_IOStateReporter_setChannelState(reporter: Object, channel: u64, index: u64) -> i32;
    fn kpi_IOReporter_addChannel(reporter: Object, channel: u64, label: *const c_char) -> i32;
    fn kpi_IOReportLegend_addReporterLegend(
        service: Object,
        reporter: Object,
        group: *const c_char,
        subgroup: *const c_char,
    ) -> i32;
    fn kpi_IOReporter_configureReport(
        reporter: Object,
        list: Object,
        action: u32,
        result: Object,
        destination: Object,
    ) -> i32;
    fn kpi_IOReporter_updateReport(
        reporter: Object,
        list: Object,
        action: u32,
        result: Object,
        destination: Object,
    ) -> i32;
}

// Followed in the same allocation by the two prefix words and the target's
// complete IOService vtable. Keep the original levels even when a governor
// self-test later narrows its table to the two endpoints.
#[repr(C)]
struct Clock {
    levels: Table,
    reporter: Object,
}

const _: () = {
    assert!(size_of::<Clock>() == 144 && align_of::<Clock>() == 8);
    assert!(offset_of!(Clock, levels) == 0 && offset_of!(Clock, reporter) == 136);
    assert!(size_of::<Table>() == (MAX_LEVELS + 1) * size_of::<u32>());
};

static ACTIVE: AtomicPtr<Clock> = AtomicPtr::new(ptr::null_mut());

fn active() -> Option<&'static Clock> {
    // SAFETY: Only publish installs the fully initialized instance. A
    // successful registration retains the allocation and reporter for boot.
    unsafe { ACTIVE.load(Ordering::Acquire).as_ref() }
}

unsafe extern "C" fn configure(
    _: Object,
    list: Object,
    action: u32,
    result: Object,
    destination: Object,
) -> i32 {
    let Some(clock) = active() else {
        return UNSUPPORTED;
    };
    // SAFETY: XNU supplies the original configureReport arguments. Only the
    // receiver changes to the corresponding live IOStateReporter.
    unsafe { kpi_IOReporter_configureReport(clock.reporter, list, action, result, destination) }
}

unsafe extern "C" fn update(
    _: Object,
    list: Object,
    action: u32,
    result: Object,
    destination: Object,
) -> i32 {
    let Some(clock) = active() else {
        return UNSUPPORTED;
    };
    // SAFETY: XNU lends the report list, result and destination synchronously.
    unsafe { kpi_IOReporter_updateReport(clock.reporter, list, action, result, destination) }
}

unsafe fn publish(
    clock: *mut Clock,
    manager: Object,
    service: Object,
    points: Object,
    initial: u32,
) -> bool {
    // SAFETY: All three XNU references are held by startup. The clock owns
    // its copied levels and table. No callback can observe a partial clock.
    unsafe {
        if !kpi_IOService_init(service, ptr::null_mut()) {
            return false;
        }
        kpi_IORegistryEntry_setName(service, c"PectinCPUClock".as_ptr(), ptr::null_mut());
        if !kpi_IOService_attach(service, manager) {
            return false;
        }
        // Attachment supplies the registry ID required by the reporter.
        let reporter = kpi_IOStateReporter_with(
            service,
            PERFORMANCE,
            (*clock).levels.count as i32,
            HARDWARE_TICKS,
        );
        if !reporter.is_null()
            && kpi_IOReporter_addChannel(reporter, CHANNEL, c"PCPU".as_ptr()) == 0
            && kpi_IOStateReporter_setChannelState(reporter, CHANNEL, initial.into()) == 0
            && kpi_IOService_start(service, manager)
            && kpi_IOReportLegend_addReporterLegend(
                service,
                reporter,
                c"CPU Stats".as_ptr(),
                c"CPU Complex Performance States".as_ptr(),
            ) == 0
            && kpi_IORegistryEntry_setPropObj(manager, c"voltage-states5-sram".as_ptr(), points)
        {
            (&raw mut (*clock).reporter).write(reporter);
            ACTIVE.store(clock, Ordering::Release);
            kpi_IOService_registerService(service, 0);
            return true;
        }
        if !reporter.is_null() {
            kpi_OSObject_release(reporter);
        }
        kpi_IOService_detach(service, manager);
    }
    false
}

/// # Safety
/// Run once before the governor thread starts. Supply the initialized rate
/// table, actual IOService metaclass and its boot-lifetime vtable, including
/// two prefix words and the generated slot count and report method indices.
// SAFETY: vc_mailbox.cpp checks both slots against the current binding header.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_cpu_report_start(
    rates: &Table,
    current_hz: u32,
    meta: *const c_void,
    original: *const u64,
    methods: u32,
    configure_slot: u32,
    update_slot: u32,
) -> bool {
    let mut points = [const { MaybeUninit::<OperatingPoint>::uninit() }; MAX_LEVELS];
    if current_hz == 0 || !rates.encode(&mut points) {
        return false;
    }
    if configure_slot >= methods || update_slot >= methods || configure_slot == update_slot {
        return false;
    }
    // SAFETY: The registry path and plane name are permanent C strings.
    // fromPath returns a retained entry and takes no residual output here.
    let manager = unsafe {
        let plane = kpi_IORegistryEntry_getPlane(c"IODeviceTree".as_ptr());
        if plane.is_null() {
            return false;
        }
        kpi_IORegistryEntry_fromPath(
            c"/pmgr".as_ptr(),
            plane,
            ptr::null_mut(),
            ptr::null_mut(),
            ptr::null_mut(),
        )
    };
    if manager.is_null() {
        return false;
    }

    let bytes = size_of::<Clock>() + (methods as usize + 2) * size_of::<u64>();
    let data_bytes = rates.count * size_of::<OperatingPoint>() as u32;
    // SAFETY: encode filled exactly count complete eight-byte records. OSData
    // copies those bytes. The provider and aligned clock allocations are
    // independent. Keep the same allocation and cleanup order on failure.
    let (data, service, clock) = unsafe {
        (
            kpi_OSData_withBytes(points.as_ptr().cast(), data_bytes),
            kpi_IOService_alloc(meta),
            kpi_IOMallocData(bytes).cast::<Clock>(),
        )
    };
    let mut ready = false;
    if !service.is_null() && !clock.is_null() && !data.is_null() {
        // SAFETY: The Clock prefix and trailing table occupy disjoint regions.
        // The repr(C) rate table contains exactly 33 initialized u32 words.
        // Copy them individually to avoid the toolchain memcpy's use of x18.
        unsafe {
            let source = ptr::from_ref(rates).cast::<u32>();
            let dest = (&raw mut (*clock).levels).cast::<u32>();
            for i in 0..=MAX_LEVELS {
                dest.add(i).write_volatile(source.add(i).read());
            }
            let table = clock.add(1).cast::<c_void>();
            let slots = pectin_kernel_iokit::clone_vtable(original, methods, |_| table);
            slots
                .add(configure_slot as usize)
                .write(configure as Method as usize as u64);
            slots
                .add(update_slot as usize)
                .write(update as Method as usize as u64);
            // Only the new service uses the private methods. Restore the
            // original vptr before releasing any unsuccessfully attached service.
            let vptr = service.cast::<*const u64>();
            vptr.write(slots);
            ready = publish(
                clock,
                manager,
                service,
                data,
                rates.nearest_index(current_hz.into()),
            );
            if !ready {
                vptr.write(original.add(2));
            }
        }
    }
    // SAFETY: Only an unpublished allocation is disposable. The two temporary
    // references are balanced even if either allocation failed.
    unsafe {
        if !ready {
            if !service.is_null() {
                kpi_OSObject_release(service);
            }
            if !clock.is_null() {
                kpi_IOFreeData(clock.cast(), bytes);
            }
        }
        if !data.is_null() {
            kpi_OSObject_release(data);
        }
        kpi_OSObject_release(manager);
    }
    ready
}

// SAFETY: The native mailbox passes only the acknowledged scalar frequency.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_cpu_report_acknowledged(hz: u32) {
    if let Some(clock) = active()
        && hz != 0
    {
        let index = clock.levels.nearest_index(hz.into());
        // SAFETY: Active clocks retain their reporter and immutable levels.
        unsafe { kpi_IOStateReporter_setChannelState(clock.reporter, CHANNEL, index.into()) };
    }
}
