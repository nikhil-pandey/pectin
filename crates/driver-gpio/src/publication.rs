//! IOService and firmware target publication from drivers/gpio/header.cpp at 7c25e93f.
#![allow(
    unsafe_code,
    reason = "XNU class construction, dispatch slots and boot-owned services"
)]

use crate::client;
use crate::controller::{self, BOARD, Controller, Object, Service};
use crate::pins::PIN_COUNT;
use crate::requests;
use core::ffi::{CStr, c_char, c_void};
use core::ptr;
use core::sync::atomic::Ordering;
use pectin_kernel_iokit::class::{self, Definition, MetaClass};
use pectin_kernel_iokit::{clone_vtable, with_required_module};
use pectin_platform_rp1 as rp1;

const CLIENT: &CStr = c"PectinRP1IOClient";
const PERIPHERAL: &CStr = c"PectinRP1Peripheral";

// SAFETY: The 26B131 release symbols match kernel/runtime/darwin_abi.hpp
// and the superclass size query and detach declarations in header.cpp.
unsafe extern "C" {
    static kpi_vtable_OSMetaClass: u64;
    static kpi_vtable_IOService: u64;
    static kpi_vtable_IOUserClient: u64;
    static kpi_gMetaClass_IOService: u8;
    static kpi_gMetaClass_IOUserClient: u8;
    fn kpi_IOMallocData(bytes: usize) -> Object;
    fn kpi_OSMetaClass_getClassSize(class: *const c_void) -> u32;
    fn kpi_OSMetaClass_ctor(meta: Object, name: *const c_char, parent: *const c_void, size: u32);
    fn kpi_OSMetaClass_instanceConstructed(class: *const c_void);
    fn kpi_IOService_ctor(instance: Object, class: *const c_void);
    fn kpi_IOService_init(instance: Object, properties: Object) -> bool;
    fn kpi_IORegistryEntry_setName(entry: Object, name: *const c_char, plane: *const c_void);
    fn kpi_IORegistryEntry_setPropStr(
        entry: Object,
        key: *const c_char,
        value: *const c_char,
    ) -> bool;
    fn kpi_IORegistryEntry_setPropU64(
        entry: Object,
        key: *const c_char,
        value: u64,
        bits: u32,
    ) -> bool;
    fn kpi_IORegistryEntry_setPropBool(entry: Object, key: *const c_char, value: bool) -> bool;
    fn kpi_IOService_attach(instance: Object, parent: Object) -> bool;
    fn kpi_IOService_detach(instance: Object, parent: Object);
    fn kpi_IOService_start(instance: Object, parent: Object) -> bool;
    fn kpi_IOService_registerService(instance: Object, options: u32);
}

unsafe extern "C" fn no_factory(_: *const c_void) -> Object {
    ptr::null_mut()
}

unsafe extern "C" fn meta(instance: Object) -> *const c_void {
    // SAFETY: The controller installs the node before constructing its
    // IOService. The three classes are retained even if setup later fails.
    let board = unsafe { controller::board() };
    let service = if instance == board.gpio.node() {
        &board.gpio
    } else if instance == board.i2c.node() {
        &board.i2c
    } else {
        &board.spi
    };
    service.class.get().cast()
}

unsafe extern "C" fn client_meta(_: Object) -> *const c_void {
    // SAFETY: Only a constructed IOUserClient receives this method.
    unsafe { controller::board().client_class.get().cast() }
}

unsafe extern "C" fn peripheral_meta(_: Object) -> *const c_void {
    // SAFETY: Every peripheral shares this permanent class.
    unsafe { controller::board().peripheral_class.get().cast() }
}

unsafe fn register(
    target: *mut MetaClass,
    name: &'static CStr,
    parent: *const c_void,
    bytes: u32,
    table: *const u64,
    count: u32,
    overrides: &[(u32, *const ())],
) -> Option<*mut u64> {
    let definition = Definition {
        name: name.as_ptr(),
        parent,
        bytes,
        factory: no_factory as *const () as u64,
    };
    // SAFETY: The startup thread owns the unpublished class and checks
    // the superclass size. Both construction and post-load must succeed.
    let ready = unsafe {
        with_required_module(c"com.apple.driver.FairPlayIOKit", || {
            class::initialize(
                target,
                &raw const kpi_vtable_OSMetaClass,
                definition,
                |size| kpi_IOMallocData(size),
                |class, name, parent, size| kpi_OSMetaClass_ctor(class, name, parent, size),
            )
        })
    };
    if !ready {
        return None;
    }
    // SAFETY: Startup supplied the checked count and address-point slots
    // for this exact superclass. All replacements use their XNU signatures.
    unsafe {
        let methods = clone_vtable(table, count, |size| kpi_IOMallocData(size));
        if methods.is_null() {
            return None;
        }
        for &(slot, method) in overrides {
            methods.add(slot as usize).write(method as u64);
        }
        Some(methods)
    }
}

unsafe fn clients(board: *mut Controller, slots: &[u32; 6]) -> bool {
    let [count, d0, d1, get_meta, close, invoke] = *slots;
    let parent = (&raw const kpi_gMetaClass_IOUserClient).cast();
    // SAFETY: Client setup precedes all public services. Keep the full
    // superclass plus an extra 16 bytes for the trailing connection.
    unsafe {
        let base = kpi_OSMetaClass_getClassSize(parent);
        if base == 0 || base > 8192 {
            return false;
        }
        (*board).client_bytes = base + 16;
        (*board).destructor = d1;
        let Some(methods) = register(
            (*board).client_class.get(),
            CLIENT,
            parent,
            base + 16,
            &raw const kpi_vtable_IOUserClient,
            count,
            &[
                (d0, client::destroy as *const ()),
                (get_meta, client_meta as *const ()),
                (close, client::close as *const ()),
                (invoke, client::invoke as *const ()),
            ],
        ) else {
            return false;
        };
        (*board).client_methods = methods;
    }
    true
}

unsafe fn construct(object: Object, bytes: u32, class: *mut MetaClass, methods: *mut u64) -> bool {
    // SAFETY: The fresh allocation has the exact checked superclass size.
    // Override the address point after construction and before init.
    unsafe {
        object.write_bytes(0, bytes as usize);
        kpi_IOService_ctor(object, class.cast());
        object.cast::<*mut u64>().write(methods);
        kpi_OSMetaClass_instanceConstructed(class.cast());
        kpi_IOService_init(object, ptr::null_mut())
    }
}

unsafe fn attach(instance: Object, parent: Object) -> bool {
    // SAFETY: The initialized instance and retained provider stay live.
    // As in the native service, detach only after a failed start.
    unsafe {
        if !kpi_IOService_attach(instance, parent) {
            return false;
        }
        if !kpi_IOService_start(instance, parent) {
            kpi_IOService_detach(instance, parent);
            return false;
        }
        true
    }
}

unsafe fn create(
    service: &Service,
    slots: &[u32; 4],
    class: &'static CStr,
    name: &CStr,
    compatible: &CStr,
    offset: u64,
    pins: u32,
) -> Option<Object> {
    let [count, get_meta, open, basic] = *slots;
    let parent = rp1::provider();
    let base = (&raw const kpi_gMetaClass_IOService).cast();
    // SAFETY: Only startup writes this service's node and class. Store
    // the node before invoking any constructor or virtual method. On
    // failure clear the slot but retain the original boot allocation.
    unsafe {
        let bytes = kpi_OSMetaClass_getClassSize(base);
        if parent.is_null() || bytes == 0 || bytes > 8192 {
            return None;
        }
        let methods = register(
            service.class.get(),
            class,
            base,
            bytes,
            &raw const kpi_vtable_IOService,
            count,
            &[
                (get_meta, meta as *const ()),
                (open, client::open as *const ()),
                (basic, client::basic as *const ()),
            ],
        )?;
        let object = kpi_IOMallocData(bytes as usize);
        service.node.store(object, Ordering::Release);
        if object.is_null() {
            return None;
        }
        if !construct(object, bytes, service.class.get(), methods) {
            service.node.store(ptr::null_mut(), Ordering::Release);
            return None;
        }
        kpi_IORegistryEntry_setName(object, name.as_ptr(), ptr::null());
        kpi_IORegistryEntry_setPropStr(object, c"IOClass".as_ptr(), class.as_ptr());
        kpi_IORegistryEntry_setPropStr(object, c"IOUserClientClass".as_ptr(), CLIENT.as_ptr());
        kpi_IORegistryEntry_setPropStr(object, c"compatible".as_ptr(), compatible.as_ptr());
        kpi_IORegistryEntry_setPropU64(object, c"RP1RegisterOffset".as_ptr(), offset, 32);
        kpi_IORegistryEntry_setPropU64(object, c"GPIOPinMask".as_ptr(), u64::from(pins), 32);
        if !attach(object, parent) {
            service.node.store(ptr::null_mut(), Ordering::Release);
            return None;
        }
        Some(object)
    }
}

unsafe fn controllers(board: &Controller, slots: &[u32; 4]) {
    let config = &board.plan.config;
    let mask = requests::inventory(
        requests::SPI,
        config.reserved,
        0,
        board.enabled,
        config.i2c_hz,
        config.spi_hz,
    )
    .spi_mask;
    // SAFETY: The verified IOService table applies to all three controllers.
    // Properties are set only after a successful attach and start. Publish
    // each service independently, preserving GPIO, I²C and then SPI order.
    unsafe {
        if let Some(node) = create(
            &board.gpio,
            slots,
            c"PectinRP1GPIO",
            c"gpio",
            c"raspberrypi,rp1-gpio",
            0xd0000,
            ((1 << PIN_COUNT) - 1) & !config.reserved,
        ) {
            kpi_IORegistryEntry_setPropU64(
                node,
                c"ReservedGPIO".as_ptr(),
                u64::from(config.reserved),
                32,
            );
            kpi_IORegistryEntry_setPropU64(
                node,
                c"ConflictGPIO".as_ptr(),
                u64::from(config.conflict),
                32,
            );
            kpi_IORegistryEntry_setPropBool(
                node,
                c"EdgeInterrupts".as_ptr(),
                board.enabled & 1 != 0,
            );
            kpi_IOService_registerService(node, 0);
        }
        if config.i2c_hz != 0
            && let Some(node) = create(
                &board.i2c,
                slots,
                c"PectinRP1I2C",
                c"i2c1",
                c"snps,designware-i2c",
                0x74000,
                rp1::I2C_PINS,
            )
        {
            kpi_IORegistryEntry_setPropU64(
                node,
                c"ClockFrequency".as_ptr(),
                u64::from(config.i2c_hz),
                32,
            );
            kpi_IOService_registerService(node, 0);
        }
        if mask != 0
            && let Some(node) = create(
                &board.spi,
                slots,
                c"PectinRP1SPI",
                c"spi0",
                c"snps,dw-apb-ssi",
                0x50000,
                rp1::SPI_PINS,
            )
        {
            kpi_IORegistryEntry_setPropU64(node, c"ChipSelectMask".as_ptr(), u64::from(mask), 32);
            kpi_IOService_registerService(node, 0);
        }
    }
}

unsafe fn targets(board: &Controller, slots: &[u32; 4]) {
    if board.plan.targets.is_null() {
        return;
    }
    let base = (&raw const kpi_gMetaClass_IOService).cast();
    // SAFETY: Each target is a firmware declaration retained by bootdev.
    // Its compatible name is terminated. Publish without sending any bus
    // traffic and only under an already published controller.
    unsafe {
        let bytes = kpi_OSMetaClass_getClassSize(base);
        if bytes == 0 || bytes > 8192 {
            return;
        }
        let class = board.peripheral_class.get();
        let Some(methods) = register(
            class,
            PERIPHERAL,
            base,
            bytes,
            &raw const kpi_vtable_IOService,
            slots[0],
            &[(slots[1], peripheral_meta as *const ())],
        ) else {
            return;
        };
        for target in board.targets() {
            let parent = if target.spi {
                board.spi.node()
            } else {
                board.i2c.node()
            };
            if parent.is_null()
                || target.compatible[0] == 0
                || (target.spi
                    && board
                        .plan
                        .config
                        .spi_hz
                        .get(target.address as usize)
                        .copied()
                        .unwrap_or_default()
                        == 0)
            {
                continue;
            }
            let object = kpi_IOMallocData(bytes as usize);
            if object.is_null() {
                return;
            }
            if !construct(object, bytes, class, methods) {
                continue;
            }
            let name = target.compatible.as_ptr().cast();
            kpi_IORegistryEntry_setName(object, name, ptr::null());
            kpi_IORegistryEntry_setPropStr(object, c"IOClass".as_ptr(), PERIPHERAL.as_ptr());
            kpi_IORegistryEntry_setPropStr(object, c"compatible".as_ptr(), name);
            let key = if target.spi {
                c"ChipSelect"
            } else {
                c"I2CAddress"
            };
            kpi_IORegistryEntry_setPropU64(object, key.as_ptr(), u64::from(target.address), 32);
            if target.spi {
                kpi_IORegistryEntry_setPropU64(
                    object,
                    c"MaxClockFrequency".as_ptr(),
                    u64::from(target.hz),
                    32,
                );
                kpi_IORegistryEntry_setPropU64(
                    object,
                    c"SPIMode".as_ptr(),
                    u64::from(target.mode),
                    32,
                );
            }
            if attach(object, parent) {
                kpi_IOService_registerService(object, 0);
            }
        }
    }
}

pub(super) unsafe fn publish(board: *mut Controller, service: &[u32; 4], client: &[u32; 6]) {
    // SAFETY: Startup owns the client fields through setup. Publish the
    // completed state before clients can open. Target class setup remains
    // independent of a failed client or controller registration.
    unsafe {
        let ready = clients(board, client);
        BOARD.store(board, Ordering::Release);
        if ready {
            controllers(&*board, service);
        }
        targets(&*board, service);
    }
}
