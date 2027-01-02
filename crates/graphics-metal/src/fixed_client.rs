//! Fixed renderer resources and compute dispatch from
//! graphics/metal/renderer/{resources,compute}.h at 5c3e0bb2.
//! Copyright (c) 2026 cam396. Retains Cam396's Project Malum credit.
//! See third_party/licenses/cam396.txt.
use super::{Buffer, Info, Inputs, Renderer, Stream};
use crate::fixed_compute::Dispatch;
use crate::fixed_draw::Uniform;
use crate::fixed_draw_ffi::{Bindings, Range};
#[cfg(not(feature = "fixed-test"))]
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr::{self, null, null_mut};

const CREATE: u32 = 2;
const RELEASE: u32 = 3;
const SUBMIT_CSD: u32 = 6;
const SYNC: u32 = 7;
const IMPORT: u32 = 8;

#[repr(C)]
struct Upload {
    first: u16,
    count: u16,
}

#[repr(C)]
struct Program {
    offset: u16,
    uniforms: Range,
    threads: u8,
    single_segment: u8,
    _render: [u8; 14],
}

layout!(Upload, 4, 2, first = 0, count = 2);
layout!(
    Program,
    22,
    2,
    offset = 0,
    uniforms = 2,
    threads = 6,
    single_segment = 7
);

// SAFETY: fixed_compute.h checks the generated records in the same
// translation unit as these immutable pointers and counts.
unsafe extern "C" {
    safe static pectin_fixed_uploads: &'static [Upload; 29];
    safe static pectin_fixed_code: *const u64;
    safe static pectin_fixed_code_bytes: usize;
    safe static pectin_fixed_saxpy: &'static Program;
    safe static pectin_fixed_fill: &'static Program;
    safe static pectin_fixed_uniforms: *const Uniform;
    safe static pectin_fixed_entries: usize;
    static mut mach_task_self_: u32;
}

#[cfg(feature = "fixed-test")]
use super::fixed_test::host::resources::{
    pectin_test_map as map_memory, pectin_test_method as method, pectin_test_scalar as scalar,
};

// SAFETY: IOKitLib.h and the freestanding device declarations use LP64.
// The user client borrows all words and job bytes synchronously.
#[cfg(not(feature = "fixed-test"))]
unsafe extern "C" {
    #[link_name = "IOConnectCallScalarMethod"]
    fn scalar(
        connection: u32,
        selector: u32,
        input: &u64,
        count: u32,
        output: *mut [u64; 3],
        outputs: *mut u32,
    ) -> i32;
    #[link_name = "IOConnectMapMemory64"]
    fn map_memory(
        connection: u32,
        handle: u32,
        task: u32,
        address: &mut u64,
        size: *mut u64,
        flags: u32,
    ) -> i32;
    #[link_name = "IOConnectCallMethod"]
    fn method(
        connection: u32,
        selector: u32,
        input: *const u64,
        count: u32,
        job: *const c_void,
        bytes: usize,
        elapsed: &mut u64,
        outputs: &mut u32,
        data: *mut c_void,
        size: *mut usize,
    ) -> i32;
}

/// # Safety
/// Use the owning resource client, supplying one create size or surface ID.
unsafe fn buffer(connection: u32, selector: u32, value: u64) -> Option<Buffer> {
    let mut info = [0; 3];
    let mut count = 3;
    // SAFETY: Both selectors accept one input and return at most three words.
    if unsafe { scalar(connection, selector, &value, 1, &mut info, &mut count) } != 0 {
        return None;
    }
    Some(Buffer {
        handle: info[0] as u32,
        address: info[1] as u32,
        size: info[2],
        cpu: null_mut(),
    })
}

/// # Safety
/// Use the owning client and a handle for this scalar operation.
pub(super) unsafe fn action(connection: u32, selector: u32, handle: u64) {
    // SAFETY: Release and sync return no output words. The original
    // renderer ignores both status codes.
    unsafe { scalar(connection, selector, &handle, 1, null_mut(), null_mut()) };
}

/// # Safety
/// Submit the initialized job record matching the selector. Retain
/// every referenced mapping and provide one exclusive timing word.
pub(super) unsafe fn submit<J>(connection: u32, selector: u32, job: &J, elapsed: &mut u64) -> bool {
    let mut count = 1;
    // SAFETY: Both CSD and TFU requests take one fixed struct and no
    // scalar inputs. The user client returns one elapsed-time value.
    unsafe {
        method(
            connection,
            selector,
            null(),
            0,
            ptr::from_ref(job).cast(),
            size_of::<J>(),
            elapsed,
            &mut count,
            null_mut(),
            null_mut(),
        ) == 0
    }
}

/// # Safety
/// Supply a live client for a nonzero surface and writable output words
/// on success. Keep the imported surface alive through its final use.
pub(super) unsafe fn import(
    connection: u32,
    surface: u32,
    handle: *mut u32,
    address: *mut u32,
) -> bool {
    if connection == 0 || surface == 0 {
        return false;
    }
    // SAFETY: Import returns the standard three-word allocation record.
    let Some(imported) = (unsafe { buffer(connection, IMPORT, surface.into()) }) else {
        return false;
    };
    // SAFETY: Failed imports above leave both destinations unchanged.
    unsafe {
        handle.write(imported.handle);
        address.write(imported.address);
    }
    true
}

/// # Safety
/// Keep the client and any returned mapping live for the renderer's
/// lifetime. A failed allocation leaves the destination unchanged.
pub(super) unsafe fn allocate(connection: u32, output: &mut Buffer, bytes: u64) -> bool {
    // SAFETY: The fixed renderer always requests byte-sized allocations.
    let Some(mut allocated) = (unsafe { buffer(connection, CREATE, bytes) }) else {
        return false;
    };
    let mut address = 0;
    let mut size = 0;
    const COPYBACK_ANYWHERE: u32 = (3 << 8) | 1;
    // SAFETY: Only the newly allocated handle is mapped into this task.
    // A mapping failure returns that handle before propagating the error.
    unsafe {
        if map_memory(
            connection,
            allocated.handle,
            mach_task_self_,
            &mut address,
            &mut size,
            COPYBACK_ANYWHERE,
        ) != 0
        {
            action(connection, RELEASE, allocated.handle.into());
            return false;
        }
    }
    allocated.cpu = address as *mut u8;
    *output = allocated;
    true
}

/// # Safety
/// Supply a null pointer or an exclusive, 64-bit aligned mapping at
/// least as large as the buffer's declared size.
pub(super) unsafe fn upload(buffer: Buffer) -> bool {
    if buffer.cpu.is_null() || (buffer.size < pectin_fixed_code_bytes as u64) {
        return false;
    }
    let destination = buffer.cpu.cast::<u64>();
    for range in pectin_fixed_uploads {
        let first = usize::from(range.first);
        for index in first..first + usize::from(range.count) {
            // SAFETY: The linker emits only ranges inside the checked
            // image. Preserve cache-line gaps and issue one volatile store
            // for each instruction or prefetch word.
            unsafe {
                destination
                    .add(index)
                    .write_volatile(*pectin_fixed_code.add(index))
            };
        }
    }
    true
}

/// # Safety
/// Supply a fresh renderer slot, the GPU_INFO record for a nonzero client
/// and exclusive access to all returned mappings through initialization.
pub(super) unsafe fn initialize(ctx: *mut Renderer, connection: u32, info: *const Info) -> bool {
    // SAFETY: Initialize the whole output before inspecting the connection.
    // Each completed allocation stays visible if a later allocation fails.
    let ctx = unsafe {
        ctx.write(Renderer {
            connection,
            ..Renderer::default()
        });
        &mut *ctx
    };
    // SAFETY: Only a nonzero client requires a valid version and revision.
    if connection == 0 || unsafe { (*info).version != 71 || (*info).revision == 0 } {
        return false;
    }
    // SAFETY: The GPU_INFO record stays live through both checks.
    ctx.draw_index_record = unsafe { (*info).revision } >= 10;
    for (buffer, kib) in [
        (&mut ctx.programs, 64),
        (&mut ctx.tiles, 2048),
        (&mut ctx.tile_state, 256),
        (&mut ctx.binning, 1024),
        (&mut ctx.rendering, 256),
        (&mut ctx.indirect, 2048),
        (&mut ctx.vertices, 4096),
    ] {
        // SAFETY: Each slot is exclusive under the renderer initialization.
        if !unsafe { allocate(connection, buffer, kib * 1024) } {
            return false;
        }
    }
    // SAFETY: The newly allocated program mapping is exclusively writable.
    if !unsafe { upload(ctx.programs) } {
        return false;
    }
    // SAFETY: Synchronize the complete image before enabling draws.
    unsafe { action(connection, SYNC, ctx.programs.handle.into()) };
    ctx.initialized = true;
    true
}

/// # Safety
/// Supply a null or live exclusive renderer, initialized constants and
/// storage for the selected shader, one fill or three SAXPY handles, and
/// an optional writable timing word. Retain all mappings through submission.
pub(super) unsafe fn compute(
    ctx: *mut Renderer,
    saxpy: bool,
    inputs: Inputs,
    groups: u32,
    handles: *const u32,
    duration: *mut u64,
) -> bool {
    // SAFETY: A supplied renderer always has an initialized status byte.
    if ctx.is_null() || !unsafe { (*ctx).initialized } || groups == 0 {
        return false;
    }
    // SAFETY: A successful initialization prepared the entire renderer.
    let ctx = unsafe { &mut *ctx };
    let shader = if saxpy {
        pectin_fixed_saxpy
    } else {
        pectin_fixed_fill
    };
    let dispatch = Dispatch {
        base: ctx.programs.address,
        groups,
        offset: shader.offset,
        threads: shader.threads,
        single_segment: shader.single_segment,
        saxpy,
    };
    let stream = Stream {
        size: ctx.indirect.size,
        base: ctx.indirect.address,
        used: ctx.pass.indirect_bytes,
    };
    let bindings = Bindings {
        table: pectin_fixed_uniforms,
        entries: pectin_fixed_entries,
        width: ctx.pass.target.width,
        height: ctx.pass.target.height,
        cpu: ctx.indirect.cpu,
        constants: inputs.constants,
        storage: inputs.storage,
    };
    let plan = dispatch.plan(stream, |cursor| {
        // SAFETY: Synchronous compute borrows a private cursor in the
        // retained stream and the generated range for this shader.
        unsafe { bindings.write(cursor, shader.uniforms) }
    });
    if plan.inputs == 0 {
        return false;
    }
    let mut elapsed = 0;
    // SAFETY: Every input remains live through the return from IOKit.
    // Only a successful submission synchronizes the output and updates time.
    unsafe {
        action(ctx.connection, SYNC, ctx.indirect.handle.into());
        for index in 0..plan.inputs {
            let handle = *handles.add(index as usize);
            if handle != 0 {
                action(ctx.connection, SYNC, handle.into());
            }
        }
        if !submit(ctx.connection, SUBMIT_CSD, &plan.cfg, &mut elapsed) {
            return false;
        }
        if *handles != 0 {
            action(ctx.connection, SYNC, (*handles).into());
        }
        ctx.dispatches = ctx.dispatches.wrapping_add(1);
        ctx.microseconds = ctx.microseconds.wrapping_add(elapsed);
        if !duration.is_null() {
            duration.write(elapsed);
        }
    }
    true
}

/// # Safety
/// The clear path supplies a create request and a writable output slot.
// SAFETY: Sole clear allocation entry declared in fixed_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_buffer(
    connection: u32,
    selector: u32,
    value: u64,
    out: *mut Buffer,
) -> bool {
    // SAFETY: The renderer supplies the client and fixed scalar input.
    let Some(allocated) = (unsafe { buffer(connection, selector, value) }) else {
        return false;
    };
    // SAFETY: Only a successful request initializes the destination.
    unsafe { out.write(allocated) };
    true
}

/// # Safety
/// The clear path retains the supplied resource handle.
// SAFETY: Sole clear synchronization entry in fixed_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_buffer_action(connection: u32, selector: u32, handle: u64) {
    // SAFETY: The caller supplies the matching sync selector and handle.
    unsafe { action(connection, selector, handle) }
}

/// # Safety
/// Supply the live surface and two output words as required by import.
// SAFETY: Sole Metal surface import entry declared in fixed_compute.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_import(
    connection: u32,
    surface: u32,
    handle: *mut u32,
    address: *mut u32,
) -> bool {
    // SAFETY: Forward the borrowed client and result slots synchronously.
    unsafe { import(connection, surface, handle, address) }
}

/// # Safety
/// Supply the fresh renderer and client record required by initialize.
// SAFETY: Sole Metal fixed renderer initializer declared in fixed_compute.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_initialize(
    ctx: *mut Renderer,
    connection: u32,
    info: *const Info,
) -> bool {
    // SAFETY: The Metal device owns all storage and returned mappings.
    unsafe { initialize(ctx, connection, info) }
}

/// # Safety
/// Retain the renderer, selected inputs and handles through compute.
// SAFETY: Sole Metal fixed dispatch entry declared in fixed_compute.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_compute(
    ctx: *mut Renderer,
    saxpy: bool,
    inputs: Inputs,
    groups: u32,
    handles: *const u32,
    duration: *mut u64,
) -> bool {
    // SAFETY: The caller provides all storage required by this shader.
    unsafe { compute(ctx, saxpy, inputs, groups, handles, duration) }
}
