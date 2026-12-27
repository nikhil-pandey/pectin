//! media/hevc/src/kern.h adapter for the IOKit user client.
#![allow(
    unsafe_code,
    reason = "The decoder lends native descriptors and transfers ownership of IOKit mappings"
)]

use crate::kern_v3d::{self as v3d, Submission};
use core::ffi::{c_char, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::ptr::{null, null_mut};

#[derive(Default)]
#[repr(C)]
pub(crate) struct Client {
    pub(crate) conn: u32,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Buffer {
    pub(crate) handle: u32,
    pub(crate) map: *mut u8,
    pub(crate) size: usize,
    pub(crate) mapped: usize,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Caps {
    pub(crate) version: u32,
    pub(crate) available: u32,
    pub(crate) max_width: u32,
    pub(crate) max_height: u32,
    pub(crate) max_luma: u32,
    pub(crate) max_depth: u32,
    pub(crate) max_sessions: u32,
    pub(crate) reserved: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Open {
    pub(crate) version: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) depth: u32,
    pub(crate) frames: u32,
    pub(crate) bitstreams: u32,
    pub(crate) frame_bo: [u32; 20],
    pub(crate) bitstream_bo: [u32; 4],
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub(crate) struct Job {
    pub(crate) version: u32,
    pub(crate) session: u32,
    pub(crate) bitstream: u32,
    pub(crate) bitstream_bytes: u32,
    pub(crate) fifo_entries: u32,
    pub(crate) poc: i32,
    pub(crate) config2: u32,
    pub(crate) segments: u32,
    pub(crate) ref_long: u32,
    pub(crate) frame: u8,
    pub(crate) write_motion: u8,
    pub(crate) has_collocated: u8,
    pub(crate) collocated: u8,
    pub(crate) ref_count: u8,
    pub(crate) log2_ctb: u8,
    pub(crate) reserved: [u8; 2],
    pub(crate) ref_frame: [u8; 16],
    pub(crate) ref_poc: [i32; 16],
}

// Match tests/hevc/kern_parity.c and the assertions in hevc_uapi.h.
const _: () = {
    assert!(size_of::<Client>() == 4 && align_of::<Client>() == 4);
    assert!(offset_of!(Client, conn) == 0);
    assert!(size_of::<Buffer>() == 32 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, handle) == 0);
    assert!(offset_of!(Buffer, map) == 8);
    assert!(offset_of!(Buffer, size) == 16);
    assert!(offset_of!(Buffer, mapped) == 24);
    assert!(size_of::<Caps>() == 32 && align_of::<Caps>() == 4);
    assert!(offset_of!(Caps, version) == 0);
    assert!(offset_of!(Caps, available) == 4);
    assert!(offset_of!(Caps, max_width) == 8);
    assert!(offset_of!(Caps, max_height) == 12);
    assert!(offset_of!(Caps, max_luma) == 16);
    assert!(offset_of!(Caps, max_depth) == 20);
    assert!(offset_of!(Caps, max_sessions) == 24);
    assert!(offset_of!(Caps, reserved) == 28);
    assert!(size_of::<Open>() == 120 && align_of::<Open>() == 4);
    assert!(offset_of!(Open, version) == 0);
    assert!(offset_of!(Open, width) == 4);
    assert!(offset_of!(Open, height) == 8);
    assert!(offset_of!(Open, depth) == 12);
    assert!(offset_of!(Open, frames) == 16);
    assert!(offset_of!(Open, bitstreams) == 20);
    assert!(offset_of!(Open, frame_bo) == 24);
    assert!(offset_of!(Open, bitstream_bo) == 104);
    assert!(size_of::<Job>() == 124 && align_of::<Job>() == 4);
    assert!(offset_of!(Job, version) == 0);
    assert!(offset_of!(Job, session) == 4);
    assert!(offset_of!(Job, bitstream) == 8);
    assert!(offset_of!(Job, bitstream_bytes) == 12);
    assert!(offset_of!(Job, fifo_entries) == 16);
    assert!(offset_of!(Job, poc) == 20);
    assert!(offset_of!(Job, config2) == 24);
    assert!(offset_of!(Job, segments) == 28);
    assert!(offset_of!(Job, ref_long) == 32);
    assert!(offset_of!(Job, frame) == 36);
    assert!(offset_of!(Job, write_motion) == 37);
    assert!(offset_of!(Job, has_collocated) == 38);
    assert!(offset_of!(Job, collocated) == 39);
    assert!(offset_of!(Job, ref_count) == 40);
    assert!(offset_of!(Job, log2_ctb) == 41);
    assert!(offset_of!(Job, reserved) == 42);
    assert!(offset_of!(Job, ref_frame) == 44);
    assert!(offset_of!(Job, ref_poc) == 60);
};

// SAFETY: IOKit/IOKitLib.h on LP64 uses 32-bit name ports, options and
// kern_return_t, 64-bit Mach VM addresses and sizes. mach/mach_init.h defines
// mach_task_self() as the process's libSystem task port.
unsafe extern "C" {
    static mut mach_task_self_: u32;
    fn IOServiceMatching(name: *const c_char) -> *mut c_void;
    fn IOServiceGetMatchingService(port: u32, matching: *mut c_void) -> u32;
    fn IOServiceOpen(service: u32, task: u32, kind: u32, conn: *mut u32) -> i32;
    fn IOObjectRelease(service: u32) -> i32;
    fn IOServiceClose(conn: u32) -> i32;
    fn IOConnectCallScalarMethod(
        conn: u32,
        selector: u32,
        input: *const u64,
        inputs: u32,
        output: *mut u64,
        outputs: *mut u32,
    ) -> i32;
    fn IOConnectCallStructMethod(
        conn: u32,
        selector: u32,
        input: *const c_void,
        bytes: usize,
        output: *mut c_void,
        capacity: *mut usize,
    ) -> i32;
    fn IOConnectCallMethod(
        conn: u32,
        selector: u32,
        input: *const u64,
        inputs: u32,
        message: *const c_void,
        bytes: usize,
        output: *mut u64,
        outputs: *mut u32,
        reply: *mut c_void,
        capacity: *mut usize,
    ) -> i32;
    fn IOConnectMapMemory64(
        conn: u32,
        handle: u32,
        task: u32,
        address: *mut u64,
        size: *mut u64,
        options: u32,
    ) -> i32;
    fn IOConnectUnmapMemory64(conn: u32, handle: u32, task: u32, address: u64) -> i32;
}

/// # Safety
/// Lend an exclusive, possibly uninitialized slot. Disconnect a successful
/// connection after releasing all sessions and mappings.
// SAFETY: This is the kern.h constructor. engine.c uses uninitialized storage in mhe_available.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn mhk_connect(slot: &mut MaybeUninit<Client>) -> bool {
    let client = slot.write(Client { conn: 0 });
    // SAFETY: The name is a static C string and the lookup consumes its matching dictionary.
    let service = unsafe {
        IOServiceGetMatchingService(0, IOServiceMatching(c"PectinV3DAccelerator".as_ptr()))
    };
    if service == 0 {
        return false;
    }
    let mut conn = 0;
    // SAFETY: The returned service is owned until release, regardless of open's
    // result. The process task is stable and the output slot remains exclusive.
    let status = unsafe {
        let result = IOServiceOpen(service, mach_task_self_, 0, &mut conn);
        IOObjectRelease(service);
        result
    };
    if status != 0 || conn == 0 {
        return false;
    }
    client.conn = conn;
    true
}

/// # Safety
/// Lend an exclusive client, either empty or owning an idle connection.
// SAFETY: This is the kern.h destructor for the connection returned by mhk_connect.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn mhk_disconnect(client: &mut Client) {
    if client.conn != 0 {
        // SAFETY: No remaining calls or mappings use this connection.
        unsafe { IOServiceClose(client.conn) };
        client.conn = 0;
    }
}

/// # Safety
/// Supply a live client and an exclusive output slot for the entire call.
// SAFETY: The kern.h query populates the native mh_caps even on a rejected reply.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn mhk_query(client: &Client, slot: &mut MaybeUninit<Caps>) -> bool {
    let caps = slot.write(Caps::default());
    let mut bytes = size_of::<Caps>();
    // SAFETY: The method has no input and may write up to the size of this initialized header.
    let status = unsafe {
        IOConnectCallStructMethod(
            client.conn,
            v3d::QUERY,
            null(),
            0,
            (&raw mut *caps).cast(),
            &mut bytes,
        )
    };
    status == 0 && bytes == size_of::<Caps>() && caps.version == v3d::VERSION && caps.available == 1
}

/// # Safety
/// Lend a live client and an exclusive output slot. A successful call transfers
/// the buffer to the caller, who must synchronize CPU and hardware access and
/// destroy it on this same connection after the last user releases it.
// SAFETY: This matches the engine's frame and bitstream allocation in kern.h.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn mhk_create(
    client: &Client,
    bytes: usize,
    slot: &mut MaybeUninit<Buffer>,
) -> bool {
    let buffer = slot.write(Buffer::default());
    let mut out = [0; 3];
    let mut count = 3;
    // SAFETY: CREATE_BO accepts a byte count and returns handle, GPU address and size.
    let status = unsafe {
        IOConnectCallScalarMethod(
            client.conn,
            v3d::CREATE_BO,
            &(bytes as u64),
            1,
            out.as_mut_ptr(),
            &mut count,
        )
    };
    if status != 0 || out[0] == 0 {
        return false;
    }
    buffer.handle = out[0] as u32;
    let mut address = 0;
    let mut size = 0;
    // SAFETY: This connection owns the newly allocated handle. IOKit fills
    // distinct address and size slots using kIOMapAnywhere | kIOMapCopybackCache.
    let status = unsafe {
        IOConnectMapMemory64(
            client.conn,
            buffer.handle,
            mach_task_self_,
            &mut address,
            &mut size,
            0x301,
        )
    };
    buffer.map = address as *mut u8;
    if status != 0 || address == 0 || size < bytes as u64 {
        // SAFETY: Neither the new handle nor any partial mapping has escaped.
        unsafe { mhk_destroy(client, buffer) };
        return false;
    }
    buffer.size = bytes;
    buffer.mapped = size as usize;
    true
}

/// # Safety
/// Exclusively return an empty descriptor or this client's buffer. No user
/// may still access the mapping, including CPU readers of a completed frame.
// SAFETY: This is the kern.h release operation used after closing the session.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn mhk_destroy(client: &Client, buffer: &mut Buffer) {
    if !buffer.map.is_null() {
        // SAFETY: Release this task's mapping while the handle is still live.
        // FREE_BO alone would leave the mapping in place.
        unsafe {
            IOConnectUnmapMemory64(
                client.conn,
                buffer.handle,
                mach_task_self_,
                buffer.map as u64,
            )
        };
    }
    if buffer.handle != 0 {
        // SAFETY: The handle belongs to this connection and is consumed once.
        unsafe { scalar(client, v3d::FREE_BO, buffer.handle) };
    }
    *buffer = Buffer::default();
}

/// # Safety
/// Supply a live client and one owned handle or session appropriate to the selector.
unsafe fn scalar(client: &Client, selector: u32, value: u32) -> i32 {
    // SAFETY: FREE_BO, CACHE_SYNC and CLOSE borrow one scalar and have no outputs.
    unsafe {
        IOConnectCallScalarMethod(
            client.conn,
            selector,
            &u64::from(value),
            1,
            null_mut(),
            null_mut(),
        )
    }
}

/// # Safety
/// Supply this client's live buffer after CPU writes or hardware completion,
/// before transferring access to the next reader.
// SAFETY: This is the kern.h cache synchronization point in engine.c.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn mhk_sync(client: &Client, buffer: &Buffer) -> bool {
    // SAFETY: The caller keeps the buffer live on this connection.
    unsafe { scalar(client, v3d::CACHE_SYNC, buffer.handle) == 0 }
}

/// # Safety
/// Supply an initialized session description and exclusive output. Keep the
/// referenced buffers on this client until the session and its jobs retire.
// SAFETY: This matches the kern.h open method and its write-on-success result.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn mhk_open(
    client: &Client,
    open: &Open,
    session: &mut MaybeUninit<u32>,
) -> bool {
    let mut result = 0;
    let mut count = 1;
    // SAFETY: The method reads the fixed header and writes at most one scalar.
    let status = unsafe {
        IOConnectCallMethod(
            client.conn,
            v3d::OPEN,
            null(),
            0,
            (&raw const *open).cast(),
            size_of::<Open>(),
            &mut result,
            &mut count,
            null_mut(),
            null_mut(),
        )
    };
    if status != 0 || count != 1 {
        return false;
    }
    session.write(result as u32);
    true
}

/// # Safety
/// Return a live session on this client after its last submission.
// SAFETY: The engine uses the kern.h close method before releasing buffers.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn mhk_close(client: &Client, session: u32) {
    // SAFETY: The engine transfers the session back to its owning connection.
    unsafe { scalar(client, v3d::CLOSE, session) };
}

/// # Safety
/// Supply a live client and session, a readable mh_job followed immediately by
/// fifo_entries packed 64-bit words, and a disjoint writable serial. Retain
/// submitted buffers without conflicting access until hardware completion.
// SAFETY: This matches the variable-sized submission in engine.c and kern.h.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn mhk_submit(
    client: &Client,
    job: *const Job,
    serial: *mut u64,
) -> Submission {
    // SAFETY: The caller supplies an aligned initialized header. The trailing
    // FIFO starts at byte 124 and cannot be borrowed as a slice of u64.
    let entries = unsafe { (*job).fifo_entries };
    let bytes = size_of::<Job>() + entries as usize * size_of::<u64>();
    let mut count = 1;
    // SAFETY: This length fits LP64 for every u32 count. IOKit reads the entire
    // packed message synchronously and may write one scalar directly to the caller.
    let status = unsafe {
        IOConnectCallMethod(
            client.conn,
            v3d::SUBMIT,
            null(),
            0,
            job.cast(),
            bytes,
            serial,
            &mut count,
            null_mut(),
            null_mut(),
        )
    };
    v3d::submission(status, count)
}

/// # Safety
/// Keep the connection and session live. Lend an exclusive duration slot or null.
// SAFETY: This is the kern.h wait method, including a nullable output for engine.c.
#[unsafe(no_mangle)]
pub(crate) unsafe extern "C" fn mhk_wait(
    client: &Client,
    session: u32,
    serial: u64,
    timeout_us: u32,
    took_us: Option<&mut MaybeUninit<u32>>,
) -> u32 {
    let input = [u64::from(session), serial, u64::from(timeout_us)];
    let mut output = [0; 2];
    let mut count = 2;
    // SAFETY: Both stack arrays cover the stated counts for the synchronous call.
    let status = unsafe {
        IOConnectCallScalarMethod(
            client.conn,
            v3d::WAIT,
            input.as_ptr(),
            3,
            output.as_mut_ptr(),
            &mut count,
        )
    };
    let (state, duration) = v3d::completion(status, count, output);
    if let (Some(slot), Some(micros)) = (took_us, duration) {
        slot.write(micros);
    }
    state
}
