//! Permanent PectinNVStoreEAN metaclass and service. Register the class
//! during the early module window so XNU interns its name before walking it.
use super::{Object, log, mode, sys};
use core::ffi::{CStr, c_void};
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use pectin_kernel_iokit::class::{self, Definition, MetaClass};
use pectin_kernel_iokit::clone_vtable;

const NAME: &CStr = c"PectinNVStoreEAN";
const SIZE: u32 = 0x100; // AppleNVMeEAN uses 200 bytes on 26B131.
static mut CLASS: MetaClass = MetaClass::EMPTY;
static mut READY: bool = false;
static mut REGISTERED: bool = false;
static SERVICE: AtomicPtr<c_void> = AtomicPtr::new(ptr::null_mut());
static FAILED: AtomicBool = AtomicBool::new(false);

unsafe extern "C" fn get_meta(_: Object) -> *const c_void {
    (&raw const CLASS).cast()
}

unsafe extern "C" fn no_factory(_: *const c_void) -> Object {
    ptr::null_mut()
}

unsafe extern "C" fn no_destroy(_: Object) {}

pub(super) unsafe fn prepare() -> bool {
    // SAFETY: Only the serialized startup path creates this metaclass.
    // The parent, name, factory and cloned method table live for the boot.
    unsafe {
        if READY {
            return true;
        }
        let definition = Definition {
            name: NAME.as_ptr(),
            parent: (&raw const sys::PARENT).cast(),
            bytes: SIZE,
            factory: no_factory as *const () as u64,
        };
        READY = sys::with_module(c"com.apple.driver.FairPlayIOKit", || {
            class::initialize(
                &raw mut CLASS,
                (&raw const sys::META).cast::<u64>(),
                definition,
                |bytes| sys::allocate(bytes),
                |meta, name, parent, bytes| sys::meta_ctor(meta, name, parent, bytes),
            )
        });
        READY
    }
}

pub(super) fn failed() {
    FAILED.store(true, Ordering::Release);
    publish();
}

pub(super) fn publish() {
    let service = SERVICE.load(Ordering::Acquire);
    if service.is_null() {
        return;
    }
    let name = match mode() {
        1 if FAILED.load(Ordering::Acquire) => c"persistent-readonly",
        1 => c"persistent",
        2 => c"volatile",
        _ => c"pending",
    };
    // SAFETY: A non-null service is initialized and permanently retained.
    unsafe {
        sys::set_string(service, c"PectinNVMode".as_ptr(), name.as_ptr());
    }
}

pub(super) unsafe fn register(slots: &[u32; 5]) -> bool {
    let [count, d1, d0, free, meta] = *slots;
    // SAFETY: Startup supplies the five checked IOService method values,
    // including the table length. The original class stays alive and only
    // this thread touches the new object until the release publication.
    unsafe {
        if REGISTERED {
            return true;
        }
        if !READY {
            log(
                c"[pectin:nv] ERROR: PectinNVStoreEAN metaclass was not registered at init\n",
                &[],
            );
            return false;
        }
        let table = clone_vtable((&raw const sys::SERVICE).cast::<u64>(), count, |len| {
            sys::allocate(len)
        });
        let object = sys::allocate(SIZE as usize);
        let resources = sys::resources();
        if table.is_null() || object.is_null() || resources.is_null() {
            return false;
        }
        for index in [d1, d0, free] {
            table
                .add(index as usize)
                .write(no_destroy as *const () as u64);
        }
        table.add(meta as usize).write(get_meta as *const () as u64);
        super::io::zero(object.cast(), SIZE as usize);
        let class = (&raw const CLASS).cast::<c_void>();
        sys::service_ctor(object, class);
        object.cast::<*mut u64>().write(table);
        sys::constructed(class);
        if !sys::init(object, ptr::null_mut()) {
            return false;
        }
        sys::set_name(object, NAME.as_ptr(), ptr::null());
        sys::set_string(object, c"IOClass".as_ptr(), NAME.as_ptr());
        SERVICE.store(object, Ordering::Release);
        publish();
        if !sys::attach(object, resources) {
            return false;
        }
        sys::start(object, resources);
        sys::register(object, 0);
        REGISTERED = true;
        true
    }
}
