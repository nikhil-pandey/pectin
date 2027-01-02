//! Independent expected counter bytes, trace text and truncation limits.
use super::{Buffer, Device, OFFLINE_OPS, Offline, device};
use crate::device::Counters;
use crate::job::render::Job;
use core::ffi::c_int;
use core::ptr::{self, null, null_mut};
use std::thread;

struct SharedDevice(Device);

// SAFETY: Only worker() shares the device. It never writes the device or
// its ops table. The device's BO lock serializes all backend access and
// every worker joins before the caller regains the offline allocation.
unsafe impl Sync for SharedDevice {}

impl SharedDevice {
    fn worker(&self) {
        let dev = ptr::from_ref(&self.0).cast_mut();
        for size in 1..=512 {
            // SAFETY: The allocation functions read only immutable device
            // fields and return a fresh BO owned by this worker until release.
            unsafe {
                let bo = device::allocate_buffer(dev, size, c"parallel".as_ptr(), false);
                assert!(!bo.is_null());
                assert_eq!((*bo).size, 4096);
                device::record_shadow_hit();
                device::release_buffer(dev, bo);
            }
        }
    }
}

fn parallel_allocations(gpu: &mut Offline) {
    let dev = SharedDevice(Device {
        ops: &OFFLINE_OPS,
        backend: ptr::from_mut(gpu).cast(),
        devinfo: null_mut(),
        compiler: null(),
        has_draw_index_record: false,
        shader_cache: null_mut(),
        csd_unif_bo: null_mut(),
        csd_shared_bo: null_mut(),
    });
    thread::scope(|scope| {
        for _ in 0..4 {
            scope.spawn(|| dev.worker());
        }
    });
    assert_eq!(gpu.buffers.bo_count, 0);
}

fn passes() {
    let mut bytes = [0_u8; 100];
    let mut bo = Buffer {
        surface_id: 1,
        ..Buffer::default()
    };
    // SAFETY: The job contains only plain scalars, raw pointers and their
    // arrays. Zero initializes the empty targets and empty list descriptors.
    let mut job: Job = unsafe { core::mem::zeroed() };
    job.perf_st_emit = 2;
    job.perf_st_grid = 4;
    job.rt[0].surf.bo = &mut bo;
    for (list, length) in [
        (&mut job.bcl, 16),
        (&mut job.indirect, 32),
        (&mut job.rcl, 64),
    ] {
        list.base = bytes.as_mut_ptr();
        list.next = list.base.wrapping_add(length);
    }
    // SAFETY: Each synchronous recorder borrows the live job, its first
    // target, and the three lists within bytes. The last call accepts null.
    unsafe {
        for i in 0..4 {
            job.perf_st_emit = i + 1;
            device::record_render_pass(u64::from(i + 1), ptr::from_ref(&job).cast(), i, i);
            device::record_job(u64::from(i + 5), u64::from(i), i as i32);
        }
        job.failed = true;
        device::record_render_pass(42, ptr::from_ref(&job).cast(), 1, 1);
        device::record_render_pass(43, null(), 0, 2);
    }
}

fn expected_counters() -> [u8; 632] {
    // mf_perf_counters LP64 offsets. Preserve the zero bytes between fields
    // and derive expected totals independently of the recorder methods.
    let mut expected = [0; 632];
    for (offset, value) in [
        (0, 2_u64),
        (8, 36),
        (16, 53),
        (24, 3),
        (32, 17),
        (104, 28_000),
        (120, 10_000),
        (192, 12_999),
        (208, 95),
        (272, 101),
        (288, 113),
        (296, 115),
        (304, 117),
        (320, 11),
        (336, 12),
        (352, 13),
        (360, 24),
        (376, 14),
        (384, 25),
        (400, 15),
        (408, 26),
        (424, 137),
        (448, 52_777),
        (616, 26),
        (624, 6),
    ] {
        expected[offset..offset + 8].copy_from_slice(&value.to_ne_bytes());
    }
    for (offset, values) in [
        (40, &[1_u32, 1, 1, 1, 2][..]),        // compiler
        (60, &[1, 1, 1, 1, 1, 1, 1, 2, 1, 1]), // scanout
        (112, &[3]),
        (200, &[2048, 1]),                                    // compute and shadow
        (216, &[6, 5, 4, 3, 16, 32, 64, 1, 1, 1, 10, 16, 1]), // render passes
        (280, &[1]),
        (312, &[3, 12]), // flush and sync
        (328, &[1]),
        (344, &[1]),
        (368, &[1]),
        (392, &[1]),
        (416, &[1, 1]),
        (432, &[1, 11, 10]),
        (600, &[4, 1, 1]),
    ] {
        for (slot, value) in expected[offset..]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(values)
        {
            slot.copy_from_slice(&value.to_ne_bytes());
        }
    }
    // The tie overwrites the prefix and its NUL. The higher unnamed time
    // leaves the rest of the previously truncated 63-byte name in place.
    expected[128..191]
        .copy_from_slice(b"tie\x0045678901234567890123456789012345678901234567890123456789012");
    // The seventh through ninth distinct callers do not displace earlier
    // entries. The second appearance of caller four still updates its slot.
    for (index, (caller, count, ns)) in [
        (1_u64, 1_u32, 1000_u64),
        (2, 1, 2000),
        (3, 1, 3000),
        (4, 2, 11_777),
        (5, 1, 5000),
        (6, 1, 6000),
    ]
    .into_iter()
    .enumerate()
    {
        let offset = 456 + index * 24;
        expected[offset..offset + 8].copy_from_slice(&caller.to_ne_bytes());
        expected[offset + 8..offset + 12].copy_from_slice(&count.to_ne_bytes());
        expected[offset + 16..offset + 24].copy_from_slice(&ns.to_ne_bytes());
    }
    expected
}

pub(super) fn snapshot() -> [u8; 632] {
    // SAFETY: Counters has the checked LP64 layout and explicit byte arrays
    // for all gaps. take_counters copies the entire initialized frame to
    // this exclusive and correctly aligned slot before resetting it.
    unsafe {
        let mut output = core::mem::MaybeUninit::<Counters>::uninit();
        device::take_counters(output.as_mut_ptr());
        output.as_ptr().cast::<[u8; 632]>().read()
    }
}

fn compare_trace(capacity: usize, expected: &[u8]) {
    let mut bytes = [0_u8; 8192];
    let mut wanted = [0_u8; 8192];
    wanted[..expected.len()].copy_from_slice(expected);
    assert!(capacity <= bytes.len());
    let out = if capacity == 0 {
        null_mut()
    } else {
        bytes.as_mut_ptr()
    };
    // SAFETY: The independent array has space for capacity bytes and is
    // disjoint from the trace. A zero capacity accepts null and drains it.
    assert_eq!(unsafe { device::take_trace(out, capacity) }, expected.len());
    assert_eq!(bytes, wanted);
}

pub(super) fn run(gpu: &mut Offline) {
    parallel_allocations(gpu);
    // SAFETY: The constant format contains no conversions.
    device::trace_event(|out, cap| unsafe { device::snprintf(out, cap, c"disabled".as_ptr()) });
    device::set_tracing(true);
    assert!(device::tracing());
    device::record_setup(u64::MAX, 27);
    device::record_setup(3, 9);
    device::record_compile(42, 2, true, false, false, false);
    device::record_compile(11, 12, false, false, true, true);
    device::record_compile(0, 42, true, true, true, false);
    device::record_scanout(8, -1, [3, 0, 1, 0, 1, 0, -1]);
    device::record_scanout(9, 0, [0, -2, 0, 1, 1, 1, 0]);
    device::record_compute(
        9000,
        Some(c"0123456789012345678901234567890123456789012345678901234567890123456789"),
    );
    device::record_compute(9000, Some(c"tie"));
    device::record_compute(10_000, None);
    device::record_shadow_tfu(12_999);
    device::record_shadow_miss();
    passes();
    device::record_mfws(101);
    device::record_sync(112, 113, 114, u32::MAX, 7);
    device::record_sync(1, 2, 3, 4, 5);
    for kind in 0..=5 {
        device::record_kcall(kind, u64::from(kind + 11), u64::from(kind + 22));
    }
    device::record_latency(137);
    for i in 0..=9 {
        device::record_flush(i, 1000 * i as u64, i > 0);
    }
    device::record_flush(4, 7777, true);
    assert_eq!(snapshot(), expected_counters());
    // SAFETY: A null output discards and resets the current frame.
    unsafe { device::take_counters(null_mut()) };
    assert_eq!(snapshot(), [0; 632]);
    compare_trace(8192, b"C0123456789012345678901234567890123456789012345678901234567890123456789:9 Ctie:9 C?:10 T12 F1 F2 F3 F4 F5 F6 F7 F8 F9 F7 ");
    // SAFETY: Each format receives the promoted C arguments it specifies.
    unsafe {
        for i in 0..100_u32 {
            device::trace_event(|out, cap| device::snprintf(out, cap, c"%0200u".as_ptr(), i));
        }
        // Each event contains the first 159 zeroes followed by one space.
        // The 52nd event would exceed the 8192-byte trace's strict limit.
        let mut expected = [b'0'; 51 * 160];
        for event in expected.as_chunks_mut::<160>().0 {
            event[159] = b' ';
        }
        compare_trace(8192, &expected);
        device::trace_event(|out, cap| {
            device::snprintf(
                out,
                cap,
                c"%c%c%c".as_ptr(),
                c_int::from(b'A'),
                0,
                c_int::from(b'B'),
            )
        });
        compare_trace(3, b"A\0");
        device::trace_event(|out, cap| device::snprintf(out, cap, c"discard".as_ptr()));
        compare_trace(0, b"");
        compare_trace(1, b"");
    }
    device::set_tracing(false);
}
