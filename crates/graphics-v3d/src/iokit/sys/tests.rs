// Port of tests/graphics/test_queue.c at 8b9bac3b. Keep the kernel script
// independent of the client's method numbers and return codes.
use super::super::{Client, GpuInfo, QueuedCl, QueuedTfu, ffi::note_write};
use super::with_writes;
use crate::abi::{SubmitCl, SubmitTfu};
use core::ffi::c_void;
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};
use std::string::String;
use std::sync::{LazyLock, Mutex, MutexGuard};
use std::thread;

// IOKit/IOReturn.h and drivers/gpu/jobs.h.
const IO_ERROR: u32 = 0xe000_02ca;
const BUSY: u32 = 0xe000_02d5;
const TIMEOUT: u32 = 0xe000_02d6;
const ABORTED: u32 = 0xe000_02eb;
const FAULT_PAGE: u32 = 2;
const FAULT_OTHER: u32 = 4;

static CLIENT: Client = Client {
    service: 0,
    conn: 1,
    info: GpuInfo {
        ident: [0; 7],
        details: [0; 19],
        counters: [0; 4],
    },
    last_job_us: AtomicU64::new(0),
    last_kr: AtomicU32::new(0),
    last_fault: AtomicU32::new(0),
    live_bos: AtomicU32::new(0),
    has_v2: true,
    queued_compute: true,
    render_pending: AtomicU32::new(0),
    borrowed: false,
    wait_timeout_us: 1000,
};

#[derive(Default)]
struct Kernel {
    calls: String,
    submitted: u64,
    waited: u64,
    wait_result: u32,
    completed: u64,
    last_failed: u64,
    fault_word: u64,
    busy: u32,
    overlap: bool,
    job: Option<QueuedCl>,
}

fn kernel() -> MutexGuard<'static, Kernel> {
    static KERNEL: LazyLock<Mutex<Kernel>> = LazyLock::new(Mutex::default);
    KERNEL.lock().unwrap()
}

// Inspecting the TFU callback keeps the whole native backend table live.
// The scripted kernel must never create or retire a real Mach mapping.
impl Client {
    /// # Safety
    /// The queue fixture has no real buffer handles.
    pub(in crate::iokit) unsafe fn map(&self, _: u32, _: u32) -> Result<*mut c_void, u32> {
        panic!("unexpected buffer mapping")
    }

    /// # Safety
    /// The queue fixture owns no real mappings.
    pub(in crate::iokit) unsafe fn unmap(&self, _: u32, _: *mut c_void) {
        panic!("unexpected buffer unmapping")
    }
}

/// # Safety
/// Supply a complete, aligned job matching the selector and a writable
/// scalar result, as in Client::submit.
#[allow(clippy::too_many_arguments, reason = "matches IOConnectCallMethod")]
pub(super) unsafe fn call_method(
    _conn: u32,
    method: u32,
    _input: *const u64,
    _inputs: u32,
    data: *const c_void,
    bytes: usize,
    output: *mut u64,
    _outputs: *mut u32,
    _reply: *mut c_void,
    _capacity: *mut usize,
) -> i32 {
    let mut k = kernel();
    k.calls.push(match method {
        12 => 'R',
        13 => 'T',
        4 => 't',
        _ => '?',
    });
    if k.busy != 0 {
        k.busy -= 1;
        return BUSY as i32;
    }
    if method == 12 {
        assert_eq!(bytes, 548);
        // SAFETY: The submitter lends a complete aligned PectinQueuedCl.
        // All fields are integers and the copy owns no resources.
        k.job = Some(unsafe { data.cast::<QueuedCl>().read() });
    }
    if method == 13 {
        assert_eq!(bytes, 312);
        // SAFETY: The submitter lends a complete aligned PectinQueuedTfu.
        let job = unsafe { &*data.cast::<QueuedTfu>() };
        assert_eq!(job.bo_count, 2);
        assert_eq!(&job.bo_handles[..2], &[8, 7]);
        assert_eq!((job.tfu[1], job.tfu[5], job.flags), (0x1000, 0x2000, 0));
    }
    let result = if method == 4 {
        5
    } else {
        k.submitted += 1;
        k.submitted
    };
    // SAFETY: Client::submit supplies a separate output word.
    unsafe { output.write(result) };
    0
}

/// # Safety
/// Supply the scalar inputs and writable output words for each selector
/// as in Client::scalar. A wait for queue room has no output.
pub(super) unsafe fn call_scalar_method(
    _conn: u32,
    method: u32,
    input: *const u64,
    inputs: u32,
    output: *mut u64,
    outputs: *mut u32,
) -> i32 {
    let mut k = kernel();
    k.calls.push(match method {
        14 => 'W',
        7 => 'S',
        15 => 'Q',
        _ => '?',
    });
    if method == 15 {
        if k.overlap {
            // A display wait times out during the writer's fault lookup.
            // Release the script lock for that thread and join before replying.
            k.wait_result = TIMEOUT;
            drop(k);
            thread::spawn(|| {
                let error = CLIENT.wait_seqno(1201).err().unwrap();
                assert_eq!(error.fault, FAULT_OTHER);
            })
            .join()
            .unwrap();
            k = kernel();
        }
        // SAFETY: QUERY_QUEUE lends the count and at least three words.
        unsafe {
            assert!(*outputs >= 3);
            output.write(k.completed);
            output.add(1).write(k.submitted);
            output.add(2).write(k.last_failed);
            if *outputs > 6 {
                output.add(6).write(k.fault_word);
            }
        }
        return 0;
    }
    if method != 14 {
        return 0;
    }
    assert!(inputs > 0);
    // SAFETY: The wait request starts with a sequence number.
    k.waited = unsafe { input.read() };
    if k.wait_result == 0 && !output.is_null() {
        // SAFETY: A wait with results lends the count and at least three words.
        unsafe {
            assert!(*outputs >= 3);
            output.write(k.completed);
            output.add(2).write(k.last_failed);
        }
    }
    k.wait_result as i32
}

fn render_job(handle: u32, clean: bool) -> SubmitCl {
    let mut handles = [0; 64];
    handles[0] = handle;
    SubmitCl {
        bcl_start: 0,
        bcl_end: 0,
        rcl_start: 0,
        rcl_end: 0,
        qma: 0,
        qms: 0,
        qts: 0,
        flags: 0,
        bo_handles: handles,
        bo_handle_count: 1,
        bo_nosync_mask: u64::from(clean),
        bo_upload_bytes: [0; 64],
        prefer_userspace_sync: true,
    }
}

fn render(handle: u32, clean: bool) -> u64 {
    kernel().calls.clear();
    CLIENT.submit_cl_async(&render_job(handle, clean), &mut false)
}

#[test]
fn queued_jobs_and_cpu_waits() {
    let copy = SubmitTfu {
        icfg: 0,
        iia: 0x1000,
        iis: 0,
        ica: 0,
        iua: 0,
        ioa: 0x2000,
        ios: 0,
        coef: [0; 4],
        v71_ioc: 0,
        bo_handles: [8, 7, 0, 0],
        bo_pre_nosync_mask: 3,
        bo_post_nosync_mask: 3,
    };
    let seq = render(7, true);
    assert_eq!(seq, 1);
    assert_eq!(kernel().calls, "R");
    note_write(7, seq);
    kernel().calls.clear();
    assert_eq!(CLIENT.submit_tfu_async(&copy), 2);
    assert_eq!(kernel().calls, "T");
    assert_eq!(render(8, true), 3);
    assert_eq!(kernel().calls, "R");

    // CPU access waits for the copy once. Earlier writes have also finished.
    assert_eq!(render(8, false), 4);
    assert_eq!(kernel().calls, "WR");
    assert_eq!(kernel().waited, 2);
    {
        let k = kernel();
        let job = k.job.as_ref().unwrap();
        assert_eq!(job.flags, 2); // PECTIN_JOB_SYNC_WRITTEN
        assert_eq!(&job.sync_bytes[..2], &[u32::MAX, 0]);
    }
    assert_eq!(render(8, false), 5);
    assert_eq!(kernel().calls, "R");
    assert_eq!(render(7, false), 6);
    assert_eq!(kernel().calls, "R");

    // Uploads sync only the written prefix. A CPU-readable target syncs
    // on both sides of the job.
    let mut upload = render_job(20, false);
    upload.bo_handles[..3].copy_from_slice(&[20, 21, 22]);
    upload.bo_handle_count = 3;
    upload.bo_nosync_mask = 4;
    upload.bo_upload_bytes[0] = 100;
    let mut post = false;
    kernel().calls.clear();
    let seq = CLIENT.submit_cl_async(&upload, &mut post);
    assert_eq!(seq, 7);
    assert!(post);
    assert_eq!(kernel().calls, "R");
    {
        let k = kernel();
        let job = k.job.as_ref().unwrap();
        assert_eq!(job.bo_count, 3);
        assert_eq!(&job.sync_bytes[..3], &[100, u32::MAX, 0]);
    }
    assert!(CLIENT.finish_cl(&upload, seq, post));
    assert_eq!(kernel().calls, "RWS");

    note_write(7, 8);
    kernel().calls.clear();
    super::super::ffi::check_tfu_callback();
    assert!(CLIENT.submit_tfu(&copy));
    assert_eq!(kernel().calls, "Wt");
    assert_eq!(kernel().waited, 8);
    let mapped = SubmitTfu {
        bo_post_nosync_mask: 2,
        ..copy
    };
    kernel().calls.clear();
    assert_eq!(CLIENT.submit_tfu_async(&mapped), 0);
    assert!(kernel().calls.is_empty());

    note_write(9, 9);
    kernel().wait_result = IO_ERROR;
    assert!(CLIENT.wait_writer(9));
    kernel().wait_result = TIMEOUT;
    assert!(!CLIENT.wait_writer(9));
    assert_eq!(render(9, false), 0);
    assert_eq!(kernel().calls, "W");
    kernel().wait_result = 0;
    assert!(CLIENT.wait_writer(9));

    // The first wait covers writers evicted from the fixed-size table.
    for i in 100..200 {
        note_write(i, u64::from(i));
    }
    assert!(CLIENT.wait_writer(100));
    assert_eq!(kernel().waited, 135);
    assert!(CLIENT.wait_writer(199));
    assert_eq!(kernel().waited, 199);
    kernel().calls.clear();
    assert!(CLIENT.wait_writer(150));
    assert!(kernel().calls.is_empty());
    assert_eq!(with_writes(|writes| writes.count), 0);

    // A full queue waits for half its jobs, including other clients' jobs.
    kernel().submitted = 1000;
    kernel().completed = 900;
    kernel().busy = 1;
    assert_eq!(render(7, true), 1001);
    assert_eq!(kernel().calls, "RQWR");
    assert_eq!(kernel().waited, 950);
    kernel().busy = 3;
    assert_eq!(render(7, true), 1002);
    assert_eq!(kernel().calls, "RQWRQWRQWR");
    assert_eq!(kernel().waited, 951);
    kernel().busy = 1;
    kernel().wait_result = IO_ERROR;
    assert_eq!(render(7, true), 1003);
    assert_eq!(kernel().calls, "RQWR");
    kernel().wait_result = 0;
    {
        let mut k = kernel();
        k.completed = k.submitted;
    }
    kernel().busy = 1;
    assert_eq!(render(7, true), 1004);
    assert_eq!(kernel().calls, "RQR");
    kernel().busy = 1;
    kernel().wait_result = TIMEOUT;
    assert_eq!(render(7, true), 0);
    assert_eq!(kernel().calls, "RQW");
    assert_eq!(CLIENT.last_kr.load(Relaxed), BUSY);
    kernel().wait_result = 0;
    kernel().busy = 0;

    // A single reply covers successes after the most recent failure.
    kernel().completed = 1100;
    kernel().last_failed = 1050;
    kernel().calls.clear();
    assert!(CLIENT.wait_seqno(1060).is_ok());
    assert_eq!(kernel().calls, "W");
    assert!(CLIENT.wait_seqno(1051).is_ok());
    assert!(CLIENT.wait_seqno(1100).is_ok());
    assert_eq!(kernel().calls, "W");
    assert!(CLIENT.wait_seqno(1050).is_err());
    assert_eq!(kernel().calls, "WWQ");
    assert_eq!(kernel().waited, 1050);
    assert_eq!(CLIENT.last_fault.load(Relaxed), FAULT_OTHER);
    kernel().fault_word = FAULT_PAGE.into();
    kernel().calls.clear();
    assert!(CLIENT.wait_seqno(1050).is_err());
    assert_eq!(kernel().calls, "WQ");
    assert_eq!(CLIENT.last_fault.load(Relaxed), FAULT_PAGE);
    kernel().fault_word = 0;
    kernel().calls = String::from("WWQ");
    assert!(CLIENT.wait_seqno(1049).is_ok());
    assert_eq!(kernel().calls, "WWQW");
    assert!(CLIENT.wait_seqno(1101).is_ok());
    assert_eq!(kernel().calls, "WWQWW");

    // A timed-out job may have been cancelled without a queue failure.
    kernel().wait_result = TIMEOUT;
    assert!(CLIENT.wait_seqno(1110).is_err());
    assert_eq!(kernel().calls, "WWQWWW");
    kernel().wait_result = 0;
    kernel().completed = 1120;
    assert!(CLIENT.wait_seqno(1115).is_ok());
    assert!(CLIENT.wait_seqno(1120).is_ok());
    assert_eq!(kernel().calls, "WWQWWWW");
    kernel().wait_result = ABORTED;
    assert!(CLIENT.wait_seqno(1110).is_err());
    assert_eq!(kernel().waited, 1110);

    // A timeout on another job must not make a failed writer look live.
    kernel().calls.clear();
    kernel().last_failed = 1200;
    kernel().fault_word = FAULT_PAGE.into();
    kernel().wait_result = IO_ERROR;
    kernel().overlap = true;
    note_write(20, 1200);
    assert!(CLIENT.wait_writer(20));
    assert_eq!(kernel().calls, "WQW");
    assert_eq!(kernel().waited, 1201);
    assert_eq!(CLIENT.last_fault.load(Relaxed), FAULT_PAGE);
}
