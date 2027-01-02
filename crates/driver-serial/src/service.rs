//! RP1 serial publication from drivers/serial/pl011.cpp at f5c9d2c5.
#![allow(
    unsafe_code,
    reason = "XNU service registration, callbacks and mapped RP1 hardware"
)]

mod callbacks;
mod device;

use crate::pump::Registers;
use core::ffi::{c_char, c_void};
use core::ptr;
use device::{BASE_BYTES, Device};
use pectin_driver_gpio::{Pin, Region, Register, interrupts};
use pectin_kernel_iokit::class::{self, Definition, MetaClass};
use pectin_kernel_iokit::{Mapping, clone_vtable, with_module_handle};
use pectin_platform_rp1 as rp1;

type Object = *mut c_void;

// SAFETY: The driver linker binds the 26B131 declarations from
// kernel/runtime/darwin_abi.hpp and the serial superclass size query.
unsafe extern "C" {
    static kpi_vtable_OSMetaClass: u64;
    static kpi_vtable_IORS232SerialStreamSync: u64;
    static kpi_gMetaClass_IORS232SerialStreamSync: u8;
    fn kpi_OSMetaClass_getClassSize(meta: *const c_void) -> u32;
    fn kpi_OSMetaClass_ctor(meta: Object, name: *const c_char, parent: *const c_void, size: u32);
    fn kpi_OSMetaClass_instanceConstructed(meta: *const c_void);
    fn kpi_IORS232SerialStreamSync_ctor(instance: Object, meta: *const c_void);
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
    fn kpi_IOService_init(service: Object, properties: Object) -> bool;
    fn kpi_IOService_attach(service: Object, provider: Object) -> bool;
    fn kpi_IOService_registerService(service: Object, options: u32);
    fn kpi_IOSimpleLockAlloc() -> Object;
    fn kpi_IOSimpleLockFree(lock: Object);
    fn kpi_IOMallocData(bytes: usize) -> Object;
    fn kpi_IOFreeData(address: Object, bytes: usize);
    fn kpi_ml_io_map(address: u64, bytes: u64) -> usize;
}

static mut CLASS: MetaClass = MetaClass::EMPTY;

unsafe extern "C" fn meta(_: Object) -> *const c_void {
    (&raw const CLASS).cast()
}

unsafe extern "C" fn no_factory(_: *const c_void) -> Object {
    ptr::null_mut()
}

// A published UART is permanently attached.
unsafe extern "C" fn free(_: Object) {}

unsafe fn methods(slots: &[u32; 16]) -> *mut u64 {
    let [
        count,
        get_meta,
        free_port,
        attach,
        acquire,
        release,
        set,
        get,
        watch,
        next,
        execute,
        request,
        enqueue,
        dequeue,
        send,
        read,
    ] = *slots;
    let definition = Definition {
        name: c"PectinRP1Serial".as_ptr(),
        parent: (&raw const kpi_gMetaClass_IORS232SerialStreamSync).cast(),
        bytes: size_of::<Device>() as u32,
        factory: no_factory as *const () as u64,
    };
    // SAFETY: One startup thread initializes the permanent class. As in
    // publishSerial, a null pre-load skips initialization. Post always
    // follows a non-null handle, and only construction decides success.
    let registered = unsafe {
        with_module_handle(c"com.apple.driver.FairPlayIOKit", || {
            class::initialize(
                &raw mut CLASS,
                &raw const kpi_vtable_OSMetaClass,
                definition,
                |size| kpi_IOMallocData(size),
                |meta, name, parent, bytes| kpi_OSMetaClass_ctor(meta, name, parent, bytes),
            )
        })
    };
    if !matches!(registered, Some((true, _))) {
        return ptr::null_mut();
    }

    // SAFETY: kernel-runtime passes the serial superclass's checked length
    // and address-point indices from the release binding table. The clone
    // remains private until all fifteen overrides have been installed.
    unsafe {
        let table = clone_vtable(
            &raw const kpi_vtable_IORS232SerialStreamSync,
            count,
            |size| kpi_IOMallocData(size),
        );
        if !table.is_null() {
            for (slot, method) in [
                (get_meta, meta as *const ()),
                (free_port, free as *const ()),
                (attach, kpi_IOService_attach as *const ()),
                (acquire, callbacks::acquire as *const ()),
                (release, callbacks::release as *const ()),
                (set, callbacks::set as *const ()),
                (get, callbacks::get as *const ()),
                (watch, callbacks::watch as *const ()),
                (next, callbacks::next as *const ()),
                (execute, callbacks::execute as *const ()),
                (request, callbacks::request as *const ()),
                (enqueue, callbacks::enqueue as *const ()),
                (dequeue, callbacks::dequeue as *const ()),
                (send, callbacks::send as *const ()),
                (read, callbacks::read as *const ()),
            ] {
                table.add(slot as usize).write(method as u64);
            }
        }
        table
    }
}

pub struct Header<'a> {
    pub uarts: &'a mut u8,
    pub flow: u8,
    pub nub: Object,
    pub enabled: &'a mut u32,
    pub clocks: &'a Mapping,
    pub control: &'a Mapping,
    pub pads: &'a Mapping,
    pub rio: &'a Mapping,
}

struct Pins<'a> {
    control: &'a Mapping,
    pads: &'a Mapping,
    rio: &'a Mapping,
}

impl Pins<'_> {
    fn address(&self, register: Register) -> (&Mapping, usize) {
        let (region, offset) = register.address();
        let mapping = match region {
            Region::Control => self.control,
            Region::Pads => self.pads,
            Region::Rio => self.rio,
        };
        (mapping, offset as usize)
    }

    fn mux(&mut self, pin: u32, function: u32, pull_up: bool) {
        if let Some(pin) = Pin::new(pin) {
            pin.mux(self, function, u32::from(pull_up), None, false);
        }
    }
}

impl pectin_driver_gpio::Registers for Pins<'_> {
    fn read(&self, register: Register) -> u32 {
        let (bank, offset) = self.address(register);
        // SAFETY: driver-gpio forms only aligned words in Bank 0's windows.
        unsafe { bank.read32(offset) }
    }

    fn write(&mut self, register: Register, value: u32) {
        let (bank, offset) = self.address(register);
        // SAFETY: These are aligned device registers outside Rust memory.
        // Header GPIO interrupts can already be enabled during pin setup.
        unsafe { bank.write_shared_device32(offset, value) }
    }
}

impl Header<'_> {
    /// # Safety
    /// Call once on the header startup thread after RP1 and MSI setup.
    /// Lend the enabled mask and UART selection exclusively, the live nub
    /// and mapped clocks (0x100), control (0x4000), pads (0x80) and RIO
    /// (0x4000) windows. Supply the checked serial superclass slot table.
    pub unsafe fn publish(&mut self, slots: &[u32; 16]) {
        let requested = core::mem::take(self.uarts);
        // SAFETY: The size query uses the release superclass even when
        // no port is requested. Clock tests use the prepared mapping.
        let methods = unsafe {
            let size = kpi_OSMetaClass_getClassSize(
                (&raw const kpi_gMetaClass_IORS232SerialStreamSync).cast(),
            );
            if requested == 0
                || size == 0
                || size as usize > BASE_BYTES
                || self.clocks.read32(0x54) & 0xbe0 != 0x840
                || self.clocks.read32(0x58) != 1
            {
                return;
            }
            methods(slots)
        };
        if methods.is_null() {
            return;
        }
        for index in 0..5 {
            let bit = 1 << index;
            // SAFETY: These five UART indices have fixed windows in BAR1.
            // Each receives the same private boot-lifetime method table.
            if requested & bit != 0 && unsafe { self.publish_port(index, methods) } {
                *self.uarts |= bit;
            }
        }
    }

    unsafe fn publish_port(&mut self, index: u32, methods: *mut u64) -> bool {
        let offset = 0x30000 + 0x4000 * u64::from(index);
        let wired = self.flow & (1 << index) != 0;
        let mask = rp1::uart_pins(index as usize, wired);
        let vector = index + 1;
        // SAFETY: XNU provides disjoint aligned storage until freed. All
        // fields accept zero initialization, including the inactive flags.
        let device = unsafe { allocate(offset) };
        if device.is_null() {
            return false;
        }
        let object = device.cast();
        let class = (&raw const CLASS).cast();
        // SAFETY: The checked superclass fits in the prefix. Construction
        // installs its own vptr before we replace it. Preserve the original
        // permanent ownership on every path after construction begins.
        unsafe {
            (*device).flow.wired = wired;
            (*device).vector = vector;
            kpi_IORS232SerialStreamSync_ctor(object, class);
            object.cast::<*mut u64>().write(methods);
            kpi_OSMetaClass_instanceConstructed(class);
            if !kpi_IOService_init(object, ptr::null_mut()) {
                return false;
            }
            properties(object, index, offset, mask);
            if !interrupts::route(self.nub, self.enabled, vector, device::interrupt, object) {
                return false;
            }
            device::initial_stop(device);
        }

        let mut pins = Pins {
            control: self.control,
            pads: self.pads,
            rio: self.rio,
        };
        let pin = mask.trailing_zeros();
        let alt = if index == 0 { 4 } else { 2 };
        pins.mux(pin, alt, false);
        pins.mux(pin + 1, alt, true);
        if wired {
            pins.mux(pin + 2, alt, true);
            pins.mux(pin + 3, alt, false);
        }
        // SAFETY: RP1 retains its provider. Publish only after successful
        // attach. No Rust borrow of the serial device spans either call.
        unsafe {
            if !kpi_IOService_attach(object, rp1::provider()) {
                return false;
            }
            kpi_IOService_registerService(object, 0);
        }
        true
    }
}

unsafe fn allocate(offset: u64) -> *mut Device {
    // SAFETY: XNU returns null or a fresh naturally aligned allocation.
    // Use volatile words to avoid a compiler memset clobbering x18.
    unsafe {
        let device = kpi_IOMallocData(size_of::<Device>()).cast::<Device>();
        if device.is_null() {
            return device;
        }
        for word in 0..size_of::<Device>() / size_of::<u64>() {
            device.cast::<u64>().add(word).write_volatile(0);
        }
        let lock = kpi_IOSimpleLockAlloc();
        (*device).lock = lock;
        let io = &mut (*device).io;
        if lock.is_null()
            || !io
                .0
                .map(rp1::base().wrapping_add(offset), 0x100, |start, bytes| {
                    kpi_ml_io_map(start, bytes)
                })
            || io.read(0x18) & 8 != 0
            || io.read(0x38) != 0
            || io.read(0x48) != 0
        {
            if !lock.is_null() {
                kpi_IOSimpleLockFree(lock);
            }
            kpi_IOFreeData(device.cast(), size_of::<Device>());
            return ptr::null_mut();
        }
        device
    }
}

unsafe fn properties(object: Object, index: u32, offset: u64, mask: u32) {
    let mut name = *b"uart0\0";
    name[4] += index as u8;
    let name = name.as_ptr().cast::<c_char>();
    // SAFETY: XNU consumes these NUL-terminated strings synchronously.
    // Every UART number is one digit. Both numeric properties are 32 bits.
    unsafe {
        kpi_IORegistryEntry_setName(object, name, ptr::null());
        kpi_IORegistryEntry_setPropStr(object, c"IOTTYBaseName".as_ptr(), c"uart".as_ptr());
        kpi_IORegistryEntry_setPropStr(object, c"IOTTYSuffix".as_ptr(), name.add(4));
        kpi_IORegistryEntry_setPropStr(object, c"compatible".as_ptr(), c"arm,pl011-axi".as_ptr());
        kpi_IORegistryEntry_setPropU64(object, c"RP1RegisterOffset".as_ptr(), offset, 32);
        kpi_IORegistryEntry_setPropU64(object, c"GPIOPinMask".as_ptr(), u64::from(mask), 32);
    }
}

#[cfg(feature = "native")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without accessing memory and
    // trap again if resumed. The driver build rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
