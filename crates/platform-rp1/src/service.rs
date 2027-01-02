//! Built-in RP1 PCI service from platform/bcm2712/rp1.cpp at 33de758c.
#![allow(
    unsafe_code,
    reason = "permanent XNU class, method table and PCI service"
)]

use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};
use pectin_kernel_iokit::class::{self, Definition, MetaClass};
use pectin_kernel_iokit::{clone_vtable, log_words, with_required_module};

use crate::controller;
use crate::endpoint::Endpoint;

type Object = *mut c_void;
const NAME: &CStr = c"PectinRP1";
const BYTES: usize = 0x180;

// SAFETY: kernel/runtime/darwin_abi.hpp supplies these 26B131 symbols. The
// release linker checks all imports against the selected kernel.
unsafe extern "C" {
    static kpi_gMetaClass_IOPCIDevice: u64;
    static kpi_vtable_OSMetaClass: u64;
    static kpi_vtable_IOService: u64;
    fn kpi_OSKextLoadKextWithIdentifier(name: *const c_char) -> i32;
    fn kpi_IOMallocData(bytes: usize) -> Object;
    fn kpi_OSMetaClass_ctor(class: Object, name: *const c_char, parent: *const c_void, bytes: u32);
    fn kpi_OSMetaClass_instanceConstructed(class: *const c_void);
    fn kpi_IOService_getResourceService() -> Object;
    fn kpi_IOService_ctor(service: Object, class: *const c_void);
    fn kpi_IOService_init(service: Object, properties: Object) -> bool;
    fn kpi_IOService_attach(service: Object, provider: Object) -> bool;
    fn kpi_IOService_start(service: Object, provider: Object) -> bool;
    fn kpi_IOService_registerService(service: Object, options: u32);
    fn kpi_OSDictionary_getObject(table: *const c_void, key: *const c_char) -> Object;
    fn kpi_OSData_withBytes(bytes: *const c_void, len: u32) -> Object;
    fn kpi_OSObject_release(object: *const c_void);
    fn kpi_IORegistryEntry_setName(service: Object, name: *const c_char, plane: *const c_void);
    fn kpi_IORegistryEntry_setPropBool(service: Object, key: *const c_char, value: bool) -> bool;
    fn kpi_IORegistryEntry_setPropObj(service: Object, key: *const c_char, value: Object) -> bool;
    fn kpi_IORegistryEntry_setPropStr(
        service: Object,
        key: *const c_char,
        value: *const c_char,
    ) -> bool;
    fn kpi_IORegistryEntry_setPropU64(
        service: Object,
        key: *const c_char,
        value: u64,
        bits: u32,
    ) -> bool;
}

#[repr(C)]
struct State {
    endpoint: Endpoint,
    pci: MetaClass,
    service: AtomicPtr<c_void>,
}

const _: () = {
    assert!(size_of::<State>() == 104 && align_of::<State>() == 8);
    assert!(offset_of!(State, endpoint) == 0 && offset_of!(State, pci) == 24);
    assert!(offset_of!(State, service) == 96);
};

static STATE: AtomicPtr<State> = AtomicPtr::new(ptr::null_mut());

unsafe extern "C" fn meta(_: *const c_void) -> *const c_void {
    let state = STATE.load(Ordering::Acquire);
    // SAFETY: Only the permanent service calls this method. The startup
    // thread publishes its enclosing state before constructing the class.
    unsafe { (&raw const (*state).pci).cast() }
}

extern "C" fn no_factory(_: *const c_void) -> Object {
    ptr::null_mut()
}

extern "C" fn permanent(_: Object) {}

// Keep PCI personalities from claiming the shared BARs, including those
// used by a running USB root disk. Do not alter the caller's match score.
fn accepts(table: Object) -> bool {
    // SAFETY: XNU lends a live match dictionary or null for this call.
    unsafe {
        table.is_null()
            || (kpi_OSDictionary_getObject(table, c"IOClass".as_ptr()).is_null()
                && kpi_OSDictionary_getObject(table, c"CFBundleIdentifier".as_ptr()).is_null())
    }
}

extern "C" fn matches(_: *const c_void, table: Object) -> bool {
    accepts(table)
}

extern "C" fn scored(_: *const c_void, table: Object, _: *mut i32) -> bool {
    accepts(table)
}

unsafe fn data(device: Object, key: &CStr, bytes: &[u8]) {
    // SAFETY: The property bytes remain live through the copy. On success
    // the registry retains the object, so always release our reference.
    unsafe {
        let value = kpi_OSData_withBytes(bytes.as_ptr().cast(), bytes.len() as u32);
        if !value.is_null() {
            kpi_IORegistryEntry_setPropObj(device, key.as_ptr(), value);
            kpi_OSObject_release(value);
        }
    }
}

unsafe fn properties(device: Object, ep: Endpoint) {
    // SAFETY: IOService::init completed. All strings have static storage
    // and OSData copies the locally encoded values before returning.
    unsafe {
        kpi_IORegistryEntry_setName(device, c"RP1@0".as_ptr(), ptr::null());
        kpi_IORegistryEntry_setPropStr(device, c"IOClass".as_ptr(), NAME.as_ptr());
        kpi_IORegistryEntry_setPropStr(device, c"name".as_ptr(), c"rp1".as_ptr());
        kpi_IORegistryEntry_setPropStr(device, c"model".as_ptr(), c"Raspberry Pi RP1".as_ptr());
        // Preserve the four-byte PCI class even if it describes Ethernet.
        data(
            device,
            c"class-code",
            &(ep.class_revision >> 8).to_ne_bytes(),
        );
        // The 26B131 PCI and Ethernet reporters read eight-byte IDs.
        let id = |key: &CStr, value: u32| data(device, key, &u64::from(value).to_ne_bytes());
        id(c"vendor-id", ep.id & 0xffff);
        id(c"device-id", ep.id >> 16);
        id(c"revision-id", ep.class_revision & 255);
        if ep.subsystem != 0 && ep.subsystem != u32::MAX {
            id(c"subsystem-vendor-id", ep.subsystem & 0xffff);
            id(c"subsystem-id", ep.subsystem >> 16);
        }
        kpi_IORegistryEntry_setPropU64(
            device,
            c"IOPCIExpressLinkStatus".as_ptr(),
            u64::from(ep.link),
            32,
        );
        data(device, c"AAPL,slot-name", c"Built In".to_bytes_with_nul());
        data(device, c"built-in", &[1]);
        kpi_IORegistryEntry_setPropBool(device, c"IOBuiltin".as_ptr(), true);
    }
}

unsafe fn publish(state: *mut State, slots: &[u32; 6]) -> bool {
    // SAFETY: Only inspect the metaclass after successfully loading its
    // family. The RP1 class needs a valid load handle and successful post.
    let (resources, class) = unsafe {
        let resources = kpi_IOService_getResourceService();
        if resources.is_null()
            || kpi_OSKextLoadKextWithIdentifier(c"com.apple.iokit.IOPCIFamily".as_ptr()) != 0
            || (&raw const kpi_gMetaClass_IOPCIDevice).read_volatile() == 0
        {
            return false;
        }
        let class = &raw mut (*state).pci;
        let ready = with_required_module(c"com.apple.driver.FairPlayIOKit", || {
            class::initialize(
                class,
                &raw const kpi_vtable_OSMetaClass,
                Definition {
                    name: NAME.as_ptr(),
                    parent: (&raw const kpi_gMetaClass_IOPCIDevice).cast(),
                    bytes: BYTES as u32,
                    factory: no_factory as *const () as u64,
                },
                |size| kpi_IOMallocData(size),
                |meta, name, parent, size| kpi_OSMetaClass_ctor(meta, name, parent, size),
            )
        });
        if !ready {
            return false;
        }
        (resources, class.cast())
    };

    let &[count, d1, d0, get_meta, score, match_table] = slots;
    // SAFETY: Startup verified the method indices against the full IOService
    // table. The constructor and the private address point both belong to
    // IOService even though the metaclass advertises the PCI parent.
    unsafe {
        let methods = clone_vtable(&raw const kpi_vtable_IOService, count, |size| {
            kpi_IOMallocData(size)
        });
        let device = kpi_IOMallocData(BYTES);
        if methods.is_null() || device.is_null() {
            return false;
        }
        methods
            .add(d1 as usize)
            .write(permanent as *const () as u64);
        methods
            .add(d0 as usize)
            .write(permanent as *const () as u64);
        methods
            .add(get_meta as usize)
            .write(meta as *const () as u64);
        methods
            .add(score as usize)
            .write(scored as *const () as u64);
        methods
            .add(match_table as usize)
            .write(matches as *const () as u64);
        device.write_bytes(0, BYTES);
        kpi_IOService_ctor(device, class);
        device.cast::<*mut u64>().write(methods);
        kpi_OSMetaClass_instanceConstructed(class);
        if !kpi_IOService_init(device, ptr::null_mut()) {
            return false;
        }
        properties(device, (*state).endpoint);
        if !kpi_IOService_attach(device, resources) || !kpi_IOService_start(device, resources) {
            return false;
        }
        (*state).service.store(device, Ordering::Release);
        kpi_IOService_registerService(device, 0);
        true
    }
}

/// # Safety
/// Run on the serialized startup path with 26B131's validated slot list.
// SAFETY: root_search.cpp checks both table lengths and every index.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_rp1_initialize(slots: &[u32; 6]) {
    if !STATE.load(Ordering::Acquire).is_null() {
        return;
    }
    let Some(endpoint) = controller::acquire() else {
        // SAFETY: The fixed diagnostic has no arguments.
        unsafe {
            log_words(
                c"[pectin:rp1] no active RP1 peripheral window on PCIe2\n",
                &[],
            )
        };
        return;
    };
    // SAFETY: XNU provides aligned, permanent storage or null. The original
    // zero image contains only scalar fields, raw pointers and an atomic null
    // pointer. The endpoint remains available even if service setup fails.
    unsafe {
        let state = kpi_IOMallocData(size_of::<State>()).cast::<State>();
        if state.is_null() {
            return;
        }
        state.write_bytes(0, 1);
        (&raw mut (*state).endpoint).write(endpoint);
        STATE.store(state, Ordering::Release);
        if !publish(state, slots) {
            log_words(c"[pectin:rp1] PCI service unavailable\n", &[]);
        }
    }
}

// SAFETY: Native consumers receive only the immutable enumerated BAR1.
#[unsafe(no_mangle)]
extern "C" fn pectin_rp1_base() -> u64 {
    let state = STATE.load(Ordering::Acquire);
    if state.is_null() {
        return 0;
    }
    // SAFETY: The state was initialized before publication and never freed.
    unsafe { (*state).endpoint.base }
}

// SAFETY: Native consumers receive a borrowed permanent IOService or null.
#[unsafe(no_mangle)]
extern "C" fn pectin_rp1_provider() -> Object {
    let state = STATE.load(Ordering::Acquire);
    if state.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: The service slot starts null in the permanent state. Only
    // publish stores a pointer, after attach and start have both succeeded.
    unsafe { (*state).service.load(Ordering::Acquire) }
}
