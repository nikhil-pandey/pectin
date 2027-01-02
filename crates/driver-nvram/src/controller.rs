//! Boot-lifetime IONVRAMController from drivers/nvram/nvram_controller.cpp
//! at 47c71a1b. Startup alone installs the service, bank and lock. Once XNU
//! can call the methods, the only mutable data is the locked bank contents.
#![allow(
    unsafe_code,
    reason = "XNU service lifetime, virtual methods and locked byte buffers"
)]

use crate::bank::in_bank;
use crate::ffi::*;
use core::ffi::{CStr, c_void};
use core::mem::MaybeUninit;
use core::ptr;
use pectin_kernel_iokit::class::{self, Definition, MetaClass};
use pectin_kernel_iokit::{clone_vtable, log_word, with_module};

const NAME: &CStr = c"PectinNVRAM";
const OBJECT_BYTES: usize = 512;
const STORE_KEY: u32 = u32::from_be_bytes(*b"NVRM");
const BAD_ARGUMENT: i32 = 0xe000_02c2_u32 as i32;
const NO_MEMORY: i32 = 0xe000_02bd_u32 as i32;

static mut CLASS: MetaClass = MetaClass::EMPTY;
static mut SERVICE: Object = ptr::null_mut();
static mut LOCK: Object = ptr::null_mut();
static mut BANK: Bytes = ptr::null_mut();
static mut SIZE: u32 = 0;

// Byte copies preserve the caller's object representation, including any
// padding, without a freestanding dependency on a system memcpy.
unsafe fn copy(source: *const MaybeUninit<u8>, destination: Bytes, count: usize) {
    for i in 0..count {
        // SAFETY: The caller supplies disjoint, live regions of count bytes.
        unsafe { destination.add(i).write(source.add(i).read()) };
    }
}

unsafe fn locked_copy(source: *const MaybeUninit<u8>, destination: Bytes, length: usize) {
    // SAFETY: Every method is called on the published controller. The lock
    // covers the bank, and the other buffer is owned by this caller.
    unsafe {
        kpi_IOLockLock(LOCK);
        copy(source, destination, length);
        kpi_IOLockUnlock(LOCK);
    }
}

unsafe extern "C" fn read(_: Object, offset: u64, buffer: Bytes, length: u64) -> i32 {
    // SAFETY: XNU supplies a writable external buffer for this synchronous
    // call. Check both endpoints before forming the bank pointer.
    unsafe {
        if buffer.is_null() || !in_bank(offset, length, SIZE.into()) {
            return BAD_ARGUMENT;
        }
        locked_copy(BANK.add(offset as usize), buffer, length as usize);
    }
    0
}

unsafe extern "C" fn write(_: Object, offset: u64, buffer: Bytes, length: u64) -> i32 {
    // SAFETY: XNU lends the buffer for reading. Only the validated subrange
    // of the permanent bank can be modified under the controller lock.
    unsafe {
        if buffer.is_null() || !in_bank(offset, length, SIZE.into()) {
            return BAD_ARGUMENT;
        }
        locked_copy(buffer, BANK.add(offset as usize), length as usize);
    }
    0
}

unsafe extern "C" fn sync(_: Object) -> i32 {
    // SAFETY: Keep the snapshot alive through the synchronous journal call.
    // The controller lock protects only the copy, never the storage access.
    unsafe {
        if BANK.is_null() || SIZE == 0 || !pectin_nv_is_persistent() {
            return 0;
        }
        let bytes = SIZE as usize;
        let snapshot = kpi_IOMallocData(bytes);
        if snapshot.is_null() {
            return NO_MEMORY;
        }
        locked_copy(BANK, snapshot.cast(), bytes);
        // The original controller acknowledges sync even on journal errors.
        pectin_nv_ean_write(ptr::null_mut(), STORE_KEY, snapshot, SIZE);
        kpi_IOFreeData(snapshot, bytes);
    }
    0
}

struct Retained(Object);

impl Drop for Retained {
    fn drop(&mut self) {
        if !self.0.is_null() {
            // SAFETY: Each nonnull lookup or copy owns one XNU reference.
            unsafe { kpi_OSObject_release(self.0) };
        }
    }
}

impl Retained {
    fn data(&self, size: u32) -> Option<*const MaybeUninit<u8>> {
        // SAFETY: The retained property is live. Only an OSData instance of
        // the requested nonzero size exposes a byte span for this borrow.
        unsafe {
            if self.0.is_null()
                || kpi_OSMetaClassBase_metaCast(self.0, c"OSData".as_ptr()).is_null()
                || size == 0
                || kpi_OSData_getLength(self.0) != size
            {
                return None;
            }
            Some(kpi_OSData_getBytesNoCopy(self.0))
        }
    }
}

unsafe fn load_bank() -> Result<(), &'static CStr> {
    // SAFETY: Startup has exclusive access. Each copied property outlives
    // its last byte read. The firmware's native u32 may be unaligned.
    unsafe {
        let chosen = Retained(kpi_IOBSDRegistryEntryForDeviceTree(c"/chosen".as_ptr()));
        if chosen.0.is_null() {
            return Err(c"IODeviceTree:/chosen not found");
        }
        let size = {
            let property = Retained(kpi_IORegistryEntry_copyProperty(
                chosen.0,
                c"nvram-bank-size".as_ptr(),
            ));
            property
                .data(4)
                .map_or(0, |p| p.cast::<u32>().read_unaligned())
        };
        let property = Retained(kpi_IORegistryEntry_copyProperty(
            chosen.0,
            c"pectin-nvram-bank".as_ptr(),
        ));
        drop(chosen);
        if property.0.is_null() {
            return Err(c"no /chosen pectin-nvram-bank");
        }
        let data = property
            .data(size)
            .ok_or(c"/chosen pectin-nvram-bank does not match nvram-bank-size")?;
        BANK = kpi_IOMallocData(size as usize).cast();
        if BANK.is_null() {
            return Err(c"out of memory");
        }
        copy(data, BANK, size as usize);
        SIZE = size;
    }
    Ok(())
}

unsafe extern "C" fn no_destroy(_: Object) {}

unsafe extern "C" fn no_factory(_: *const c_void) -> Object {
    ptr::null_mut()
}

unsafe extern "C" fn get_meta(_: *const c_void) -> *const c_void {
    ptr::addr_of!(CLASS).cast()
}

// The release-selected slot indices come from vma2_kpi_slots.hpp.
struct Slots {
    count: u32,
    d0: u32,
    d1: u32,
    meta: u32,
    sync: u32,
    read: u32,
    write: u32,
}

unsafe fn attach(provider: Object, slots: Slots) -> Object {
    // SAFETY: Use the selected OSMetaClass template and XNU constructor.
    // The class, name, parent and allocation hook all live for this boot.
    let ok = unsafe {
        with_module(c"com.apple.driver.FairPlayIOKit", || {
            class::initialize(
                ptr::addr_of_mut!(CLASS),
                ptr::addr_of!(kpi_vtable_OSMetaClass),
                Definition {
                    name: NAME.as_ptr(),
                    parent: ptr::addr_of!(kpi_gMetaClass_IONVRAMController).cast(),
                    bytes: OBJECT_BYTES as u32,
                    factory: no_factory as *const () as u64,
                },
                |bytes| kpi_IOMallocData(bytes),
                |meta, name, parent, bytes| kpi_OSMetaClass_ctor(meta, name, parent, bytes),
            )
        })
    };
    if !ok {
        return ptr::null_mut();
    }
    // SAFETY: The caller verified that the table spans all supplied slots.
    // Install the address point and object methods before service publication.
    unsafe {
        let methods = clone_vtable(
            ptr::addr_of!(kpi_vtable_IONVRAMController),
            slots.count,
            |bytes| kpi_IOMallocData(bytes),
        );
        if methods.is_null() {
            return ptr::null_mut();
        }
        methods
            .add(slots.d0 as usize)
            .write(no_destroy as *const () as u64);
        methods
            .add(slots.d1 as usize)
            .write(no_destroy as *const () as u64);
        methods
            .add(slots.meta as usize)
            .write(get_meta as *const () as u64);
        methods
            .add(slots.sync as usize)
            .write(sync as *const () as u64);
        methods
            .add(slots.read as usize)
            .write(read as *const () as u64);
        methods
            .add(slots.write as usize)
            .write(write as *const () as u64);
        let instance = kpi_IOMallocData(OBJECT_BYTES);
        if instance.is_null() {
            return instance;
        }
        instance.write_bytes(0, OBJECT_BYTES);
        let meta = ptr::addr_of!(CLASS).cast();
        kpi_IONVRAMController_ctor(instance, meta);
        instance.cast::<*mut u64>().write(methods);
        kpi_OSMetaClass_instanceConstructed(meta);
        if kpi_IOService_init(instance, ptr::null_mut()) && kpi_IOService_attach(instance, provider)
        {
            return instance;
        }
        kpi_IOFreeData(instance, OBJECT_BYTES);
        ptr::null_mut()
    }
}

/// # Safety
/// Call on the serialized board discovery path, supplying the selected
/// IONVRAMController table length and its six verified method slots.
// SAFETY: root_search.cpp uses the generated release-specific constants.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvram_register(
    count: u32,
    d0: u32,
    d1: u32,
    meta: u32,
    sync: u32,
    read: u32,
    write: u32,
) -> bool {
    // SAFETY: Initialization precedes any bank access. All successful
    // allocations are boot-lifetime. Log arguments match their format words.
    unsafe {
        if !SERVICE.is_null() {
            return true;
        }
        if let Err(why) = load_bank() {
            log_word(c"[pectin:nvram] no controller: %s\n", why.as_ptr() as u64);
            return false;
        }
        let resources = kpi_IOService_getResourceService();
        if resources.is_null() {
            return false;
        }
        LOCK = kpi_IOLockAlloc();
        if LOCK.is_null() {
            return false;
        }
        let instance = attach(
            resources,
            Slots {
                count,
                d0,
                d1,
                meta,
                sync,
                read,
                write,
            },
        );
        if instance.is_null() {
            kpi_IOLog(c"[pectin:nvram] no controller: could not create it\n".as_ptr());
            return false;
        }
        kpi_IORegistryEntry_setName(instance, NAME.as_ptr(), ptr::null_mut());
        kpi_IORegistryEntry_setPropStr(instance, c"IOClass".as_ptr(), NAME.as_ptr());
        kpi_IOService_start(instance, resources);
        SERVICE = instance;
        kpi_IONVRAMController_registerService(instance, 0);
        log_word(
            c"[pectin:nvram] controller registered, %u byte bank in memory\n",
            SIZE.into(),
        );
        true
    }
}
