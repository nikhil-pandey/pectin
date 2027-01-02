//! AppleSMC and HID sensor publication from drivers/sensors/smc_pi5.cpp at ebba80a8.
#![allow(
    unsafe_code,
    reason = "26B131 IOKit classes, virtual methods and boot-lifetime registration"
)]
mod client;
mod sys;
mod thermal;

use crate::smc_requests;
use core::ffi::{CStr, c_void};
use core::ptr;
use pectin_kernel_iokit::{
    class::{self, Definition, MetaClass},
    clone_vtable, log_words, with_module,
};
use sys::*;

// Use one boot allocation. After registration each callback reads only
// the published fields of its own class. Clients never borrow all of State.
#[repr(C)]
struct State {
    smc_meta: MetaClass,
    client_meta: MetaClass,
    hid_meta: MetaClass,
    smc_table: *mut u64,
    client_table: *mut u64,
    hid_table: *mut u64,
    base_destroy: u64,
    service: Object,
    work_loop: Object,
    sensor_offset: u32,
    registered: u32,
    started: bool,
}
static mut STATE: *mut State = ptr::null_mut();

unsafe extern "C" fn no_factory(_: *const c_void) -> Object {
    ptr::null_mut()
}
unsafe extern "C" fn no_destroy(_: Object) {}
unsafe extern "C" fn unsupported(_: Object) -> i32 {
    client::UNSUPPORTED
}

unsafe fn initialize(
    meta: *mut MetaClass,
    name: &'static CStr,
    parent: *const c_void,
    bytes: u32,
) -> bool {
    let definition = Definition {
        name: name.as_ptr(),
        parent,
        bytes,
        factory: no_factory as *const () as u64,
    };
    // SAFETY: The startup thread owns the class storage. Both parent
    // and name remain live for every instance of the new class.
    unsafe {
        class::initialize(
            meta,
            &raw const kpi_vtable_OSMetaClass,
            definition,
            |n| kpi_IOMallocData(n),
            |m, name, p, n| kpi_OSMetaClass_ctor(m, name, p, n),
        )
    }
}

unsafe fn method(table: *mut u64, index: u32, address: *const ()) {
    // SAFETY: The build verifies each index against its own table. The
    // caller installs the matching signature before any client can enter.
    unsafe { table.add(index as usize).write(address as u64) }
}

unsafe fn construct(
    obj: Object,
    bytes: u32,
    meta: *const MetaClass,
    table: *mut u64,
    ctor: unsafe extern "C" fn(Object, *const c_void),
) {
    // SAFETY: Each allocation is fresh and rounded to 16 bytes. Install
    // the private address point after the base constructor has run.
    unsafe {
        for i in 0..bytes as usize / 8 {
            obj.cast::<u64>().add(i).write_volatile(0)
        }
        ctor(obj, meta.cast());
        obj.cast::<*mut u64>().write(table);
        kpi_OSMetaClass_instanceConstructed(meta.cast());
    }
}

unsafe extern "C" fn meta(_: *const c_void) -> *const c_void {
    // SAFETY: STATE was allocated before the service and is never freed.
    unsafe { (&raw const (*STATE).smc_meta).cast() }
}

// Keep userspace IOServiceMatching("AppleSMC") discovery independent
// from kernel driver personality matching.
unsafe extern "C" fn match_score(_: Object, _: Object, _: *mut i32) -> bool {
    false
}
unsafe extern "C" fn matches(_: Object, table: Object) -> bool {
    // SAFETY: A non-null dictionary is borrowed synchronously from IOKit.
    unsafe {
        table.is_null()
            || (kpi_OSDictionary_getObject(table, c"CFBundleIdentifier".as_ptr()).is_null()
                && kpi_OSDictionary_getObject(table, c"IOClass".as_ptr()).is_null())
    }
}

unsafe fn service(
    resources: Object,
    slots: &[u32; 8],
    client_slots: &[u32; 6],
    apple_count: u32,
) -> bool {
    let [count, d1, d0, get_meta, score, matching, new5, new4] = *slots;
    // SAFETY: Startup holds exclusive access to the unpublished tables.
    // The original AppleSMC service can be unavailable on this platform.
    // Preserve the IOService parent and sizing rules in that case.
    unsafe {
        let state = STATE;
        let apple = &raw const kpi_gMetaClass_AppleSMC;
        let loaded = kpi_OSKextLoadKextWithIdentifier(c"com.apple.driver.AppleSMC".as_ptr()) == 0
            && apple.read_volatile() != 0;
        let mut size = 0x300;
        let parent = if loaded {
            let base = kpi_OSMetaClass_getClassSize(apple.cast());
            if base > size && base <= 0x2000 {
                size = base.next_multiple_of(16)
            }
            apple.cast()
        } else {
            (&raw const kpi_gMetaClass_IOService).cast()
        };
        let ok = with_module(c"com.apple.driver.FairPlayIOKit", || {
            initialize(
                &raw mut (*state).client_meta,
                c"PectinPi5SMCClient",
                (&raw const kpi_gMetaClass_IOUserClient).cast(),
                client::SIZE,
            ) && initialize(&raw mut (*state).smc_meta, c"PectinPi5SMC", parent, size)
        });
        if !ok {
            log_words(c"[pectin:smc] OSMetaClass init failed\n", &[]);
            return false;
        }
        let user = clone_vtable(&raw const kpi_vtable_IOUserClient, client_slots[0], |n| {
            kpi_IOMallocData(n)
        });
        (*state).client_table = user;
        let total = count.max(apple_count);
        let raw = kpi_IOMallocData((total as usize + 2) * 8).cast::<u64>();
        let obj = kpi_IOMallocData(size as usize);
        (*state).service = obj;
        if user.is_null() || raw.is_null() || obj.is_null() {
            return false;
        }
        // Copy only IOService's prefix and methods. Every additional
        // AppleSMC-specific slot keeps the original unsupported response.
        let original = &raw const kpi_vtable_IOService;
        for i in 0..count as usize + 2 {
            raw.add(i).write_volatile(original.add(i).read())
        }
        let table = raw.add(2);
        for i in count..total {
            method(table, i, unsupported as *const ())
        }
        (*state).smc_table = table;
        client::install(user, client_slots);
        method(table, d1, no_destroy as *const ());
        method(table, d0, no_destroy as *const ());
        method(table, get_meta, meta as *const ());
        method(table, score, match_score as *const ());
        method(table, matching, matches as *const ());
        method(table, new5, client::new_client as *const ());
        method(table, new4, client::without_properties as *const ());

        construct(
            obj,
            size,
            &raw const (*state).smc_meta,
            table,
            kpi_IOService_ctor,
        );
        if !kpi_IOService_init(obj, ptr::null_mut()) {
            return false;
        }
        kpi_IORegistryEntry_setName(obj, c"AppleSMC".as_ptr(), ptr::null_mut());
        kpi_IORegistryEntry_setPropStr(obj, c"IOClass".as_ptr(), c"PectinPi5SMC".as_ptr());
        kpi_IORegistryEntry_setPropStr(
            obj,
            c"IOUserClientClass".as_ptr(),
            c"PectinPi5SMCClient".as_ptr(),
        );
        kpi_IORegistryEntry_setPropStr(obj, c"smc-version".as_ptr(), c"2.55f0".as_ptr());
        kpi_IORegistryEntry_setPropBool(obj, c"Built-In".as_ptr(), true);
        if !kpi_IOService_attach(obj, resources) {
            return false;
        }
        kpi_IOService_start(obj, resources);
        kpi_IOService_registerService(obj, 0);
        let (count, active) = smc_requests::key_count();
        let kind = if loaded {
            c"AppleSMC subclass"
        } else {
            c"IOService fallback"
        };
        log_words(
            c"[pectin:smc] Published AppleSMC (%s, %u keys, nvme=%u fan=%u)\n",
            &[
                kind.as_ptr() as u64,
                count.into(),
                nvme_online().into(),
                active.into(),
            ],
        );
        true
    }
}

/// Publish AppleSMC and the independently available thermal HID services.
///
/// # Safety
/// Call from serialized startup with the checked 26B131 method lists and
/// AppleSMC table length. All platform services must have boot lifetime.
pub unsafe fn start_smc(
    slots: &[u32; 8],
    client_slots: &[u32; 6],
    apple_count: u32,
    hid: &[u32; 9],
) -> bool {
    // SAFETY: The retained state contains only zero-valid scalar fields,
    // raw pointers and initially empty metaclasses. Each class initializes
    // its own fields before publishing any callbacks that read them.
    unsafe {
        if STATE.is_null() {
            STATE = kpi_IOMallocData(size_of::<State>()).cast();
            if STATE.is_null() {
                return false;
            }
            for i in 0..size_of::<State>() / 8 {
                STATE.cast::<u64>().add(i).write_volatile(0)
            }
        } else if (*STATE).started {
            return true;
        }
        let resources = kpi_IOService_getResourceService();
        if resources.is_null() {
            return false;
        }
        let published = service(resources, slots, client_slots, apple_count);
        thermal::start(resources, hid);
        (*STATE).started = published || (*STATE).registered != 0;
        (*STATE).started
    }
}

pub(crate) fn nvme_available() -> bool {
    // SAFETY: The boot-owned NVMe provider exposes a scalar online flag.
    unsafe { nvme_online() }
}

pub(crate) fn read_nvme() -> Option<u32> {
    let mut value = 0;
    // SAFETY: The provider borrows the one-word result only during the read.
    unsafe { nvme_temperature(&mut value) }.then_some(value)
}
