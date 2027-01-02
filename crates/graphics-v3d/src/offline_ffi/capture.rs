//! Record each offline submission while its control lists and texture
//! copies are live. The split-pass client owns one compiler device.
use super::{Offline, dispatch_cl};
use crate::abi::{Device, SubmitCl};
use crate::decoder::{self, Stats, output::Output};
use core::ffi::c_void;
use std::format;
use std::path::PathBuf;
use std::sync::Mutex;
use std::vec::Vec;

pub const MAX_BUFFERS: u32 = crate::abi::MAX_JOB_BOS as u32;

pub struct Record {
    pub errors: u32,
    pub draws: u32,
    pub buffers: u32,
}

pub struct Results {
    pub submissions: u32,
    pub copies: u32,
    pub attempted: usize,
    pub records: Vec<Record>,
}

struct Capture {
    device: *mut Device,
    backend: *mut Offline,
    directory: PathBuf,
    attempted: usize,
    records: Vec<Record>,
}

// SAFETY: The process retains both native objects. Offline submissions
// serialize all access to the BO table, and the mutex protects the log.
unsafe impl Send for Capture {}

static CAPTURE: Mutex<Option<Capture>> = Mutex::new(None);

/// # Safety
/// Supply the initialized compiler device and its matching offline backend.
/// Retain both objects and serialize submissions until finish returns.
pub unsafe fn begin(device: *mut c_void, backend: *mut c_void, directory: PathBuf) {
    let mut active = CAPTURE.lock().unwrap();
    assert!(active.is_none() && !device.is_null() && !backend.is_null());
    *active = Some(Capture {
        device: device.cast(),
        backend: backend.cast(),
        directory,
        attempted: 0,
        records: Vec::new(),
    });
}

/// # Safety
/// Finish all submissions and retain the compiler and backend from begin.
pub unsafe fn finish() -> Results {
    let capture = CAPTURE.lock().unwrap().take().expect("active capture");
    // SAFETY: Both counts are initialized, and no more jobs are being encoded.
    let state = unsafe { &*capture.backend };
    Results {
        submissions: state.cl_count,
        copies: state.tfu_count,
        attempted: capture.attempted,
        records: capture.records,
    }
}

/// # Safety
/// Hold the submission lock and retain the current command lists and all
/// their mapped buffers. Unused fields may still be uninitialized.
pub(super) unsafe fn submit(ctx: *mut c_void, job: *const SubmitCl) -> bool {
    let mut active = CAPTURE.lock().unwrap();
    if let Some(capture) = active.as_mut() {
        assert_eq!(ctx, capture.backend.cast());
        let index = capture.attempted;
        capture.attempted += 1;
        if index < 64 {
            let log = Output::open(&capture.directory, &format!("job{index}_validate.txt"));
            let mut stats = Stats::default();
            // SAFETY: Read only the initialized BO prefix and the submitted
            // fields. Both streams retain exclusive ownership until close.
            let record = unsafe {
                let buffers = &(*capture.backend).buffers;
                let bos = &buffers.bos[..buffers.bo_count as usize];
                let errors =
                    decoder::validate_record(capture.device, job, bos, &mut stats, log.raw());
                drop(log);
                let dump = Output::open(&capture.directory, &format!("job{index}.clif"));
                decoder::mf_clif_dump(
                    capture.device,
                    job,
                    bos.as_ptr(),
                    buffers.bo_count,
                    dump.raw(),
                    true,
                );
                Record {
                    errors,
                    draws: stats.draws,
                    buffers: (*job).bo_handle_count,
                }
            };
            capture.records.push(record);
        }
    }
    // SAFETY: The decoder has released the borrowed records. Preserve the
    // original submission and its return value even after the capture limit.
    unsafe { dispatch_cl(ctx, job) }
}
