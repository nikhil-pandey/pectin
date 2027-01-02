//! The BLTH service, 26B131 registration and UARTA interrupt wiring.
//! From drivers/bluetooth/bluetooth_cyw43455.cpp at 7b7c7614.
use super::uart::{Object, Service};
use super::{boot, port};
use crate::ring::{RX, TX};
use core::ffi::{c_char, c_void};
use core::mem::MaybeUninit;
use core::ptr;
use pectin_kernel_iokit::class::{self, Definition, MetaClass};
use pectin_kernel_iokit::{Mapping, clone_vtable, with_module};
use pectin_platform_mailbox_channel::{Channel, Mailbox, Reply, property, readings};

const INTID: u32 = 308; // BCM2712 UARTA, GIC SPI 276
type Handler = unsafe extern "C" fn(Object, Object, Object, i32);
type Thread = unsafe extern "C" fn(Object);

// SAFETY: These names and signatures match the kernel's 26B131 bindings.
unsafe extern "C" {
    static kpi_vtable_OSMetaClass: u64;
    static kpi_vtable_IORS232SerialStreamSync: u64;
    static kpi_gMetaClass_IORS232SerialStreamSync: u8;
    fn kpi_OSMetaClass_ctor(meta: Object, name: *const c_char, parent: *const c_void, size: u32);
    fn kpi_OSMetaClass_instanceConstructed(meta: *const c_void);
    fn kpi_IORS232SerialStreamSync_ctor(instance: Object, meta: *const c_void);
    fn kpi_IORegistryEntry_setName(entry: Object, name: *const c_char, plane: Object);
    fn kpi_IORegistryEntry_setPropStr(
        entry: Object,
        key: *const c_char,
        value: *const c_char,
    ) -> bool;
    fn kpi_IOService_init(service: Object, properties: Object) -> bool;
    fn kpi_IOService_getResourceService() -> Object;
    fn kpi_IOService_attach(service: Object, provider: Object) -> bool;
    fn kpi_IOService_registerService(service: Object, options: u32);
    fn kpi_IOService_registerInterrupt(
        service: Object,
        source: i32,
        target: Object,
        handler: Handler,
        context: Object,
    ) -> i32;
    fn kpi_IOService_enableInterrupt(service: Object, source: i32) -> i32;
    fn kpi_IOService_unregisterInterrupt(service: Object, source: i32) -> i32;
    fn kpi_IOLockAlloc() -> Object;
    fn kpi_IOSimpleLockAlloc() -> Object;
    fn kpi_IOMallocData(bytes: usize) -> Object;
    fn kpi_IOCreateThread(function: Thread, context: Object) -> Object;
    fn kpi_thread_wakeup_prim(event: Object, one: bool, result: i32) -> i32;
}

static mut CLASS: MetaClass = MetaClass::EMPTY;
static mut INSTANCE: Object = ptr::null_mut();
static mut BOARD: MaybeUninit<Board> = MaybeUninit::uninit();

struct Board {
    channel: &'static Channel,
    revision: extern "C" fn() -> u32,
    ethernet: unsafe extern "C" fn(*mut u8) -> bool,
}

impl Board {
    fn exchange(&self, words: &mut [u32]) -> bool {
        matches!(self.channel.exchange(words), Reply::Received)
    }

    fn address(&self) -> ([u8; 6], bool) {
        let mut mac = [0x02, 0x27, 0x12, 0x43, 0x45, 0x55];
        if self.channel.ready()
            && let (_, Some(address)) = property::board_mac(|w| self.exchange(w))
        {
            // Even an answered all-zero MAC replaces the original bytes
            // before the Ethernet lookup, just as in get_board_mac.
            mac = address;
            if mac != [0; 6] {
                return (mac, true);
            }
        }
        // SAFETY: The Ethernet driver synchronously writes six octets on success.
        let found = unsafe { (self.ethernet)(mac.as_mut_ptr()) };
        (mac, found)
    }
}

unsafe extern "C" fn allocate(_: *const c_void) -> Object {
    // SAFETY: Registration publishes this singleton once during BSD startup.
    unsafe { INSTANCE }
}

unsafe extern "C" fn get_meta(_: Object) -> *const c_void {
    ptr::addr_of!(CLASS).cast()
}

unsafe extern "C" fn free(_: Object) {}

unsafe fn install(service: *mut Service, slots: &[u32; 16]) -> bool {
    let [
        count,
        meta,
        release_object,
        attach,
        acquire,
        release,
        set,
        get,
        watch,
        next,
        execute,
        request,
        enqueue_event,
        dequeue_event,
        enqueue,
        dequeue,
    ] = *slots;
    let definition = Definition {
        name: c"PectinPi5BluetoothUART".as_ptr(),
        parent: ptr::addr_of!(kpi_gMetaClass_IORS232SerialStreamSync).cast(),
        bytes: size_of::<Service>() as u32,
        factory: allocate as *const () as u64,
    };
    // SAFETY: The loader owns this single-threaded registration. The class
    // and factory outlive the service. Scope only class initialization to
    // the module so XNU resolves the name before we clone the service table.
    unsafe {
        let registered = with_module(c"com.apple.driver.FairPlayIOKit", || {
            class::initialize(
                ptr::addr_of_mut!(CLASS),
                ptr::addr_of!(kpi_vtable_OSMetaClass),
                definition,
                |size| kpi_IOMallocData(size),
                |meta, name, parent, bytes| kpi_OSMetaClass_ctor(meta, name, parent, bytes),
            )
        });
        if !registered {
            log!(c"[pectin:bluetooth] Failed to initialize OSMetaClass\n");
            return false;
        }
        let table = clone_vtable(
            ptr::addr_of!(kpi_vtable_IORS232SerialStreamSync),
            count,
            |size| kpi_IOMallocData(size),
        );
        if table.is_null() {
            log!(c"[pectin:bluetooth] Failed to clone IORS232SerialStreamSync vtable\n");
            return false;
        }
        // root_search.cpp supplies checked address-point indices from the
        // generated release table, in this order. Each method has XNU's ABI.
        for (slot, method) in [
            (meta, get_meta as *const ()),
            (release_object, free as *const ()),
            (attach, kpi_IOService_attach as *const ()),
            (acquire, port::acquire as *const ()),
            (release, port::release as *const ()),
            (set, port::set_state as *const ()),
            (get, port::get_state as *const ()),
            (watch, port::watch as *const ()),
            (next, port::next as *const ()),
            (execute, port::execute as *const ()),
            (request, port::request as *const ()),
            (enqueue_event, port::enqueue_event as *const ()),
            (dequeue_event, port::dequeue_event as *const ()),
            (enqueue, port::enqueue as *const ()),
            (dequeue, port::dequeue as *const ()),
        ] {
            table.add(slot as usize).write(method as u64);
        }
        let object = service.cast();
        let class = ptr::addr_of!(CLASS).cast();
        kpi_IORS232SerialStreamSync_ctor(object, class);
        service.cast::<*mut u64>().write(table);
        kpi_OSMetaClass_instanceConstructed(class);
        if !kpi_IOService_init(object, ptr::null_mut()) {
            log!(c"[pectin:bluetooth] IOService::init failed\n");
            return false;
        }
        kpi_IORegistryEntry_setName(object, c"BLTH".as_ptr(), ptr::null_mut());
        kpi_IORegistryEntry_setPropStr(object, c"IOTTYBaseName".as_ptr(), c"BLTH".as_ptr());
        kpi_IORegistryEntry_setPropStr(object, c"IOTTYSuffix".as_ptr(), c"".as_ptr());
        (*service).flags = (*service).session.initialize();
        true
    }
}

#[cfg(target_arch = "aarch64")]
unsafe fn relay() -> bool {
    let mut result = 0x7777_0008u64;
    // SAFETY: The existing EL2 relay takes the INTID and enable word in
    // x1/x2. It returns its status in x0, preserving the other registers.
    unsafe {
        core::arch::asm!("hvc #0", inout("x0") result, in("x1") u64::from(INTID), in("x2") 1u64, options(nostack));
    }
    result == 0
}

#[cfg(not(target_arch = "aarch64"))]
unsafe fn relay() -> bool {
    unreachable!("UARTA interrupt relay requires ARM64")
}

unsafe extern "C" fn interrupt(_: Object, context: Object, _: Object, _: i32) {
    let service = context.cast::<Service>();
    // SAFETY: Setup installs the permanent lock and mapped UART before the
    // interrupt can fire. The IRQ lock serializes this latch with the worker.
    unsafe {
        if service.is_null() || (*service).irq_lock.is_null() {
            return;
        }
        let lock = (*service).irq_lock;
        super::uart::kpi_IOSimpleLockLock(lock);
        (*service).uart.write32(4, 0);
        (*service).pending = true;
        kpi_thread_wakeup_prim(ptr::addr_of_mut!((*service).worker_chan).cast(), false, 0);
        super::uart::kpi_IOSimpleLockUnlock(lock);
    }
}

unsafe fn setup_irq(service: *mut Service) {
    // SAFETY: This thread is the sole installer. The registry lookup owns
    // the nub reference for the boot after a successful IOService cast.
    unsafe {
        (*service).irq_lock = kpi_IOSimpleLockAlloc();
        if (*service).irq_lock.is_null() {
            return;
        }
        let entry = boot::kpi_IOBSDRegistryEntryForDeviceTree(c"/arm-io/uarta".as_ptr());
        if entry.is_null() {
            return;
        }
        let nub = boot::kpi_OSMetaClassBase_metaCast(entry, c"IOService".as_ptr());
        (*service).irq_nub = nub;
        if nub.is_null() {
            boot::kpi_OSObject_release(entry);
            return;
        }
        if kpi_IOService_registerInterrupt(nub, 0, nub, interrupt, service.cast()) != 0 {
            return;
        }
        if kpi_IOService_enableInterrupt(nub, 0) != 0 || !relay() {
            kpi_IOService_unregisterInterrupt(nub, 0);
            return;
        }
        (*service).irq_enabled = true;
        log!(
            c"[pectin:bluetooth] UARTA interrupt enabled (GIC INTID=%u)\n",
            INTID
        );
    }
}

unsafe extern "C" fn bring_up(context: Object) {
    let service = context.cast::<Service>();
    let mut hcd = Mapping::default();
    // SAFETY: IOCreateThread receives a permanent service and the only
    // startup thread owns its register windows until IRQ installation.
    unsafe {
        if !boot::map_hcd(&mut hcd) {
            log!(c"[pectin:bluetooth] HCD handoff missing or invalid\n");
            return;
        }
        let board = ptr::addr_of!(BOARD).read().assume_init();
        let ready = board.channel.ready();
        let revision = (board.revision)();
        // The previous query_telemetry sampled all six properties even
        // though startup uses only the cached board revision.
        readings(|w| board.exchange(w), ready);
        let d0 = pectin_platform_bcm2712::is_d0(revision);
        let kind = if d0 { c"D0" } else { c"C0" };
        log!(
            c"[pectin:bluetooth] Bringing up CYW43455 Bluetooth (BCM2712 %s, board_rev=0x%x)\n",
            kind.as_ptr(),
            revision
        );
        boot::pins(service, d0);
        let mut loaded = false;
        for _ in 0..2 {
            if boot::upload(service, &hcd) {
                let (address, found) = board.address();
                if boot::finish(service, &address, found) {
                    loaded = true;
                    break;
                }
            }
        }
        if !loaded {
            log!(c"[pectin:bluetooth] CYW43455 bringup failed; BLTH serial port not registered\n");
            return;
        }
        log!(c"[pectin:bluetooth] Operational 3,000,000 baud H4 link verified\n");
        (*service).ready = true;
        setup_irq(service);
        let resources = kpi_IOService_getResourceService();
        if resources.is_null() || !kpi_IOService_attach(context, resources) {
            log!(c"[pectin:bluetooth] Failed to attach BLTH to IOResources\n");
            return;
        }
        kpi_IOCreateThread(port::worker, context);
        kpi_IOService_registerService(context, 0);
        log!(
            c"[pectin:bluetooth] Registered IORS232SerialStreamSync 'BLTH' -> /dev/cu.BLTH ready\n"
        );
    }
}

// SAFETY: The one-time discovery path supplies the boot-lifetime channel,
// native board callbacks and the selected release's checked slot sequence.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_bluetooth_register(
    channel: &'static Channel,
    revision: extern "C" fn() -> u32,
    ethernet: unsafe extern "C" fn(*mut u8) -> bool,
    slots: &[u32; 16],
) -> bool {
    // SAFETY: At BSD startup no thread can observe a partially initialized
    // service. The XNU allocations are aligned and kept for this boot.
    unsafe {
        if !INSTANCE.is_null() {
            return true;
        }
        let s = kpi_IOMallocData(size_of::<Service>()).cast::<Service>();
        if s.is_null() {
            return false;
        }
        // Avoid a bulk memset using XNU's reserved x18.
        for i in 0..size_of::<Service>() {
            s.cast::<u8>().add(i).write_volatile(0);
        }
        (*s).lock = kpi_IOLockAlloc();
        (*s).rx = kpi_IOMallocData(RX).cast();
        (*s).tx = kpi_IOMallocData(TX).cast();
        if (*s).lock.is_null() || (*s).rx.is_null() || (*s).tx.is_null() {
            log!(c"[pectin:bluetooth] Failed to allocate lock/ring buffers\n");
            return false;
        }
        // BCM2712 pinctrl, GIO bank 0 and UARTA from bcm2712-rpi-5-b.dtb.
        let map = |start, length| boot::kpi_ml_io_map(start, length);
        if !(*s).pinctrl.map(0x10_7d50_4100, 64, map)
            || !(*s).gpio.map(0x10_7d50_8500, 64, map)
            || !(*s).uart.map(0x10_7d50_c000, 64, map)
        {
            log!(c"[pectin:bluetooth] Failed to map BCM2712 pinctrl/gio/uarta MMIO\n");
            return false;
        }
        if !install(s, slots) {
            return false;
        }
        ptr::addr_of_mut!(BOARD).write(MaybeUninit::new(Board {
            channel,
            revision,
            ethernet,
        }));
        INSTANCE = s.cast();
        kpi_IOCreateThread(bring_up, INSTANCE);
        true
    }
}
