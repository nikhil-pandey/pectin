//! Early en0 publication for IOTimeSyncClockManager, from
//! drivers/ethernet/registry.cpp at f64185cc.
#![allow(
    unsafe_code,
    reason = "permanent XNU classes, registry objects and method tables"
)]

mod kpi;

use core::ffi::{CStr, c_char, c_void};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use pectin_kernel_iokit::class::{self, Definition, MetaClass};
use pectin_kernel_iokit::{clone_vtable, log_words, with_module};

use kpi::*;

const CONTROLLER_BYTES: usize = 0x180;
const INTERFACE_BYTES: usize = 0x200;
const CONTROLLER_NAME: &CStr = c"PectinRP1Ethernet";
const INTERFACE_NAME: &CStr = c"PectinRP1EthernetInterface";
const PREFIX: &CStr = c"en";
const PRIMARY: bool = true;
const GIGABIT: u64 = 1_000_000_000;

static mut CONTROLLER_CLASS: MetaClass = MetaClass::EMPTY;
static mut INTERFACE_CLASS: MetaClass = MetaClass::EMPTY;
static CONTROLLER: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static INTERFACE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static REGISTERED: AtomicBool = AtomicBool::new(false);

extern "C" fn no_factory(_: *const c_void) -> Object {
    ptr::null_mut()
}

extern "C" fn permanent(_: Object) {}

extern "C" fn controller_class(_: *const c_void) -> *const c_void {
    (&raw const CONTROLLER_CLASS).cast()
}

extern "C" fn interface_class(_: *const c_void) -> *const c_void {
    (&raw const INTERFACE_CLASS).cast()
}

extern "C" fn primary(_: *const c_void) -> bool {
    PRIMARY
}

extern "C" fn registered(_: *const c_void) -> bool {
    true
}

extern "C" fn controller(_: *const c_void) -> Object {
    CONTROLLER.load(Ordering::Acquire)
}

extern "C" fn name_prefix(_: *const c_void) -> *const c_char {
    PREFIX.as_ptr()
}

extern "C" fn unit_number(_: *const c_void) -> u32 {
    0
}

unsafe fn define_class(
    target: *mut MetaClass,
    name: &'static CStr,
    parent: *const u64,
    bytes: usize,
) -> bool {
    // SAFETY: The startup thread owns both permanent class records. The
    // native caller checks the metaclass size and factory slot at build time.
    unsafe {
        class::initialize(
            target,
            &raw const kpi_vtable_OSMetaClass,
            Definition {
                name: name.as_ptr(),
                parent: parent.cast(),
                bytes: bytes as u32,
                factory: no_factory as *const () as u64,
            },
            |size| kpi_IOMallocData(size),
            |meta, name, parent, bytes| kpi_OSMetaClass_ctor(meta, name, parent, bytes),
        )
    }
}

#[inline(never)]
unsafe fn set_mac(service: Object, mac: &[u8; 6]) -> bool {
    // SAFETY: OSData copies all six bytes. The registry retains a successful
    // property, so release the temporary object even if the setter failed.
    unsafe {
        let data = kpi_OSData_withBytes(mac.as_ptr().cast(), 6);
        if data.is_null() {
            return false;
        }
        let ok = kpi_IORegistryEntry_setPropObj(service, c"IOMACAddress".as_ptr(), data);
        kpi_OSObject_release(data);
        ok
    }
}

unsafe fn publish_medium(service: Object) {
    // SAFETY: Each successful allocation gives one owned reference.
    // Publish even a partial dictionary if a nested allocation failed.
    unsafe {
        let media = kpi_OSDictionary_withCapacity(1);
        if media.is_null() {
            return;
        }
        let medium = kpi_OSDictionary_withCapacity(1);
        if !medium.is_null() {
            let speed = kpi_OSNumber_withNumber(GIGABIT, 64);
            if !speed.is_null() {
                kpi_OSDictionary_setObject(medium, c"Speed".as_ptr(), speed);
                kpi_OSObject_release(speed);
            }
            kpi_OSDictionary_setObject(media, c"1000baseT".as_ptr(), medium);
            kpi_OSObject_release(medium);
        }
        kpi_IORegistryEntry_setPropObj(service, c"IOMediumDictionary".as_ptr(), media);
        kpi_OSObject_release(media);
    }
}

unsafe fn set_link(service: Object, status: u64, speed: u64) {
    // SAFETY: The controller is initialized and remains live for the boot.
    unsafe {
        kpi_IORegistryEntry_setPropU64(service, c"IOLinkStatus".as_ptr(), status, 32);
        kpi_IORegistryEntry_setPropU64(service, c"IOLinkSpeed".as_ptr(), speed, 64);
    }
}

unsafe fn load_classes(provider: Object) -> bool {
    // SAFETY: Only read the first metaclass word after loading the family.
    // The volatile read observes the newly loaded class. The log argument
    // carries the return code in the low 32 bits of one Darwin stack word.
    unsafe {
        if provider.is_null() {
            log_words(
                c"[pectin:ethernet] TimeSync en0 stub: no RP1 provider\n",
                &[],
            );
            return false;
        }
        let rc = kpi_OSKextLoadKextWithIdentifier(c"com.apple.iokit.IONetworkingFamily".as_ptr());
        if rc != 0 || (&raw const kpi_gMetaClass_IOEthernetInterface).read_volatile() == 0 {
            log_words(
                c"[pectin:ethernet] IONetworkingFamily load rc=0x%x (skipping stub)\n",
                &[rc as u64],
            );
            return false;
        }
        let ok = with_module(c"com.apple.driver.FairPlayIOKit", || {
            define_class(
                &raw mut CONTROLLER_CLASS,
                CONTROLLER_NAME,
                &raw const kpi_gMetaClass_IOService,
                CONTROLLER_BYTES,
            ) && define_class(
                &raw mut INTERFACE_CLASS,
                INTERFACE_NAME,
                &raw const kpi_gMetaClass_IOEthernetInterface,
                INTERFACE_BYTES,
            )
        });
        if !ok {
            log_words(
                c"[pectin:ethernet] TimeSync en0 stub: metaclass init failed\n",
                &[],
            );
            return false;
        }
    }

    true
}

unsafe fn install(table: *mut u64, slot: u32, method: *const ()) {
    // SAFETY: The caller has verified the index and ABI for this private copy.
    unsafe { table.add(slot as usize).write(method as u64) };
}

unsafe fn publish_controller(
    provider: Object,
    ctrl: Object,
    ctrl_table: *mut u64,
    slots: &[u32; 12],
    mac: Option<&[u8; 6]>,
    join_power: unsafe extern "C" fn(Object) -> bool,
    shutdown: unsafe extern "C" fn(Object, u32),
) -> bool {
    let &[_, _, d1, d0, get_class, stop, ..] = slots;
    // SAFETY: The controller and its methods are private until the matching
    // constructor installs the class and we replace its address point. All
    // strings are permanent, and the allocated instance matches the class.
    unsafe {
        ctrl.write_bytes(0, CONTROLLER_BYTES);
        install(ctrl_table, d1, permanent as *const ());
        install(ctrl_table, d0, permanent as *const ());
        install(ctrl_table, get_class, controller_class as *const ());
        install(ctrl_table, stop, shutdown as *const ());
        let meta = (&raw const CONTROLLER_CLASS).cast();
        kpi_IOService_ctor(ctrl, meta);
        ctrl.cast::<*mut u64>().write(ctrl_table);
        kpi_OSMetaClass_instanceConstructed(meta);
        if !kpi_IOService_init(ctrl, ptr::null_mut()) {
            log_words(
                c"[pectin:ethernet] TimeSync en0 stub: controller init failed\n",
                &[],
            );
            return false;
        }
        kpi_IORegistryEntry_setName(ctrl, c"ethernet".as_ptr(), ptr::null());
        kpi_IORegistryEntry_setPropStr(ctrl, c"IOClass".as_ptr(), CONTROLLER_NAME.as_ptr());
        // Only the shared RP1 PCI endpoint owns the model shown by SPPCIReporter.
        kpi_IORegistryEntry_setPropStr(
            ctrl,
            c"CFBundleIdentifier".as_ptr(),
            c"com.raspberrypi.driver.RP1Ethernet".as_ptr(),
        );
        if let Some(mac) = mac
            && !set_mac(ctrl, mac)
        {
            log_words(
                c"[pectin:ethernet] TimeSync en0 stub: failed to set controller MAC\n",
                &[],
            );
        }
        kpi_IORegistryEntry_setPropBool(ctrl, c"IOBuiltin".as_ptr(), true);
        set_link(ctrl, 3, GIGABIT);
        publish_medium(ctrl);
        if !kpi_IOService_attach(ctrl, provider) {
            log_words(
                c"[pectin:ethernet] TimeSync en0 stub: controller attach failed\n",
                &[],
            );
            return false;
        }
        kpi_IOService_start(ctrl, provider);
        if !join_power(ctrl) {
            log_words(
                c"[pectin:ethernet] not in the power plane: DMA keeps running at shutdown\n",
                &[],
            );
        }
        kpi_IOService_registerService(ctrl, 0);
    }

    true
}

unsafe fn publish_interface(
    ctrl: Object,
    eth: Object,
    eth_table: *mut u64,
    slots: &[u32; 12],
    mac: Option<&[u8; 6]>,
    ifnet: unsafe extern "C" fn(*const c_void) -> Object,
) -> bool {
    let &[
        _,
        _,
        d1,
        d0,
        get_class,
        _,
        is_primary,
        is_registered,
        get_controller,
        prefix,
        unit,
        get_ifnet,
    ] = slots;
    // SAFETY: The private interface table uses the verified Ethernet slots.
    // Its constructor precedes the address point replacement and IOService
    // initialization. The controller is already registered as its provider.
    unsafe {
        eth.write_bytes(0, INTERFACE_BYTES);
        install(eth_table, d1, permanent as *const ());
        install(eth_table, d0, permanent as *const ());
        install(eth_table, get_class, interface_class as *const ());
        install(eth_table, is_primary, primary as *const ());
        install(eth_table, is_registered, registered as *const ());
        install(eth_table, get_controller, controller as *const ());
        install(eth_table, prefix, name_prefix as *const ());
        install(eth_table, unit, unit_number as *const ());
        install(eth_table, get_ifnet, ifnet as *const ());
        let meta = (&raw const INTERFACE_CLASS).cast();
        kpi_IOEthernetInterface_ctor(eth, meta);
        eth.cast::<*mut u64>().write(eth_table);
        kpi_OSMetaClass_instanceConstructed(meta);
        if !kpi_IOService_init(eth, ptr::null_mut()) {
            log_words(
                c"[pectin:ethernet] TimeSync en0 stub: interface init failed\n",
                &[],
            );
            return false;
        }
        kpi_IORegistryEntry_setName(eth, c"en0".as_ptr(), ptr::null());
        kpi_IORegistryEntry_setPropStr(eth, c"IOClass".as_ptr(), INTERFACE_NAME.as_ptr());
        kpi_IORegistryEntry_setPropStr(eth, c"BSD Name".as_ptr(), c"en0".as_ptr());
        if !kpi_IORegistryEntry_setPropStr(eth, c"IOInterfaceNamePrefix".as_ptr(), PREFIX.as_ptr())
        {
            log_words(
                c"[pectin:ethernet] TimeSync en0 stub: interface prefix property failed\n",
                &[],
            );
            return false;
        }
        kpi_IORegistryEntry_setPropU64(eth, c"IOInterfaceUnit".as_ptr(), 0, 32);
        kpi_IORegistryEntry_setPropBool(eth, c"IOPrimaryInterface".as_ptr(), PRIMARY);
        kpi_IORegistryEntry_setPropU64(eth, c"IOInterfaceType".as_ptr(), 6, 32);
        kpi_IORegistryEntry_setPropU64(eth, c"IOMaxTransferUnit".as_ptr(), 1500, 32);
        if let Some(mac) = mac
            && !set_mac(eth, mac)
        {
            log_words(
                c"[pectin:ethernet] TimeSync en0 stub: failed to set interface MAC\n",
                &[],
            );
        }
        kpi_IORegistryEntry_setPropBool(eth, c"IOBuiltin".as_ptr(), true);
        if !kpi_IOService_attach(eth, ctrl) {
            log_words(
                c"[pectin:ethernet] TimeSync en0 stub: interface attach failed\n",
                &[],
            );
            return false;
        }
        kpi_IOService_start(eth, ctrl);
        kpi_IOService_registerService(eth, 0);
    }
    true
}

/// # Safety
/// Called once on the startup thread, before the MAC worker starts. Supply
/// a live RP1 provider or null and the verified 26B131 counts and indices.
/// The MAC and power callbacks run synchronously. XNU calls the installed
/// shutdown and ifnet methods directly for the lifetime of the boot.
// SAFETY: eth_rp1_macb.cpp supplies the four matching function pointers
// and checks every index against the corresponding table before linking.
#[cold]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_register(
    provider: Object,
    slots: &[u32; 12],
    get_mac: unsafe extern "C" fn(*mut [u8; 6]) -> bool,
    join_power: unsafe extern "C" fn(Object) -> bool,
    shutdown: unsafe extern "C" fn(Object, u32),
    ifnet: unsafe extern "C" fn(*const c_void) -> Object,
) -> bool {
    if !INTERFACE.load(Ordering::Acquire).is_null() {
        return REGISTERED.load(Ordering::Acquire);
    }
    // SAFETY: The startup thread owns the unpublished class storage.
    if !unsafe { load_classes(provider) } {
        return false;
    }
    let &[services, interfaces, ..] = slots;
    // SAFETY: Both tables have a two-word Itanium prefix and the indicated
    // method counts. Their copies and both instances are boot allocations.
    let (ctrl_table, eth_table, ctrl, eth) = unsafe {
        let service = &raw const kpi_vtable_IOService;
        let ctrl_table = clone_vtable(service, services, |size| kpi_IOMallocData(size));
        let eth_table = clone_vtable(
            &raw const kpi_vtable_IOEthernetInterface,
            interfaces,
            |size| kpi_IOMallocData(size),
        );
        if !eth_table.is_null() {
            // Only IOService::init runs. The networking family's private
            // fields (_ifp, _clientSet, _lock) remain null. Replace every
            // overlapping method with IOService's implementation, starting
            // past its two header words, even if the first clone failed.
            for i in 0..services.min(interfaces) as usize {
                eth_table.add(i).write_volatile(service.add(i + 2).read());
            }
        }
        let ctrl = kpi_IOMallocData(CONTROLLER_BYTES);
        CONTROLLER.store(ctrl, Ordering::Release);
        let eth = kpi_IOMallocData(INTERFACE_BYTES);
        // A non-null interface suppresses retries even after a later failure.
        INTERFACE.store(eth, Ordering::Release);
        if ctrl_table.is_null() || eth_table.is_null() || ctrl.is_null() || eth.is_null() {
            log_words(c"[pectin:ethernet] TimeSync en0 stub: out of memory\n", &[]);
            return false;
        }
        (ctrl_table, eth_table, ctrl, eth)
    };

    let mut mac = [0; 6];
    // SAFETY: The driver copies the available MAC into the six-byte buffer.
    let mac = unsafe { get_mac(&mut mac) }.then_some(&mac);
    // SAFETY: Each object has its own fresh, correctly sized storage and
    // matching table. The controller must publish before its interface.
    unsafe {
        if !publish_controller(provider, ctrl, ctrl_table, slots, mac, join_power, shutdown)
            || !publish_interface(ctrl, eth, eth_table, slots, mac, ifnet)
        {
            return false;
        }
    }
    REGISTERED.store(true, Ordering::Release);
    true
}

/// # Safety
/// The MAC driver lends its initialized hardware address synchronously.
// SAFETY: Both registered services are permanent. The read-only loan ends
// before the native driver may update the address.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_publish_mac(mac: &[u8; 6]) {
    if !REGISTERED.load(Ordering::Acquire) {
        return;
    }
    // SAFETY: Registration published both initialized objects. Attempt
    // both properties before logging the individual 32-bit success flags.
    unsafe {
        let ctrl = set_mac(CONTROLLER.load(Ordering::Acquire), mac);
        let eth = set_mac(INTERFACE.load(Ordering::Acquire), mac);
        if ctrl && eth {
            log_words(
                c"[pectin:ethernet] Published hardware MAC on TimeSync en0 stub\n",
                &[],
            );
        } else {
            log_words(c"[pectin:ethernet] TimeSync en0 stub: failed to update MAC (controller=%u interface=%u)\n", &[ctrl as u64, eth as u64]);
        }
    }
}

// SAFETY: The native startup path passes a bool and a speed in megabits/s.
#[unsafe(no_mangle)]
extern "C" fn pectin_ethernet_publish_link(up: bool, speed_mbps: u32) {
    publish_link(up, crate::gem::baud_rate(up, speed_mbps));
}

pub(super) fn publish_link(up: bool, baud: u64) {
    if !REGISTERED.load(Ordering::Acquire) {
        return;
    }
    let ctrl = CONTROLLER.load(Ordering::Acquire);
    if !ctrl.is_null() {
        let status = if up { 3 } else { 1 };
        // SAFETY: The registered controller lives for the boot.
        unsafe { set_link(ctrl, status, baud) };
    }
}
