//! Preserve the offline command-list logs, bounded CLIF reads and negative decoder checks.
use super::{Buffer, Job, SubmitCl, check};
use crate::decoder::{self, Stats};
use core::ffi::{CStr, c_char, c_void};
use std::ffi::CString;
use std::io::Read;
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::vec::Vec;
use std::{println, string::String};

// SAFETY: The system FILE is owned until close. Names and labels are
// terminated and neither stdio nor the Mesa decoder retains their pointers.
unsafe extern "C" {
    fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
    fn fclose(file: *mut c_void) -> i32;
    fn perror(name: *const c_char);
    fn fputs(s: *const c_char, stream: *mut c_void) -> i32;
}

pub(crate) struct Output(*mut c_void);

impl Output {
    pub(super) fn open(dir: &Path, name: &str) -> Self {
        let path = dir.join(name);
        let bytes = path.as_os_str().as_bytes();
        let path = CString::new(&bytes[..bytes.len().min(1023)]).unwrap();
        // SAFETY: Both arguments stay valid until fopen returns. An open
        // failure preserves the original perror diagnostic and exit status.
        unsafe {
            let file = fopen(path.as_ptr(), c"w".as_ptr());
            if file.is_null() {
                perror(path.as_ptr());
                std::process::exit(2);
            }
            Self(file)
        }
    }

    pub(crate) fn raw(&self) -> *mut c_void {
        self.0
    }

    pub(crate) fn label(&self, label: &CStr) {
        // SAFETY: This object owns an open writable stream.
        unsafe { fputs(label.as_ptr(), self.0) };
    }

    /// # Safety
    /// Keep the job and all its buffers live and idle through decoding.
    pub(super) unsafe fn validate(
        &self,
        label: &CStr,
        job: &Job,
        submit: &SubmitCl,
    ) -> (u32, Stats) {
        self.label(label);
        let bos = &job.bos[..job.bo_count as usize];
        // SAFETY: The job retains its counted list and the stream is open.
        let (errors, stats) = unsafe { decoder::validate(job.dev, submit, bos, self.0) };
        check!(
            errors == 0,
            "{} has {errors} validation errors (see validate.txt)",
            label.to_string_lossy().trim()
        );
        (errors, stats)
    }

    /// # Safety
    /// Lend the idle textured quad and its live mapped buffers.
    pub(super) unsafe fn negative(&self, job: &Job, submit: &SubmitCl, texture: *mut Buffer) {
        let bos = &job.bos[..job.bo_count as usize];
        let subset: Vec<_> = bos.iter().copied().filter(|&bo| bo != texture).collect();
        self.label(c"== negative: job B without the texture BO ==\n");
        // SAFETY: The decoder checks residency before dereferencing a BO.
        let (missing, _) = unsafe { decoder::validate(job.dev, submit, &subset, self.0) };
        let mut bad = *submit;
        bad.rcl_end -= 1;
        self.label(c"== negative: truncated RCL ==\n");
        // SAFETY: Only shorten the readable RCL range by its final byte.
        let (short, _) = unsafe { decoder::validate(job.dev, &bad, bos, self.0) };
        println!(
            "negative checks: missing texture BO -> {missing} error(s), truncated RCL -> {short} error(s)"
        );
        check!(missing > 0, "validator missed a BO absent from the job");
        check!(short > 0, "validator missed a truncated RCL");
    }
}

impl Drop for Output {
    fn drop(&mut self) {
        // SAFETY: This unique stream has no users after this call.
        unsafe { fclose(self.0) };
    }
}

pub(super) fn report(what: &str, errors: u32, st: &Stats) {
    println!(
        "{what:<14} validate: {errors} error(s); BCL {} packets, RCL {} packets, tile list {} packets, {} draw(s), {} supertile(s), {} shader record(s)",
        st.bcl_packets, st.rcl_packets, st.gtl_packets, st.draws, st.supertiles, st.shader_records
    );
}

/// # Safety
/// Retain the complete idle job, submission and all BO mappings.
pub(super) unsafe fn dump(dir: &Path, name: &str, job: &Job, submit: &SubmitCl) {
    let stream = Output::open(dir, name);
    // SAFETY: The writable stream is closed after the synchronous dump.
    unsafe { decoder::dump(job, submit, stream.raw()) };
}

pub(super) fn read(dir: &Path, name: &str, capacity: u64) -> String {
    let mut buf = Vec::new();
    if let Ok(file) = std::fs::File::open(dir.join(name)) {
        let _ = file.take(capacity - 1).read_to_end(&mut buf);
    }
    let end = buf.iter().position(|&b| b == 0).unwrap_or(buf.len());
    String::from_utf8_lossy(&buf[..end]).into_owned()
}
