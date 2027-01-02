//! The compositor and compiler share a simulated V3D queue. Decode again
//! at completion to catch reuse of memory that a queued job can still read.
//! Ported from tests/graphics/test_shared_jobs.c at 4f584496.
use super::{CREATE_BUFFER, SUBMIT_CL2, SUBMIT_TFU2, WAIT_SEQNO};
use crate::abi::{Buffer, Device, SubmitCl};
use crate::decoder::{self, Stats};
use crate::iokit::{Client, GpuInfo, IO_ERROR, QueuedCl, ffi::IOKIT};
use core::ffi::c_void;
use core::ptr;
use std::boxed::Box;
use std::sync::Mutex;
use std::vec;
use std::vec::Vec;

const MAX_BOS: usize = 2048;
const MAX_JOBS: usize = 512;

// SAFETY: Darwin exports stdout as __stdoutp. The host decoder uses libc's FILE.
unsafe extern "C" {
    #[cfg_attr(target_vendor = "apple", link_name = "__stdoutp")]
    static stdout: *mut c_void;
}

struct Job {
    sequence: u64,
    submit: SubmitCl,
    stats: Stats,
}

struct Queue {
    device: *mut Device,
    buffers: Vec<*mut Buffer>,
    next_va: u32,
    jobs: Vec<Job>,
    last: u64,
    completed: u64,
    order: Vec<u8>,
    refuse: bool,
}

// SAFETY: All simulated kernel state is serialized by QUEUE. The compiler's
// device and the allocated buffers have process lifetime. The workload
// retains and freezes submitted command memory until completion.
unsafe impl Send for Queue {}

static QUEUE: Mutex<Queue> = Mutex::new(Queue {
    device: ptr::null_mut(),
    buffers: Vec::new(),
    next_va: 0x100000,
    jobs: Vec::new(),
    last: 0,
    completed: 0,
    order: Vec::new(),
    refuse: false,
});

/// # Safety
/// Install the initialized compiler device once before the first submission.
/// Retain it for the whole process. Keep pending job memory readable until wait.
pub unsafe fn bind(device: *mut c_void) {
    let mut queue = QUEUE.lock().unwrap();
    assert!(!device.is_null() && queue.device.is_null());
    queue.device = device.cast();
}

/// The two renderer devices have separate clients on the same connection.
pub fn backend() -> (*const c_void, *mut c_void) {
    let mut details = [0; 19];
    details[0] = 71;
    details[2] = 16;
    let client = Box::new(Client {
        service: 0,
        conn: 1,
        info: GpuInfo {
            ident: [
                0,
                0,
                0,
                7 << 8,
                (7 << 24) | 0x443356,
                (2 << 28) | (4 << 8) | (4 << 4) | 1,
                0,
            ],
            details,
            counters: [0; 4],
        },
        last_job_us: 0.into(),
        last_kr: 0.into(),
        last_fault: 0.into(),
        live_bos: 0.into(),
        has_v2: true,
        queued_compute: true,
        render_pending: 0.into(),
        borrowed: true,
        wait_timeout_us: 1000,
    });
    (
        ptr::from_ref(IOKIT.table).cast(),
        Box::into_raw(client).cast(),
    )
}

/// # Safety
/// Supply the compositor's live client returned by backend and a submitted
/// sequence. Keep every earlier job's memory alive through this call.
pub unsafe fn wait(client: *mut c_void, sequence: u64) -> bool {
    // SAFETY: The backend retained this client for the life of the process.
    unsafe { (*client.cast::<Client>()).wait_seqno(sequence).is_ok() }
}

pub struct Summary {
    pub draws: u32,
    pub called: u64,
    pub loads: u32,
    pub stores: u32,
    pub store_addr: [u32; 8],
    pub supertiles: u32,
}

pub fn stats(index: usize) -> Summary {
    let queue = QUEUE.lock().unwrap();
    let s = &queue.jobs[index].stats;
    Summary {
        draws: s.draws,
        called: s.called,
        loads: s.loads,
        stores: s.stores,
        store_addr: s.store_addr,
        supertiles: s.supertiles,
    }
}

pub fn count() -> usize {
    QUEUE.lock().unwrap().jobs.len()
}

pub fn last() -> u64 {
    QUEUE.lock().unwrap().last
}

pub fn refuse_next() {
    QUEUE.lock().unwrap().refuse = true;
}

pub fn take_order() -> Vec<u8> {
    core::mem::take(&mut QUEUE.lock().unwrap().order)
}

impl Queue {
    fn decode(&self, submit: &SubmitCl) -> Stats {
        assert!(!self.device.is_null());
        // SAFETY: bind retains the device. All BOs stay mapped and pending
        // job memory remains readable until wait has rechecked the job.
        let (errors, stats) =
            unsafe { decoder::validate(self.device, submit, &self.buffers, stdout) };
        assert_eq!(errors, 0);
        stats
    }

    fn create(&mut self, bytes: u32) -> [u64; 3] {
        assert!(self.buffers.len() < MAX_BOS);
        let handle = self.buffers.len() as u32 + 1;
        let size = (bytes + 0xfff) & !0xfff;
        let offset = self.next_va;
        self.next_va += size + 0x10000;
        // As in the original simulated kernel, even released BOs stay
        // available for the completion decoder. Provide calloc alignment.
        let storage = vec![0u128; size as usize / 16].leak();
        let buffer = Box::new(Buffer {
            handle,
            offset,
            size,
            map: storage.as_mut_ptr().cast(),
            ..Default::default()
        });
        self.buffers.push(Box::into_raw(buffer));
        [handle.into(), offset.into(), size.into()]
    }

    fn complete(&mut self, sequence: u64) {
        assert!((1..=self.last).contains(&sequence));
        for index in 0..self.jobs.len() {
            let job = &self.jobs[index];
            if job.sequence > self.completed && job.sequence <= sequence {
                self.jobs[index].stats = self.decode(&job.submit);
            }
        }
        self.completed = self.completed.max(sequence);
    }

    fn render(&mut self, q: &QueuedCl) -> u32 {
        assert!(self.jobs.len() < MAX_JOBS);
        if core::mem::take(&mut self.refuse) {
            return IO_ERROR;
        }
        let [bcl_start, bcl_end, rcl_start, rcl_end, qma, qms, qts] = q.cl;
        let submit = SubmitCl {
            bcl_start,
            bcl_end,
            rcl_start,
            rcl_end,
            qma,
            qms,
            qts,
            bo_handles: q.bo_handles,
            bo_handle_count: q.bo_count,
            flags: 0,
            bo_nosync_mask: 0,
            bo_upload_bytes: [0; crate::abi::MAX_JOB_BOS],
            prefer_userspace_sync: false,
        };
        let stats = self.decode(&submit);
        for (index, handle) in q.bo_handles[..q.bo_count as usize].iter().enumerate() {
            assert!(!q.bo_handles[..index].contains(handle));
        }
        self.jobs.push(Job {
            sequence: self.last + 1,
            submit,
            stats,
        });
        self.order.push(b'R');
        0
    }
}

// These Rust functions take the same argument lists as the four IOKit
// calls in sys.rs. No replacement C symbols are exported by this workload.
pub(super) unsafe fn scalar(
    _: u32,
    method: u32,
    input: *const u64,
    inputs: u32,
    output: *mut u64,
    outputs: *mut u32,
) -> i32 {
    let mut queue = QUEUE.lock().unwrap();
    match method {
        CREATE_BUFFER => {
            assert_eq!(inputs, 1);
            // SAFETY: Client::create_buffer supplies one size and three output words.
            unsafe {
                assert_eq!(*outputs, 3);
                output.cast::<[u64; 3]>().write(queue.create(*input as u32));
            }
        }
        WAIT_SEQNO => {
            assert!(inputs >= 2);
            // SAFETY: Both wait methods supply a sequence. wait_for_room
            // has no result storage. wait supplies five zeroed words.
            unsafe {
                queue.complete(*input);
                if !output.is_null() {
                    assert_eq!(*outputs, 5);
                    output.write(queue.completed);
                }
            }
        }
        _ => {}
    }
    0
}

pub(super) unsafe fn map(
    _: u32,
    handle: u32,
    _: u32,
    address: *mut u64,
    size: *mut u64,
    _: u32,
) -> i32 {
    let queue = QUEUE.lock().unwrap();
    let buffer = queue.buffers[handle as usize - 1];
    // SAFETY: create retained the BO and storage. Client::map lends both outputs.
    unsafe {
        address.write((*buffer).map as u64);
        size.write((*buffer).size.into());
    }
    0
}

pub(super) unsafe fn unmap(_: u32, _: u32, _: u32, _: u64) -> i32 {
    0
}

#[allow(clippy::too_many_arguments, reason = "matches IOConnectCallMethod")]
pub(super) unsafe fn submit(
    _: u32,
    method: u32,
    _: *const u64,
    _: u32,
    data: *const c_void,
    bytes: usize,
    output: *mut u64,
    _: *mut u32,
    _: *mut c_void,
    _: *mut usize,
) -> i32 {
    let mut queue = QUEUE.lock().unwrap();
    assert!(queue.order.len() + 1 < 4096);
    if method == SUBMIT_TFU2 {
        queue.order.push(b'T');
    } else {
        assert_eq!(method, SUBMIT_CL2);
        assert_eq!(bytes, size_of::<QueuedCl>());
        // SAFETY: Client::submit pairs this selector with a borrowed QueuedCl.
        let status = queue.render(unsafe { &*data.cast::<QueuedCl>() });
        if status != 0 {
            return status as i32;
        }
    }
    queue.last += 1;
    // SAFETY: Client::submit supplies one writable sequence number.
    unsafe { output.write(queue.last) };
    0
}
