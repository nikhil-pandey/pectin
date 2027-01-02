//! Common startup sequence of the RTC and NVRAM controllers at d5565395.
//! Both install 512-byte IOService instances with boot-lifetime methods.
#![allow(
    unsafe_code,
    reason = "constructing XNU services with a boot-owned vtable"
)]

use crate::class::{self, Definition, MetaClass};
use crate::{clone_vtable, with_module};
use core::ffi::{CStr, c_char, c_void};
use core::ptr;

type Object = *mut c_void;
const OBJECT_BYTES: usize = 512;

// SAFETY: 26B131 declarations from kernel/runtime/darwin_abi.hpp. The
// kernel linker verifies each consuming archive's exact XNU import set.
unsafe extern "C" {
    static kpi_vtable_OSMetaClass: u64;
    fn kpi_IOMallocData(bytes: usize) -> Object;
    fn kpi_IOFreeData(address: Object, bytes: usize);
    fn kpi_OSMetaClass_ctor(meta: Object, name: *const c_char, parent: *const c_void, size: u32);
    fn kpi_OSMetaClass_instanceConstructed(meta: *const c_void);
    fn kpi_IOService_init(service: Object, properties: Object) -> bool;
    fn kpi_IOService_attach(service: Object, provider: Object) -> bool;
}

unsafe extern "C" fn no_destroy(_: Object) {}

unsafe extern "C" fn no_factory(_: *const c_void) -> Object {
    ptr::null_mut()
}

pub struct Service {
    pub name: &'static CStr,
    pub class: *mut MetaClass,
    pub parent: *const c_void,
    pub table: *const u64,
    pub count: u32,
    pub destructors: [u32; 2],
    pub construct: unsafe extern "C" fn(Object, *const c_void),
}

impl Service {
    /// Construct an unpublished controller. Release the raw instance on an
    /// init or attach failure. Registration storage lives for the boot.
    ///
    /// # Safety
    /// Call once on the serialized startup path with exclusive permanent
    /// class storage, a live provider and the matching 512-byte constructor.
    /// Supply the complete release table including its prefix and verify all
    /// indices and method signatures, including the class getter.
    pub unsafe fn attach(self, provider: Object, methods: &[(u32, *const ())]) -> Object {
        // SAFETY: The caller lends fresh storage and the complete matching
        // XNU table. Register under the kernel's existing load lock.
        let ok = unsafe {
            with_module(c"com.apple.driver.FairPlayIOKit", || {
                class::initialize(
                    self.class,
                    ptr::addr_of!(kpi_vtable_OSMetaClass),
                    Definition {
                        name: self.name.as_ptr(),
                        parent: self.parent,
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
        // SAFETY: The indices belong to the release table, and the caller
        // verified the constructor and method ABIs. Install the private
        // address point after construction and before any virtual call.
        unsafe {
            let table = clone_vtable(self.table, self.count, |bytes| kpi_IOMallocData(bytes));
            if table.is_null() {
                return ptr::null_mut();
            }
            for index in self.destructors {
                table
                    .add(index as usize)
                    .write(no_destroy as *const () as u64);
            }
            for &(index, method) in methods {
                table.add(index as usize).write(method as u64);
            }
            let instance = kpi_IOMallocData(OBJECT_BYTES);
            if instance.is_null() {
                return instance;
            }
            instance.write_bytes(0, OBJECT_BYTES);
            let meta = self.class.cast();
            (self.construct)(instance, meta);
            instance.cast::<*mut u64>().write(table);
            kpi_OSMetaClass_instanceConstructed(meta);
            if kpi_IOService_init(instance, ptr::null_mut())
                && kpi_IOService_attach(instance, provider)
            {
                return instance;
            }
            kpi_IOFreeData(instance, OBJECT_BYTES);
            ptr::null_mut()
        }
    }
}
