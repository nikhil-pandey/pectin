//! Synchronous V3D transport for the engine workload. Use the native names
//! with ordinary Rust calls. The worker and the feeder share one device.
#![allow(
    non_snake_case,
    non_upper_case_globals,
    reason = "Match the SDK declarations"
)]
#![allow(unsafe_code, reason = "Implement the IOKit calls imported by kern_ffi")]

use crate::kern_ffi::{Caps, Job, Open};
use core::ffi::{CStr, c_char, c_void};
use core::mem::size_of;
use core::slice;
use std::sync::{LazyLock, Mutex};
use std::vec;
use std::vec::Vec;

#[derive(Default)]
pub(crate) struct Device {
    pub unavailable: bool,
    pub fail_map: u32,
    pub busy: bool,
    pub state: u32,
    pub open: Open,
    pub sessions: u32,
    pub closes: u32,
    pub maps: u32,
    pub unmaps: u32,
    pub waits: Vec<(u64, u64, u64)>,
    pub submissions: u64,
    pub commands: Vec<u8>,
    allocated: usize,
    sizes: [usize; 25],
    storage: [Option<Vec<u8>>; 25],
}

pub(crate) static DEVICE: LazyLock<Mutex<Device>> = LazyLock::new(Mutex::default);

// An opaque task port for the scripted client on either host.
pub(crate) static mach_task_self_: u32 = 1;

// SAFETY: The caller lends the service name. The dictionary is an opaque, stable token.
pub(crate) unsafe fn IOServiceMatching(name: *const c_char) -> *mut c_void {
    // SAFETY: The client passes a static NUL-terminated service name.
    assert_eq!(unsafe { CStr::from_ptr(name) }, c"PectinV3DAccelerator");
    (&raw const DEVICE).cast_mut().cast()
}

// SAFETY: Matching consumes only the opaque token from IOServiceMatching.
pub(crate) unsafe fn IOServiceGetMatchingService(_: u32, _: *mut c_void) -> u32 {
    if DEVICE.lock().unwrap().unavailable {
        0
    } else {
        11
    }
}

// SAFETY: The client supplies an exclusive connection slot.
pub(crate) unsafe fn IOServiceOpen(service: u32, _: u32, _: u32, connection: &mut u32) -> i32 {
    assert_eq!(service, 11);
    *connection = 12;
    0
}

// SAFETY: Only the scripted service handle is released.
pub(crate) unsafe fn IOObjectRelease(service: u32) -> i32 {
    assert_eq!(service, 11);
    0
}

// SAFETY: Closing consumes an idle connection.
pub(crate) unsafe fn IOServiceClose(connection: u32) -> i32 {
    assert_eq!(connection, 12);
    assert_eq!(DEVICE.lock().unwrap().allocated, 0);
    0
}

// SAFETY: QUERY lends one writable capability descriptor and its byte count.
pub(crate) unsafe fn IOConnectCallStructMethod(
    connection: u32,
    selector: u32,
    _: *const c_void,
    _: usize,
    output: *mut c_void,
    bytes: &mut usize,
) -> i32 {
    assert_eq!((connection, selector, *bytes), (12, 32, size_of::<Caps>()));
    let caps = Caps {
        version: 1,
        available: 1,
        max_width: 4096,
        max_height: 4096,
        max_luma: 8_912_896,
        max_depth: 10,
        max_sessions: 4,
        reserved: 0,
    };
    // SAFETY: The client supplies aligned exclusive Caps storage of the checked size.
    unsafe { output.cast::<Caps>().write(caps) };
    0
}

// SAFETY: OPEN and SUBMIT lend initialized wire bytes and a single result slot.
#[allow(clippy::too_many_arguments, reason = "Match IOConnectCallMethod")]
pub(crate) unsafe fn IOConnectCallMethod(
    connection: u32,
    selector: u32,
    _: *const u64,
    _: u32,
    message: *const c_void,
    size: usize,
    out: *mut u64,
    count: &mut u32,
    _: *mut c_void,
    _: *mut usize,
) -> i32 {
    assert_eq!((connection, *count), (12, 1));
    // SAFETY: The client supplies a single exclusive session or serial output.
    let out = unsafe { &mut *out };
    let mut device = DEVICE.lock().unwrap();
    // SAFETY: The caller lends the initialized descriptor and its entire FIFO.
    let data = unsafe { slice::from_raw_parts(message.cast::<u8>(), size) };
    if selector == 33 {
        assert_eq!(size, size_of::<Open>());
        // SAFETY: OPEN lends an aligned descriptor with no trailing data.
        device.open = unsafe { message.cast::<Open>().read() };
        assert!(device.open.frames > 1 && device.open.bitstreams == 4);
        device.commands.extend_from_slice(data);
        device.sessions += 1;
        *out = u64::from(device.sessions);
        return 0;
    }

    assert!(selector == 34 && size >= size_of::<Job>());
    // SAFETY: SUBMIT begins with an aligned, fully initialized job.
    let job = unsafe { message.cast::<Job>().read() };
    assert_eq!(size, size_of::<Job>() + 8 * job.fifo_entries as usize);
    assert_eq!(job.session, device.sessions);
    assert!(job.bitstream < device.open.bitstreams);
    if core::mem::take(&mut device.busy) {
        return 0xe000_02d5_u32 as i32;
    }
    let handle = device.open.bitstream_bo[job.bitstream as usize] as usize;
    let Device {
        storage, commands, ..
    } = &mut *device;
    let bitstream = storage[handle].as_ref().unwrap();
    commands.extend_from_slice(data);
    commands.extend_from_slice(&bitstream[..job.bitstream_bytes as usize]);
    device.submissions += 1;
    *out = device.submissions;
    0
}

// SAFETY: WAIT supplies three inputs and two outputs. CREATE supplies one
// input and room for three outputs. Other selectors have only one input.
pub(crate) unsafe fn IOConnectCallScalarMethod(
    connection: u32,
    selector: u32,
    input: *const u64,
    inputs: u32,
    out: *mut u64,
    count: *mut u32,
) -> i32 {
    assert_eq!(connection, 12);
    let mut device = DEVICE.lock().unwrap();
    // SAFETY: The caller lends the entire declared scalar input array.
    let args = unsafe { slice::from_raw_parts(input, inputs as usize) };
    match selector {
        35 => {
            let [session, serial, timeout] = args else {
                panic!("invalid WAIT arguments")
            };
            assert!(matches!(timeout, 0 | 50_000));
            device.waits.push((*session, *serial, *timeout));
            // SAFETY: WAIT lends a count and two disjoint output slots.
            unsafe {
                assert_eq!(*count, 2);
                out.write(u64::from(device.state));
                out.add(1).write(50);
            }
        }
        36 => device.closes += 1,
        2 => {
            device.allocated += 1;
            let handle = device.allocated;
            assert!(device.storage[handle].is_none());
            device.sizes[handle] = args[0] as usize;
            // SAFETY: CREATE always provides a writable handle result.
            unsafe { out.write(handle as u64) };
        }
        3 => {
            assert!(device.storage[args[0] as usize].is_none());
            assert!(device.allocated > 0);
            device.allocated -= 1;
        }
        7 => assert!(device.storage[args[0] as usize].is_some()),
        _ => panic!("unexpected IOKit selector {selector}"),
    }
    0
}

// SAFETY: Lend a fixed allocation until the client returns this mapping.
// The client serializes CPU writes with submission and unmapping.
pub(crate) unsafe fn IOConnectMapMemory64(
    _: u32,
    handle: u32,
    _: u32,
    address: &mut u64,
    size: &mut u64,
    _: u32,
) -> i32 {
    let mut device = DEVICE.lock().unwrap();
    if handle == device.fail_map {
        return 0xe000_02be_u32 as i32;
    }
    let index = handle as usize;
    let mut storage = vec![0; device.sizes[index]];
    *size = storage.len() as u64;
    *address = storage.as_mut_ptr() as u64;
    device.storage[index] = Some(storage);
    device.maps += 1;
    0
}

// SAFETY: The caller has finished using the mapping and transfers it back once.
pub(crate) unsafe fn IOConnectUnmapMemory64(_: u32, handle: u32, _: u32, address: u64) -> i32 {
    let mut device = DEVICE.lock().unwrap();
    let storage = device.storage[handle as usize].take().unwrap();
    assert_eq!(storage.as_ptr() as u64, address);
    device.unmaps += 1;
    0
}

// SAFETY: The replay workload supplies a private token for counted image releases.
pub(crate) unsafe fn CFRelease(image: *const c_void) {
    crate::ffi::tests::release(image);
}
