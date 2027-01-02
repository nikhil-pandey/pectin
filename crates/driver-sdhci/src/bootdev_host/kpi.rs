//! Synchronous host implementations of kernel/runtime/darwin_abi.hpp.
//! The driver may publish /chosen matching, but starting a kernel thread
//! or publishing platform properties would escape this fixture.

use super::Firmware;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::{null, null_mut};
use std::env;
use std::process::abort;
use std::sync::OnceLock;

type Object = *mut c_void;
type Borrow = *const c_void;
type Text = *const c_char;

pub(super) static FIRMWARE: OnceLock<Firmware> = OnceLock::new();
static ROOT: OnceLock<[u8; 512]> = OnceLock::new();
static UUID: OnceLock<[u8; 64]> = OnceLock::new();

// Identity-only stand-ins. They remain alive through all retain/release calls.
static CHOSEN: u8 = 1;
static DATA: u8 = 2;
static DICT: u8 = 3;
static STRING: u8 = 4;

fn object(tag: &'static u8) -> Object {
    core::ptr::from_ref(tag).cast_mut().cast()
}

// SAFETY: The following exports implement the corresponding declarations
// from darwin_abi.hpp only in the standalone host executable. No live XNU
// service or firmware producer participates in this process.
#[unsafe(no_mangle)]
static mut kpi_gIOServicePlane: Borrow = null();

#[unsafe(no_mangle)]
extern "C" fn kpi_PE_parse_boot_argn(_: Text, _: Object, _: c_int) -> c_int {
    0
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IOService_getPlatform() -> Object {
    null_mut()
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IORegistryEntry_setPropStr(_: Object, _: Text, _: Text) -> bool {
    abort()
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IORegistryEntry_setPropU64(_: Object, _: Text, _: u64, _: u32) -> bool {
    abort()
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IORegistryEntry_copyParentEntry(_: Borrow, _: Borrow) -> Object {
    abort()
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IOCreateThread(_: unsafe extern "C" fn(Object), _: Object) -> Object {
    abort()
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IOExitThread() {
    abort()
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IOSleep(_: u32) {
    abort()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn kpi_IOBSDRegistryEntryForDeviceTree(path: Text) -> Object {
    // SAFETY: boot_device.cpp lends a terminated path for this lookup.
    if unsafe { CStr::from_ptr(path) } == c"/chosen" {
        object(&CHOSEN)
    } else {
        null_mut()
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn kpi_IORegistryEntry_copyProperty(entry: Borrow, key: Text) -> Object {
    if entry != object(&CHOSEN) {
        return null_mut();
    }
    // SAFETY: The key is a terminated literal from the driver.
    match unsafe { CStr::from_ptr(key) }.to_bytes() {
        b"firmware-fdt" if FIRMWARE.get().is_some() => object(&DATA),
        b"root-matching" if env::var_os("DT_ROOT_MATCHING").is_some() => object(&STRING),
        b"boot-uuid" if env::var_os("DT_BOOT_UUID").is_some() => object(&STRING),
        _ => null_mut(),
    }
}

#[unsafe(no_mangle)]
unsafe extern "C" fn kpi_OSMetaClassBase_metaCast(value: Borrow, name: Text) -> Object {
    // SAFETY: The driver requests a class using a NUL-terminated name.
    let tag = match unsafe { CStr::from_ptr(name) }.to_bytes() {
        b"IORegistryEntry" => &CHOSEN,
        b"OSData" => &DATA,
        b"OSDictionary" => &DICT,
        b"OSString" => &STRING,
        _ => return null_mut(),
    };
    if value == object(tag) {
        object(tag)
    } else {
        null_mut()
    }
}

#[unsafe(no_mangle)]
extern "C" fn kpi_OSData_getBytesNoCopy(_: Borrow) -> Borrow {
    FIRMWARE.get().unwrap().range.as_ptr().cast()
}
#[unsafe(no_mangle)]
extern "C" fn kpi_OSData_getLength(_: Borrow) -> u32 {
    if env::var_os("BAD_RANGE_LEN").is_some() {
        12
    } else {
        16
    }
}
#[unsafe(no_mangle)]
extern "C" fn kpi_OSObject_release(_: Borrow) {}
#[unsafe(no_mangle)]
extern "C" fn kpi_OSObject_retain(_: Borrow) {}

// The firmware pages have a 1:1 physical mapping. Never let an oversized
// recorded length expose unrelated host memory through the volatile copy.
#[unsafe(no_mangle)]
extern "C" fn kpi_IOMemoryDescriptor_withPhysicalAddress(base: u64, length: u64, _: u32) -> Object {
    let Some(tree) = FIRMWARE.get() else {
        return null_mut();
    };
    if base != tree.range[0] || length > size_of_val(tree.pages.as_slice()) as u64 {
        return null_mut();
    }
    tree.pages.as_ptr().cast_mut().cast()
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IOMemoryDescriptor_map(memory: Object, _: u32) -> Object {
    memory
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IOMemoryMap_getVirtualAddress(mapping: Object) -> usize {
    mapping.expose_provenance()
}

// SAFETY: Darwin stdlib.h. The native driver releases its temporary copy
// with IOFreeData and owns the linked targets for the life of the process.
unsafe extern "C" {
    fn calloc(count: usize, size: usize) -> Object;
    fn free(ptr: Object);
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IOMallocData(n: usize) -> Object {
    // SAFETY: calloc returns zeroed, suitably aligned storage or null.
    unsafe { calloc(1, n) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn kpi_IOFreeData(data: Object, _: usize) {
    // SAFETY: The driver is returning the allocation from IOMallocData once.
    unsafe { free(data) }
}
#[unsafe(no_mangle)]
unsafe extern "C" fn kpi_uuid_parse(text: Text, out: *mut [u8; 16]) -> c_int {
    // SAFETY: The driver passes a terminated input and a disjoint UUID buffer.
    unsafe { super::uuid_parse(text, out) }
}

fn capture<const N: usize>(buffer: &'static OnceLock<[u8; N]>, source: &[u8]) -> &'static CStr {
    let mut data = [0; N];
    let count = source.len().min(N - 1);
    data[..count].copy_from_slice(&source[..count]);
    CStr::from_bytes_until_nul(buffer.get_or_init(|| data)).unwrap()
}

#[unsafe(no_mangle)]
unsafe extern "C" fn kpi_OSData_withBytes(data: Borrow, len: u32) -> Object {
    // SAFETY: The serialized identifier is readable for the declared byte count.
    let bytes = unsafe { core::slice::from_raw_parts(data.cast(), len as usize) };
    if capture(&ROOT, bytes).to_bytes_with_nul().len() != bytes.len() {
        std::println!("[harness] root-matching is not NUL-terminated");
    }
    object(&DATA)
}

#[unsafe(no_mangle)]
unsafe extern "C" fn kpi_IORegistryEntry_setPropObj(entry: Object, key: Text, _: Object) -> bool {
    // SAFETY: The driver lends a terminated property key.
    if entry == object(&CHOSEN) && unsafe { CStr::from_ptr(key) } == c"root-matching" {
        let root = CStr::from_bytes_until_nul(ROOT.get().unwrap()).unwrap();
        std::println!(
            "[harness] /chosen root-matching = {}",
            root.to_string_lossy()
        );
    }
    true
}

#[unsafe(no_mangle)]
unsafe extern "C" fn kpi_IOService_serviceMatching(name: Text, _: Object) -> Object {
    // SAFETY: The service name is a C string literal.
    let name = unsafe { CStr::from_ptr(name) };
    std::println!("[harness] serviceMatching({})", name.to_string_lossy());
    object(&DICT)
}
#[unsafe(no_mangle)]
extern "C" fn kpi_OSDictionary_withCapacity(_: u32) -> Object {
    object(&DICT)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn kpi_OSString_withCString(text: Text) -> Object {
    // SAFETY: The driver lends its formatted, terminated UUID.
    capture(&UUID, unsafe { CStr::from_ptr(text) }.to_bytes());
    object(&STRING)
}
#[unsafe(no_mangle)]
unsafe extern "C" fn kpi_OSDictionary_setObject(_: Object, key: Text, value: Borrow) -> bool {
    if value == object(&STRING) {
        // SAFETY: The native dictionary key is a terminated literal.
        let key = unsafe { CStr::from_ptr(key) };
        let uuid = CStr::from_bytes_until_nul(UUID.get().unwrap()).unwrap();
        std::println!(
            "[harness] match {} = {}",
            key.to_string_lossy(),
            uuid.to_string_lossy()
        );
    }
    true
}

// No IOMedia on the host. The Pi exercises root_resolved.
#[unsafe(no_mangle)]
extern "C" fn kpi_IOBSDNameMatching(_: Text) -> Object {
    null_mut()
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IOService_getMatchingServices(_: Object) -> Object {
    null_mut()
}
#[unsafe(no_mangle)]
extern "C" fn kpi_OSCollectionIterator_getNextObject(_: Object) -> Object {
    null_mut()
}
#[unsafe(no_mangle)]
extern "C" fn kpi_IORegistryEntry_getRegistryEntryID(_: Object) -> u64 {
    0
}
#[unsafe(no_mangle)]
extern "C" fn kpi_OSString_getCStringNoCopy(_: Borrow) -> Text {
    c"".as_ptr()
}

// SAFETY: The kernel log trampoline passes a C format string and scalar
// argument words. Its %s arguments remain live through this synchronous call.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_darwin_iolog_tramp(fmt: Text, args: *const u64, count: usize) {
    use std::io::Write;
    // SAFETY: The driver supplies the literal and exactly count words.
    let fmt = unsafe { CStr::from_ptr(fmt) }.to_bytes();
    let words = if count == 0 {
        &[]
    } else {
        // SAFETY: A non-empty argument array lives on the calling stack.
        unsafe { core::slice::from_raw_parts(args, count) }
    };
    let mut words = words.iter().copied();
    let mut output = std::io::stdout().lock();
    let mut bytes = fmt.iter().copied();
    while let Some(byte) = bytes.next() {
        if byte != b'%' {
            output.write_all(&[byte]).unwrap();
            continue;
        }
        let Some(specifier) = bytes.find(|b| !b.is_ascii_digit() && *b != b'l') else {
            break;
        };
        let value = words.next().unwrap_or(0);
        match specifier {
            b's' => {
                // SAFETY: klog preserves each terminated string's address in one word.
                let text = unsafe { CStr::from_ptr(value as Text) };
                output.write_all(text.to_bytes()).unwrap();
            }
            b'd' | b'u' => write!(output, "{value}").unwrap(),
            b'x' => write!(output, "{value:x}").unwrap(),
            other => output.write_all(&[other]).unwrap(),
        }
    }
}
