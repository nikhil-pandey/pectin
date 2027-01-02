//! Itanium address points and OSMetaClass construction from
//! kernel/runtime/vma2_kpi.hpp at 10f145cd.
#![allow(
    unsafe_code,
    reason = "XNU class storage and boot-lifetime dispatch tables"
)]

use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr;

const PREFIX: usize = 2;
const META_SLOTS: u32 = 30;
const ALLOC: usize = 21;

#[repr(C, align(8))]
struct MetaClass {
    storage: [u8; 64],
    methods: *mut u64,
}

const _: () = {
    assert!(size_of::<MetaClass>() == 72 && align_of::<MetaClass>() == 8);
    assert!(offset_of!(MetaClass, storage) == 0 && offset_of!(MetaClass, methods) == 64);
    assert!(ALLOC < META_SLOTS as usize);
};

type Allocate = unsafe extern "C" fn(usize) -> *mut c_void;
type Construct = unsafe extern "C" fn(*mut c_void, *const c_char, *const c_void, u32);

// The source starts at the signed top adjustment and type information.
// Preserve both words, then return the first virtual method to the caller.
unsafe fn duplicate(
    original: *const u64,
    count: u32,
    allocate: impl FnOnce(usize) -> *mut c_void,
) -> *mut u64 {
    let words = count as usize + PREFIX;
    let copy = allocate(words * size_of::<u64>()).cast::<u64>();
    if copy.is_null() {
        return ptr::null_mut();
    }
    // SAFETY: The native caller supplies the complete table including
    // its prefix. The new aligned allocation is disjoint and boot-owned.
    unsafe {
        // A variable-sized bulk copy pulls in a toolchain memcpy that
        // clobbers XNU's reserved x18. Keep the table transfer word-wise.
        for index in 0..words {
            copy.add(index).write_volatile(original.add(index).read());
        }
        copy.add(PREFIX)
    }
}

/// # Safety
/// Supply the complete table and its verified 26B131 method count. Lend a
/// synchronous kernel allocator returning fresh aligned storage or null.
// SAFETY: clone_vtable passes the base symbol and the XNU data allocator.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_iokit_clone_vtable(
    original: *const u64,
    count: u32,
    allocate: Allocate,
) -> *mut u64 {
    // SAFETY: The source and allocator satisfy duplicate's contract.
    unsafe { duplicate(original, count, |bytes| allocate(bytes)) }
}

struct Definition {
    name: *const c_char,
    parent: *const c_void,
    bytes: u32,
    factory: u64,
}

unsafe fn initialize(
    target: *mut MetaClass,
    original: *const u64,
    definition: Definition,
    allocate: impl FnOnce(usize) -> *mut c_void,
    construct: impl FnOnce(*mut c_void, *const c_char, *const c_void, u32),
) -> bool {
    // SAFETY: The native owner verifies the complete OSMetaClass layout.
    let methods = unsafe { duplicate(original, META_SLOTS, allocate) };
    if methods.is_null() {
        return false;
    }
    // SAFETY: The new table is private and includes the factory slot.
    // The caller lends fresh, aligned class storage to the constructor.
    unsafe {
        methods.add(ALLOC).write(definition.factory);
        let storage = ptr::addr_of_mut!((*target).storage);
        storage.write_bytes(0, 1);
        construct(
            storage.cast(),
            definition.name,
            definition.parent,
            definition.bytes,
        );
        // The constructor installs XNU's own address point. Override it
        // only after construction, before the caller publishes the class.
        ptr::addr_of_mut!((*target).methods).write(methods);
        storage.cast::<*mut u64>().write(methods);
    }
    true
}

/// # Safety
/// Lend the unpublished class exclusively, the static OSMetaClass table,
/// a terminated name, its optional parent and the matching factory. Keep
/// the constructor and allocator callable and non-throwing throughout.
// SAFETY: CustomMetaClass::init forwards the exact 26B131 bindings.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_iokit_init_class(
    target: *mut MetaClass,
    original: *const u64,
    name: *const c_char,
    parent: *const c_void,
    bytes: u32,
    factory: u64,
    allocate: Allocate,
    construct: Construct,
) -> bool {
    // SAFETY: All native borrows and callbacks live through initialization.
    unsafe {
        initialize(
            target,
            original,
            Definition {
                name,
                parent,
                bytes,
                factory,
            },
            |size| allocate(size),
            |object, name, parent, bytes| construct(object, name, parent, bytes),
        )
    }
}

#[cfg(test)]
mod tests;
