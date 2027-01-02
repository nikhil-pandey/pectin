//! IOHID temperature services from drivers/sensors/smc_pi5.cpp at ebba80a8.

use super::{STATE, construct, initialize, method, no_destroy, sys::*};
use crate::smc_requests;
use core::ffi::{CStr, c_void};
use core::ptr;
use pectin_kernel_iokit::{clone_vtable, log_words, with_module_handle};

const FAMILY: &CStr = c"com.apple.iokit.IOHIDFamily";
const NAME: &CStr = c"PectinPi5ThermalSensor";

unsafe extern "C" fn meta(_: *const c_void) -> *const c_void {
    // SAFETY: The class was initialized before its table was installed.
    unsafe { (&raw const (*STATE).hid_meta).cast() }
}
unsafe extern "C" fn work_loop(_: *const c_void) -> Object {
    // SAFETY: Both services retain the same permanent work loop.
    unsafe { (*STATE).work_loop }
}
unsafe extern "C" fn page(_: Object) -> u32 {
    0xff00
}
unsafe extern "C" fn usage(_: Object) -> u32 {
    5
}
unsafe extern "C" fn handle_start(obj: Object, provider: Object) -> bool {
    // SAFETY: The base method receives IOHIDFamily's unchanged arguments.
    unsafe {
        !STATE.is_null()
            && !(*STATE).work_loop.is_null()
            && kpi_pwrbtn_IOHIDEventService_handleStart(obj, provider)
    }
}
unsafe extern "C" fn copy_event(obj: Object, kind: u32, _: Object, _: u32) -> Object {
    // SAFETY: The instance ends with the private aligned sensor ID set
    // before initialization. The caller owns the returned temperature event.
    unsafe {
        if kind != 15 || obj.is_null() || STATE.is_null() {
            return ptr::null_mut();
        }
        let id = obj
            .byte_add((*STATE).sensor_offset as usize)
            .cast::<u32>()
            .read();
        let value = smc_requests::hid_temperature(id);
        if value == 0 {
            return ptr::null_mut();
        }
        kpi_pwrbtn_IOHIDEvent_temperatureEvent(kpi_mach_absolute_time(), value, 0)
    }
}

unsafe fn register(
    resources: Object,
    bytes: u32,
    id: u32,
    name: &'static CStr,
    product: &'static CStr,
    location: u32,
) {
    // SAFETY: The allocation includes the private ID after the base object.
    // IOKit owns the published instances and the property values are static.
    unsafe {
        let state = STATE;
        let obj = kpi_IOMallocData(bytes as usize);
        if obj.is_null() {
            return;
        }
        construct(
            obj,
            bytes,
            &raw const (*state).hid_meta,
            (*state).hid_table,
            kpi_pwrbtn_IOHIDEventService_ctor,
        );
        obj.byte_add((*state).sensor_offset as usize)
            .cast::<u32>()
            .write(id);
        if !kpi_pwrbtn_IOHIDEventService_init(obj, ptr::null_mut()) {
            return;
        }
        kpi_IORegistryEntry_setName(obj, name.as_ptr(), ptr::null_mut());
        kpi_IORegistryEntry_setPropStr(obj, c"IOClass".as_ptr(), NAME.as_ptr());
        kpi_IORegistryEntry_setPropStr(obj, c"Product".as_ptr(), product.as_ptr());
        kpi_IORegistryEntry_setPropStr(obj, c"Manufacturer".as_ptr(), c"Raspberry Pi".as_ptr());
        kpi_IORegistryEntry_setPropBool(obj, c"Built-In".as_ptr(), true);
        kpi_IORegistryEntry_setPropU64(obj, c"LocationID".as_ptr(), location.into(), 32);
        if !kpi_IOService_attach(obj, resources)
            || !kpi_pwrbtn_IOHIDEventService_start(obj, resources)
        {
            log_words(
                c"[pectin:smc] IOHIDEventService::start failed for %s\n",
                &[product.as_ptr() as u64],
            );
            return;
        }
        (*state).registered += 1;
    }
}

pub(super) unsafe fn start(resources: Object, slots: &[u32; 9]) {
    let [
        count,
        d1,
        d0,
        get_meta,
        get_loop,
        start,
        get_page,
        get_usage,
        copy,
    ] = *slots;
    // SAFETY: The caller owns startup. The release-checked table is the
    // same one used by the power button. No object exists until all
    // overrides and the sensor ID offset have been installed.
    unsafe {
        let state = STATE;
        let rc = kpi_OSKextLoadKextWithIdentifier(FAMILY.as_ptr());
        let parent = (&raw const kpi_pwrbtn_gMetaClass_IOHIDEventService).cast();
        let base = kpi_OSMetaClass_getClassSize(parent);
        if rc != 0 || !(1..=0x400).contains(&base) {
            log_words(
                c"[pectin:smc] IOHIDFamily unavailable (rc=0x%x base=0x%x); skipping HID sensors\n",
                &[rc as u32 as u64, base.into()],
            );
            return;
        }
        let offset = base.next_multiple_of(16);
        let size = offset + 16;
        let result = with_module_handle(FAMILY, || {
            initialize(&raw mut (*state).hid_meta, NAME, parent, size)
        });
        if !matches!(result, Some((true, 0))) {
            return;
        }
        let table = clone_vtable(&raw const kpi_pwrbtn_vtable_IOHIDEventService, count, |n| {
            kpi_IOMallocData(n)
        });
        (*state).hid_table = table;
        (*state).work_loop = kpi_pwrbtn_IOWorkLoop_workLoop();
        (*state).sensor_offset = offset;
        if table.is_null() || (*state).work_loop.is_null() {
            return;
        }
        method(table, d1, no_destroy as *const ());
        method(table, d0, no_destroy as *const ());
        method(table, get_meta, meta as *const ());
        method(table, get_loop, work_loop as *const ());
        method(table, start, handle_start as *const ());
        method(table, get_page, page as *const ());
        method(table, get_usage, usage as *const ());
        method(table, copy, copy_event as *const ());

        register(
            resources,
            size,
            0,
            c"PectinPi5SoCTempSensor",
            c"PMU tdie1",
            0x1001,
        );
        if nvme_online() {
            register(
                resources,
                size,
                1,
                c"PectinPi5NVMeTempSensor",
                c"NAND CH0 temp",
                0x1002,
            )
        }
        log_words(
            c"[pectin:smc] Published %u HID thermal sensor(s) (0xFF00/0x0005)\n",
            &[(*state).registered.into()],
        );
    }
}
