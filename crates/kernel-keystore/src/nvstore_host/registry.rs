//! Synthetic IORegistry, metaclass dependencies and boot-device queries.
//! The probe runs synchronously, so every borrowed registry node is permanent.
use super::{Object, atoi, env};
use core::ffi::{CStr, c_char};
use core::ptr::null_mut;
use core::sync::atomic::{AtomicU32, Ordering};
use std::sync::Mutex;

pub(super) struct Node(&'static CStr, Option<&'static Node>);

impl Node {
    pub(super) fn ptr(&'static self) -> Object {
        core::ptr::from_ref(self).cast_mut().cast()
    }

    fn parent(&self) -> Object {
        self.1.map_or(null_mut(), Node::ptr)
    }
}

pub(super) static PROVIDER: Node = Node(c"IOBlockStorageDevice", None);
pub(super) static DRIVER: Node = Node(c"IOBlockStorageDriver", Some(&PROVIDER));
pub(super) static WHOLE: Node = Node(c"IOMedia", Some(&DRIVER));
static SCHEME: Node = Node(c"IOGUIDPartitionScheme", Some(&WHOLE));
static MEDIA: Node = Node(c"IOMedia", Some(&SCHEME));
static DUPLICATE: Node = Node(c"IOMedia", Some(&SCHEME));
static CHOSEN: Node = Node(c"IORegistryEntry", None);
static STRING: Node = Node(c"OSString", None);
static ITER: Node = Node(c"OSCollectionIterator", None);
static MATCHING: Node = Node(c"OSDictionary", None);
static UUID_MATCHING: Node = Node(c"OSDictionary", None);
static QUERY: Mutex<[u8; 128]> = Mutex::new([0; 128]);
static INDEX: AtomicU32 = AtomicU32::new(0);
const DEFAULT_DISK: &CStr = c"disk37s7";

fn uuid() -> &'static CStr {
    env(c"MEDIA_UUID").unwrap_or(c"01234567-89AB-CDEF-0123-456789ABCDEF")
}

// SAFETY: The Darwin system library implements these standard C interfaces.
unsafe extern "C" {
    fn snprintf(out: *mut c_char, size: usize, format: *const c_char, ...) -> i32;
    fn strncpy(out: *mut c_char, input: *const c_char, size: usize) -> *mut c_char;
    fn uuid_parse(input: *const c_char, output: *mut u8) -> i32;
    fn calloc(count: usize, bytes: usize) -> Object;
    fn free(ptr: Object);
}

// SAFETY: nvstore_ean.cpp requests a string for rd and a writable int otherwise.
#[unsafe(export_name = "kpi_PE_parse_boot_argn")]
unsafe extern "C" fn boot_arg(name: *const c_char, out: Object, len: i32) -> i32 {
    let mut key = [0 as c_char; 64];
    // SAFETY: The buffer is non-empty and snprintf terminates even a truncated key.
    let (name, key) = unsafe {
        snprintf(key.as_mut_ptr(), key.len(), c"BA_%s".as_ptr(), name);
        (CStr::from_ptr(name), CStr::from_ptr(key.as_ptr()))
    };
    let value = env(key);
    if name == c"rd" {
        let disk = value.unwrap_or(DEFAULT_DISK);
        if disk.is_empty() {
            return 0;
        }
        // SAFETY: The caller permits exactly len bytes, including a possible missing NUL.
        unsafe { strncpy(out.cast(), disk.as_ptr(), len as usize) };
    } else if let Some(text) = value {
        // SAFETY: The caller supplied aligned storage for a signed boot argument.
        unsafe { out.cast::<i32>().write(atoi(text.as_ptr())) };
    } else {
        return 0;
    }
    1
}

// SAFETY: bootdev::copy_root_media_matching receives a caller-sized label.
#[unsafe(export_name = "_ZN6pectin7bootdev24copy_root_media_matchingEPcm")]
unsafe extern "C" fn root_matching(label: *mut c_char, len: usize) -> Object {
    let Some(id) = env(c"ROOT_PARTUUID") else {
        return null_mut();
    };
    // SAFETY: The terminated ID is disjoint from the caller's label.
    unsafe { snprintf(label, len, c"PARTUUID=%s".as_ptr(), id.as_ptr()) };
    UUID_MATCHING.ptr()
}

// SAFETY: The C++ query takes no arguments and returns a bool.
#[unsafe(export_name = "_ZN6pectin7bootdev15booted_from_usbEv")]
extern "C" fn usb() -> bool {
    env(c"BOOTED_FROM_USB").is_some()
}

// SAFETY: XNU exposes its plane as a pointer-sized variable.
#[unsafe(export_name = "kpi_gIOServicePlane")]
static PLANE: &Node = &CHOSEN;

// SAFETY: The entry path is a terminated string supplied by the startup probe.
#[unsafe(export_name = "kpi_IOBSDRegistryEntryForDeviceTree")]
unsafe extern "C" fn chosen(path: *const c_char) -> Object {
    // SAFETY: The probe retains this path through lookup.
    if unsafe { CStr::from_ptr(path) } == c"/chosen" {
        CHOSEN.ptr()
    } else {
        null_mut()
    }
}

// SAFETY: The native caller lends the complete BSD name.
#[unsafe(export_name = "kpi_IOBSDNameMatching")]
unsafe extern "C" fn bsd(name: *const c_char) -> Object {
    let mut query = QUERY.lock().unwrap();
    // SAFETY: The name is terminated and the query has room for a trailing NUL.
    unsafe { snprintf(query.as_mut_ptr().cast(), query.len(), c"%s".as_ptr(), name) };
    MATCHING.ptr()
}

// SAFETY: The probe passes a dictionary from one of the two lookups above.
#[unsafe(export_name = "kpi_IOService_getMatchingServices")]
extern "C" fn matching(dict: Object) -> Object {
    let found = if dict == UUID_MATCHING.ptr() {
        env(c"ROOT_PARTUUID")
            .is_some_and(|root| root.to_bytes().eq_ignore_ascii_case(uuid().to_bytes()))
    } else {
        let query = QUERY.lock().unwrap();
        let name = CStr::from_bytes_until_nul(&*query).unwrap();
        name == env(c"MATCH_BSD").unwrap_or(DEFAULT_DISK)
    };
    if !found {
        return null_mut();
    }
    INDEX.store(0, Ordering::Relaxed);
    ITER.ptr()
}

// SAFETY: The fixture supplies one synchronous iterator per match.
#[unsafe(export_name = "kpi_OSCollectionIterator_getNextObject")]
extern "C" fn next(_: Object) -> Object {
    match INDEX.fetch_add(1, Ordering::Relaxed) {
        0 => MEDIA.ptr(),
        1 if env(c"DUPLICATE_MEDIA").is_some() => DUPLICATE.ptr(),
        _ => null_mut(),
    }
}

// SAFETY: The probe checks only nodes returned by this registry.
#[unsafe(export_name = "kpi_OSMetaClassBase_metaCast")]
unsafe extern "C" fn cast(node: &'static Node, name: *const c_char) -> Object {
    if node.ptr() == SCHEME.ptr() && env(c"BAD_PROVIDER_CHAIN").is_some() {
        return null_mut();
    }
    // SAFETY: The caller supplies a static terminated class name.
    if node.0 == unsafe { CStr::from_ptr(name) } {
        node.ptr()
    } else {
        null_mut()
    }
}

// SAFETY: All borrowed nodes point into the static provider chain.
#[unsafe(export_name = "kpi_IORegistryEntry_copyParentEntry")]
extern "C" fn parent(node: &Node, _: Object) -> Object {
    node.parent()
}

// SAFETY: The probe passes a valid node and compares an opaque parent address.
#[unsafe(export_name = "kpi_IORegistryEntry_isParent")]
extern "C" fn sole(node: &'static Node, candidate: Object, _: Object, only: bool) -> bool {
    candidate == node.parent()
        && !(only && node.ptr() == MEDIA.ptr() && env(c"AMBIGUOUS_PARENT").is_some())
}

// SAFETY: The caller passes a registry identity and terminated property key.
#[unsafe(export_name = "kpi_IORegistryEntry_copyProperty")]
unsafe extern "C" fn property(node: Object, key: *const c_char) -> Object {
    // SAFETY: The probe retains this literal through lookup.
    let key = unsafe { CStr::from_ptr(key) };
    let present = (node == MEDIA.ptr() && key == c"UUID")
        || (node == CHOSEN.ptr()
            && ((key == c"root-matching" && env(c"DT_ROOT_MATCHING").is_some())
                || (key == c"boot-uuid" && env(c"DT_BOOT_UUID").is_some())));
    if present { STRING.ptr() } else { null_mut() }
}

// SAFETY: The returned UUID lives throughout this process.
#[unsafe(export_name = "kpi_OSString_getCStringNoCopy")]
extern "C" fn string(_: Object) -> *const c_char {
    uuid().as_ptr()
}

// SAFETY: The original UUID parser accepts a terminated string and a 16-byte destination.
#[unsafe(export_name = "kpi_uuid_parse")]
unsafe extern "C" fn parse(input: *const c_char, out: *mut u8) -> i32 {
    // SAFETY: Both buffers are lent unchanged for the duration of parsing.
    unsafe { uuid_parse(input, out) }
}

// SAFETY: Only opaque identities are compared.
#[unsafe(export_name = "kpi_IORegistryEntry_getRegistryEntryID")]
extern "C" fn entry_id(node: Object) -> u64 {
    if node == MEDIA.ptr() {
        0x100000123
    } else if node == DUPLICATE.ptr() {
        0x100000456
    } else {
        0
    }
}

// SAFETY: The C++ owner accepts a nullable allocation and frees with IOFreeData.
#[unsafe(export_name = "kpi_IOMallocData")]
extern "C" fn allocate(bytes: usize) -> Object {
    buffer(bytes)
}

pub(crate) fn buffer(bytes: usize) -> Object {
    // SAFETY: Allocate a zeroed range with the requested byte count.
    unsafe { calloc(1, bytes) }
}

// SAFETY: The service relinquishes each live allocation once.
#[unsafe(export_name = "kpi_IOFreeData")]
unsafe extern "C" fn deallocate(data: Object, _: usize) {
    // SAFETY: The service gives back an owned buffer.
    unsafe { release(data) }
}

pub(crate) unsafe fn release(data: Object) {
    // SAFETY: Allocation came from calloc above.
    unsafe { free(data) }
}

// SAFETY: Darwin class and service tables are read-only, as in the C++ fixture.
#[unsafe(export_name = "kpi_nv_gMetaClass_AppleNVMeEAN")]
static CLASS: [u8; 64] = [0; 64];
// SAFETY: The clone operation reads only the declared table prefix.
#[unsafe(export_name = "kpi_vtable_OSMetaClass")]
static META: [u64; 64] = [0; 64];
// SAFETY: The service vtable is cloned before updating its entries.
#[unsafe(export_name = "kpi_vtable_IOService")]
static SERVICE: [u64; 400] = [0; 400];

// The remaining native operations need only a stable handle or a fixed
// response. No opaque service pointer is interpreted or retained here.
macro_rules! stub {
    ($name:ident($($arg:ty),*) $(-> $out:ty)? $body:block) => {
        // SAFETY: Every signature below matches its declaration in darwin_abi.hpp.
        #[allow(non_snake_case)]
        #[unsafe(no_mangle)]
        extern "C" fn $name($(_: $arg),*) $(-> $out)? $body
    };
}
stub!(kpi_OSMetaClass_ctor(Object, *const c_char, Object, u32) {});
stub!(kpi_OSMetaClass_instanceConstructed(Object) {});
stub!(kpi_OSMetaClass_preModLoad(*const c_char) -> Object {
    static mut HANDLE: i32 = 0;
    (&raw mut HANDLE).cast()
});
stub!(kpi_OSMetaClass_postModLoad(Object) -> i32 { 0 });
stub!(kpi_IOService_getResourceService() -> Object {
    static mut RESOURCE: [u64; 8] = [0; 8];
    (&raw mut RESOURCE).cast()
});
stub!(kpi_IOService_ctor(Object, Object) {});
stub!(kpi_IOService_init(Object, Object) -> bool { true });
stub!(kpi_IOService_attach(Object, Object) -> bool { true });
stub!(kpi_IOService_start(Object, Object) -> bool { true });
stub!(kpi_IOService_registerService(Object, u32) { std::println!("[harness] EAN service registered"); });
stub!(kpi_IORegistryEntry_setName(Object, *const c_char, Object) {});
stub!(kpi_OSObject_retain(Object) {});
stub!(kpi_OSObject_release(Object) {});
stub!(kpi_IOMemoryDescriptor_getLength(Object) -> u64 { 0 });
stub!(kpi_IOMemoryDescriptor_readBytes(Object, u64, Object, u64) -> u64 { 0 });
stub!(kpi_IOMemoryDescriptor_writeBytes(Object, u64, Object, u64) -> u64 { 0 });

// SAFETY: The service publishes string properties with terminated keys and values.
#[unsafe(export_name = "kpi_IORegistryEntry_setPropStr")]
unsafe extern "C" fn set_string(_: Object, key: *const c_char, value: *const c_char) -> bool {
    // SAFETY: Both strings remain valid through the diagnostic.
    let (key, value) = unsafe { (CStr::from_ptr(key), CStr::from_ptr(value)) };
    std::println!(
        "[harness] prop {}={}",
        key.to_string_lossy(),
        value.to_string_lossy()
    );
    true
}
