//! Simulated user client and resident program checks from test_resources.c.
use super::*;
use crate::fixed_pass::Job;
use core::cell::Cell;
use core::sync::atomic::{AtomicPtr, Ordering::Relaxed};

#[repr(C)]
#[derive(Default)]
struct Info {
    ident: [u32; 7],
    version: u32,
    revision: u32,
    other: [u32; 17],
    counters: [u64; 4],
}

#[repr(C)]
#[derive(Default)]
struct Clear {
    commands: Buffer,
    tiles: Buffer,
    disabled: bool,
}

#[repr(C)]
struct Upload {
    first: u16,
    count: u16,
}

layout!(Info, 136, 8, version = 28, revision = 32, counters = 104);
layout!(Clear, 56, 8, tiles = 24, disabled = 48);
layout!(Upload, 4, 2, count = 2);

// SAFETY: The native adapter checks these SDK and generated table layouts.
// All borrowed storage remains owned by this single-threaded workload.
unsafe extern "C" {
    safe static pectin_test_initialize: unsafe extern "C" fn(&mut Renderer, u32, &Info) -> bool;
    safe static pectin_test_import: unsafe extern "C" fn(u32, u32, &mut u32, &mut u32) -> bool;
    safe static pectin_test_compute:
        unsafe extern "C" fn(&mut Renderer, bool, Inputs, u32, &[u32; 3], &mut u64) -> bool;
    safe static pectin_test_desktop_flush: unsafe extern "C" fn(&mut DesktopPass);
    safe static pectin_test_clear: unsafe extern "C" fn(&mut Clear, u32, Target, &mut f64) -> bool;
    safe static pectin_test_upload_programs: unsafe extern "C" fn(Buffer) -> bool;
    safe static pectin_test_uploads: &'static [Upload; 29];
    safe static pectin_test_code: *const u8;
    safe static pectin_test_code_bytes: usize;
    fn CC_SHA256(bytes: *const u8, length: u32, hash: &mut [u8; 32]) -> *mut u8;
}

#[repr(align(64))]
struct Aligned<T>(T);

#[derive(Default)]
struct Client {
    shaders: *mut [u8; 65536],
    uniforms: *mut [u8; 1024],
    allocations: Cell<u32>,
    fail_create: Cell<u32>,
    fail_map: Cell<u32>,
    freed: Cell<u32>,
    syncs: Cell<usize>,
    synced: Cell<[u32; 16]>,
    dispatch: Cell<[u32; 8]>,
    fail_dispatch: Cell<bool>,
    clear_mode: Cell<bool>,
    cleared: Cell<u32>,
    batches: Cell<u32>,
}

// The SDK calls carry only their original mach_port_t. Native calls are
// synchronous on the one thread that owns the simulated client and mappings.
static CLIENT: AtomicPtr<Client> = AtomicPtr::new(null_mut());

/// # Safety
/// Only the runner thread can borrow the active fixture. End the borrow
/// before returning to the renderer, which owns both mapped byte regions.
unsafe fn client<'a>() -> &'a Client {
    let pointer = CLIENT.load(Relaxed);
    assert!(
        !pointer.is_null(),
        "unexpected IOKit request outside the resource workload"
    );
    // SAFETY: The runner retains its stack frame until all calls complete.
    unsafe { &*pointer }
}

/// # Safety
/// The renderer lends one scalar input and, for create or import, a count
/// and three writable output words until this synchronous method returns.
// SAFETY: The test-only IOKit declaration in fixed.c checks this prototype.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_scalar(
    _: u32,
    method: u32,
    input: &u64,
    n: u32,
    output: *mut [u64; 3],
    count: *mut u32,
) -> i32 {
    // SAFETY: Only the native renderer calls this mock on the runner thread.
    let client = unsafe { client() };
    assert_eq!(n, 1);
    match method {
        2 => {
            let allocation = client.allocations.get() as usize;
            let kib = if client.clear_mode.get() {
                [64, 256, 256][allocation]
            } else {
                [64, 2048, 256, 1024, 256, 2048, 4096][allocation]
            };
            assert_eq!(*input, kib * 1024);
            // SAFETY: The create method requires a three-word output.
            assert_eq!(unsafe { *count }, 3);
            let handle = client.allocations.get() + 1;
            client.allocations.set(handle);
            if handle == client.fail_create.get() {
                return -1;
            }
            let handle = u64::from(handle);
            // SAFETY: The checked output covers all three returned words.
            unsafe { output.write([handle, handle << 24, *input]) };
        }
        3 => client.freed.set(*input as u32),
        7 => {
            let index = client.syncs.get();
            let mut synced = client.synced.get();
            synced[index] = *input as u32;
            client.synced.set(synced);
            client.syncs.set(index + 1);
        }
        8 => {
            // SAFETY: The import method supplies the same output as create.
            unsafe {
                assert_eq!(*count, 3);
                output.write([51, 0x5000000, 4096]);
            }
            if *input != 15 {
                return -1;
            }
        }
        _ => panic!("unexpected scalar method {method}"),
    }
    0
}

/// # Safety
/// Lend a writable Mach address word. The native renderer may use the
/// selected mapping until the runner removes the simulated client.
// SAFETY: This definition is private to the IOKit interposition in fixed.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_map(
    _: u32,
    handle: u32,
    _: u32,
    address: &mut u64,
    _: *mut u64,
    flags: u32,
) -> i32 {
    // SAFETY: The renderer maps only within the runner's lifetime.
    let client = unsafe { client() };
    assert_eq!(flags, if client.clear_mode.get() { 1 } else { 0x301 });
    *address = if handle == 1 {
        client.shaders as u64
    } else {
        client.uniforms as u64
    };
    -i32::from(handle == client.fail_map.get())
}

/// # Safety
/// Supply the selector's initialized native record and separate time and
/// count words. No renderer writes may overlap the borrowed input.
// SAFETY: The native adapter uses the SDK's IOConnectCallMethod signature.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_method(
    _: u32,
    selector: u32,
    _: *const u64,
    _: u32,
    input: *const c_void,
    size: usize,
    time: &mut u64,
    count: &u32,
    _: *mut c_void,
    _: *mut usize,
) -> i32 {
    // SAFETY: Only this thread may submit to the simulated client.
    let client = unsafe { client() };
    assert_eq!(*count, 1);
    match selector {
        11 => {
            assert_eq!(size, size_of::<Batch>());
            // SAFETY: The renderer lends a complete PectinClBatch.
            let batch = unsafe { &*input.cast::<Batch>() };
            let index = client.batches.get();
            assert_eq!(batch.post_sync_count, 1);
            assert_eq!(batch.post_sync_handles[0], if index < 2 { 10 } else { 11 });
            assert_eq!(
                batch.pre_sync_count,
                match index {
                    0 => 28,
                    1 => 5,
                    _ => 6,
                }
            );
            *time = 17;
            client.batches.set(index + 1);
        }
        5 => {
            assert!(client.clear_mode.get());
            assert_eq!(size, size_of::<Job>());
            // SAFETY: The clear submits its complete CL and the retained
            // command mapping is idle until this method returns.
            let (job, bytes) = unsafe { (&*input.cast::<Job>(), &*client.shaders) };
            assert_eq!(
                (job.bcl_start, job.bcl_end, job.qma, job.qms, job.qts),
                (0, 0, 0, 0, 0)
            );
            assert_eq!(job.rcl_start, 0x1000100);
            assert!(job.rcl_end > job.rcl_start);
            assert_eq!(bytes[(job.rcl_end - 0x1000000 - 1) as usize], 13);
            assert_eq!(bytes[..3], [125, 26, 29]);
            assert_eq!((bytes[256], bytes[270], bytes[273]), (121, 0x11, 0x44));
            client.cleared.set(client.cleared.get() + 1);
            *time = 250000;
        }
        6 => {
            assert_eq!(size, size_of::<[u32; 8]>());
            // SAFETY: A CSD submission consists of eight initialized words.
            client
                .dispatch
                .set(unsafe { input.cast::<[u32; 8]>().read() });
            *time = 9;
        }
        _ => panic!("unexpected job method {selector}"),
    }
    -i32::from(client.fail_dispatch.get())
}

fn verify_upload(shaders: &[u8; 65536]) {
    // SAFETY: The generated static program table and its byte count come
    // from the same translation unit and remain immutable for process life.
    let code = unsafe { core::slice::from_raw_parts(pectin_test_code, pectin_test_code_bytes) };
    let mut end: usize = 0;
    for range in pectin_test_uploads {
        let start = usize::from(range.first) * 8;
        assert_eq!(start, end.next_multiple_of(64));
        assert!(shaders[end..start].iter().all(|&b| b == 0xcd));
        end = start + usize::from(range.count) * 8;
        assert!(end <= shaders.len() && end >= start + 16);
        assert_eq!(shaders[start..end], code[start..end]);
        assert_eq!(shaders[end - 16..end], [0; 16]);
    }
    assert_eq!(end, code.len());
    let mut before = Aligned([0xab; 65536]);
    let buffer = Buffer {
        cpu: before.0.as_mut_ptr(),
        size: (end - 1) as u64,
        ..Buffer::default()
    };
    // SAFETY: The aligned mapping covers the advertised short byte count.
    assert!(!unsafe { pectin_test_upload_programs(buffer) });
    assert!(before.0[..end].iter().all(|&b| b == 0xab));
}

fn fingerprint(bytes: &[u8], expected: &[u8; 64]) {
    let mut digest = [0; 32];
    // SAFETY: CommonCrypto synchronously reads this prefix and writes the
    // fixed 32-byte digest. Both inputs fit CC_LONG.
    unsafe { CC_SHA256(bytes.as_ptr(), bytes.len() as u32, &mut digest) };
    let digits = b"0123456789abcdef";
    let mut hex = [0; 64];
    for (index, byte) in digest.into_iter().enumerate() {
        hex[index * 2] = digits[usize::from(byte >> 4)];
        hex[index * 2 + 1] = digits[usize::from(byte & 15)];
    }
    assert_eq!(&hex, expected);
}

fn pipelines(mut ctx: Renderer, shaders: &[u8; 65536]) {
    let mut streams = Aligned([[0x55u8; 2048]; 9]);
    let values: [u32; 44] = core::array::from_fn(|i| 1001 + i as u32);
    for (index, stream) in streams.0.iter_mut().enumerate() {
        let mesh = index >= 6;
        let (bin, indirect) = stream.split_at_mut(1024);
        ctx.binning = Buffer {
            handle: 4,
            address: 0x4000000,
            size: 1024,
            cpu: bin.as_mut_ptr(),
        };
        ctx.indirect = Buffer {
            handle: 6,
            address: 0x6000000,
            size: 1024,
            cpu: indirect.as_mut_ptr(),
        };
        let target = Target {
            address: 0x9000000,
            handle: 10,
            width: 1920,
            height: 1080,
            pitch: 7680,
            clear: 0,
            load: true,
            depth: mesh,
        };
        let draw = Draw {
            pipe: index as i32,
            layout: if mesh { &pectin_mesh } else { &pectin_quad },
            vertex: 0x7000100,
            limit: 6,
            count: 6,
            blend: (index % 3) as i32,
            cull: index % 2 == 1,
            depth: mesh,
            write_depth: mesh,
            bindings: Inputs {
                constants: values.as_ptr(),
                storage: [0xa000000, 0xb000000, 0xc000000],
            },
            ..Draw::default()
        };
        // SAFETY: Each pipeline owns a distinct aligned pair of 1 KiB
        // streams. The immutable input words span every generated program.
        unsafe {
            assert!(pectin_test_begin_pass(&mut ctx, target));
            assert_ne!(pectin_test_draw(&mut ctx, draw), 0);
        }
    }
    fingerprint(
        shaders,
        b"694e99a8ab65de7f940e4a299fce03b227edf0b8334cae61e52e0df4a8f5a281",
    );
    fingerprint(
        streams.0.as_flattened(),
        b"7b37427335f1532d2767b61fee428cf7076ac3d1ee84ea68efa3d283913f3fc6",
    );
}

fn desktop(mut ctx: Renderer, client: &Client) {
    let mut buffers = Aligned([[0u8; 32768]; 4]);
    let mapped = [
        &mut ctx.binning,
        &mut ctx.rendering,
        &mut ctx.indirect,
        &mut ctx.vertices,
    ];
    for (buffer, mapping) in mapped.into_iter().zip(&mut buffers.0) {
        buffer.cpu = mapping.as_mut_ptr();
        buffer.size = mapping.len() as u64;
    }
    client.fail_dispatch.set(false);
    let mut pass = DesktopPass {
        engine: &raw mut ctx,
        ..DesktopPass::default()
    };
    let target = Bitmap {
        base: null_mut(),
        format: 80,
        pitch: 7680,
        width: 1920,
        height: 1080,
        length: 0,
    };
    let area = || Layer {
        x: 0,
        y: 0,
        width: target.width,
        height: target.height,
    };
    let clip = |left| Clip {
        left,
        top: 0,
        right: target.width,
        bottom: target.height,
    };
    let mut input = DesktopInput::default();
    let alpha = Coverage {
        base: null(),
        pitch: 0,
        length: 0,
    };
    // SAFETY: The desktop planner borrows no pixels. The pass and four
    // separate mappings stay live through the final synchronous flush.
    unsafe {
        assert!(pectin_test_desktop_input(
            &mut input,
            target,
            alpha,
            target,
            area()
        ));
        for i in 0..25 {
            assert!(pectin_test_desktop_draw(
                &mut pass,
                target,
                0x9000000,
                10,
                &input,
                0xa000000,
                20 + i,
                area(),
                clip(0)
            ));
            assert!(pass.active && ctx.pass.active && !ctx.pass.target.load);
            assert_eq!(client.batches.get(), i / 24);
        }
        assert_eq!((ctx.pass.draws, pass.elapsed), (1, 17));
        assert!(pectin_test_desktop_draw(
            &mut pass,
            target,
            0xb000000,
            11,
            &input,
            0xa000000,
            20,
            area(),
            clip(1)
        ));
        assert!(ctx.pass.target.load);
        assert_eq!((client.batches.get(), pass.elapsed), (2, 34));
        client.fail_dispatch.set(true);
        pectin_test_desktop_flush(&mut pass);
    }
    assert_eq!((client.batches.get(), pass.elapsed), (3, 34));
    assert!(!ctx.pass.active && !pass.active);
}

fn clear(client: &Client) {
    let mut state = Clear::default();
    client.clear_mode.set(true);
    client.fail_dispatch.set(false);
    client.allocations.set(0);
    client.syncs.set(0);
    client.cleared.set(0);
    client.fail_create.set(2);
    let output = Target {
        address: 0x700000,
        handle: 42,
        width: 640,
        height: 480,
        pitch: 2560,
        clear: 0x44332211,
        load: false,
        depth: false,
    };
    let mut seconds = 1.0;
    // SAFETY: The active client retains the command buffer between calls.
    // No GPU accesses these buffers and the timer word is independent.
    unsafe {
        assert!(!pectin_test_clear(&mut state, 1, output, &mut seconds));
        assert_eq!(
            (client.cleared.get(), client.syncs.get(), seconds),
            (0, 0, 1.0)
        );
        assert!(pectin_test_clear(&mut state, 1, output, &mut seconds));
        assert_eq!(client.syncs.get(), 2);
        assert_eq!(client.synced.get()[..2], [1, 42]);
        assert_eq!(seconds, 1.25);
        assert_eq!(
            (
                client.allocations.get(),
                state.tiles.handle,
                client.cleared.get()
            ),
            (3, 3, 1)
        );
        client.fail_dispatch.set(true);
        assert!(!pectin_test_clear(&mut state, 1, output, &mut seconds));
        assert!(state.disabled);
        assert_eq!(
            (seconds, client.syncs.get(), client.synced.get()[2]),
            (1.25, 3, 1)
        );
        assert!(!pectin_test_clear(&mut state, 1, output, &mut seconds));
    }
    assert_eq!(
        (
            client.syncs.get(),
            client.cleared.get(),
            client.allocations.get()
        ),
        (3, 2, 3)
    );
}

fn compute(ctx: &mut Renderer, client: &Client) {
    let (mut handle, mut address) = (0, 0);
    // SAFETY: The import results are separate words on the runner's stack.
    unsafe {
        assert!(!pectin_test_import(1, 16, &mut handle, &mut address));
        assert_eq!((handle, address), (0, 0));
        assert!(pectin_test_import(1, 15, &mut handle, &mut address));
        assert_eq!((handle, address), (51, 0x5000000));
    }
    ctx.indirect.size = 1024;
    ctx.pass.indirect_bytes = 900;
    let constants = [13, 17];
    let handles = [11, 12, 13];
    let inputs = Inputs {
        constants: constants.as_ptr(),
        storage: [0x3000, 0x4000, 0x5000],
    };
    let mut time = 0;
    // SAFETY: Both selected constants, all three handles and the mapped
    // 1 KiB indirect stream stay live through the synchronous dispatch.
    assert!(unsafe { pectin_test_compute(ctx, true, inputs, 8, &handles, &mut time) });
    assert_eq!(
        (
            time,
            ctx.dispatches,
            ctx.microseconds,
            ctx.pass.indirect_bytes
        ),
        (9, 1, 9, 900)
    );
    assert_eq!(client.syncs.get(), 6);
    assert_eq!(client.synced.get()[..6], [1, 6, 11, 12, 13, 11]);
    assert_eq!(
        client.dispatch.get(),
        [
            0x80000, 0x10000, 0x10000, 0x04f03140, 32, 0x1002a01, 0x6000000, 0
        ]
    );
    ctx.pass.indirect_bytes = 128;
    client.fail_dispatch.set(true);
    time = 0;
    // SAFETY: The same buffers remain live with a new starting cursor.
    assert!(!unsafe { pectin_test_compute(ctx, false, inputs, 1, &handles, &mut time) });
    assert_eq!(client.syncs.get(), 8);
    assert_eq!(client.synced.get()[6..8], [6, 11]);
    assert_eq!(client.dispatch.get()[5..7], [0x1002b41, 0x6000080]);
    assert_eq!(
        (
            time,
            ctx.dispatches,
            ctx.microseconds,
            ctx.pass.indirect_bytes
        ),
        (0, 1, 9, 128)
    );
}

pub(super) fn run() {
    let mut shaders = Aligned([0u8; 65536]);
    let mut uniforms = Aligned([0u8; 1024]);
    let client = Client {
        shaders: &raw mut shaders.0,
        uniforms: &raw mut uniforms.0,
        ..Client::default()
    };
    CLIENT.store(core::ptr::from_ref(&client).cast_mut(), Relaxed);
    let mut ctx = Renderer::default();
    let mut info = Info {
        version: 71,
        ..Info::default()
    };
    // SAFETY: All callbacks are synchronous. The active client lends a
    // 64 KiB resident mapping and a 1 KiB indirect region. The renderer
    // accesses only those bytes until the desktop test installs new buffers.
    unsafe {
        assert!(!pectin_test_initialize(&mut ctx, 1, &info));
        assert_eq!(client.allocations.get(), 0);
        info.revision = 7;
        assert!(!pectin_test_initialize(&mut ctx, 0, &info));
        assert!(!ctx.initialized);
        assert_eq!(client.allocations.get(), 0);
        for i in 1..=7 {
            client.allocations.set(0);
            client.freed.set(0);
            client.fail_map.set(0);
            client.fail_create.set(i);
            assert!(!pectin_test_initialize(&mut ctx, 1, &info));
            assert!(!ctx.initialized);
            assert_eq!((client.allocations.get(), client.freed.get()), (i, 0));
            client.fail_create.set(0);
            client.allocations.set(0);
            client.fail_map.set(i);
            assert!(!pectin_test_initialize(&mut ctx, 1, &info));
            assert!(!ctx.initialized);
            assert_eq!((client.allocations.get(), client.freed.get()), (i, i));
        }
        client.fail_map.set(0);
        client.allocations.set(0);
        (*client.shaders).fill(0xcd);
        assert!(pectin_test_initialize(&mut ctx, 1, &info));
    }
    assert!(ctx.initialized);
    assert_eq!(client.allocations.get(), 7);
    assert_eq!((client.syncs.get(), client.synced.get()[0]), (1, 1));
    pipelines(ctx, &shaders.0);
    verify_upload(&shaders.0);
    compute(&mut ctx, &client);
    desktop(ctx, &client);
    clear(&client);
    CLIENT.store(null_mut(), Relaxed);
    report(
        c"PASS V3D clears, mappings, shader uploads, imports, compute dispatch and synchronization",
    );
}
