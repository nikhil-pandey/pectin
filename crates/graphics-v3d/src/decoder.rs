//! Borrowed command lists for the independent Mesa decoder in tests/graphics.
#![allow(
    unsafe_code,
    reason = "The native decoder reads live command streams and writes to FILE"
)]

use crate::abi::{Buffer, Device, SubmitCl};
use core::ffi::c_void;
use core::mem::offset_of;
use pectin_graphics_layout::image::{Block, block, format::ASTC_4X4};

// mf_cl_stats in graphics/v3d/mfv3d.h. The command-list fixture checks
// these offsets and the tail of the record against the native header.
#[repr(C)]
#[derive(Default)]
pub(crate) struct Stats {
    pub bcl_packets: u32,
    pub rcl_packets: u32,
    pub gtl_packets: u32,
    pub draws: u32,
    pub supertiles: u32,
    pub shader_records: u32,
    pub gs_records: u32,
    pub(crate) called: u64,
    errors: u32,
    pub samplers: u32,
    pub sampler_min_lod: f32,
    pub sampler_max_lod: f32,
    pub sampler_aniso: bool,
    pub sampler_max_aniso: u32,
    pub(crate) depth_bounds_draws: u32,
    pub(crate) depth_bounds_min: f32,
    pub(crate) depth_bounds_max: f32,
    pub(crate) loads: u32,
    pub(crate) stores: u32,
    pub(crate) load_addr: [u32; 8],
    pub(crate) store_addr: [u32; 8],
}

const _: () = {
    assert!(size_of::<Stats>() == 152 && align_of::<Stats>() == 8);
    assert!(offset_of!(Stats, called) == 32 && offset_of!(Stats, samplers) == 44);
    assert!(offset_of!(Stats, sampler_max_aniso) == 60 && offset_of!(Stats, load_addr) == 84);
    assert!(offset_of!(Stats, depth_bounds_draws) == 64);
    assert!(offset_of!(Stats, depth_bounds_min) == 68 && offset_of!(Stats, depth_bounds_max) == 72);
};

// SAFETY: Both functions borrow initialized command records for one call.
// The validator accepts the ASTC block table directly, avoiding a callback
// through the legacy format query. Only the statistics and FILE are outputs.
unsafe extern "C" {
    fn pectin_validate_submit(
        dev: *mut Device,
        submit: *const SubmitCl,
        bos: *const *mut Buffer,
        count: u32,
        stats: *mut Stats,
        log: *mut c_void,
        astc: &[Block; 14],
    ) -> u32;
    #[cfg(any(native_command_list, native_capture, feature = "diagnostic"))]
    pub(crate) fn mf_clif_dump(
        dev: *mut Device,
        submit: *const SubmitCl,
        bos: *const *mut Buffer,
        count: u32,
        out: *mut c_void,
        pretty: bool,
    );
}

/// # Safety
/// Retain the device, each listed buffer and its mapping until return. Lend
/// the submitted fields of the idle job, and writable statistics and FILE
/// storage or null. Unused submission slots may be uninitialized.
pub(crate) unsafe fn validate_record(
    dev: *mut Device,
    submit: *const SubmitCl,
    bos: &[*mut Buffer],
    stats: *mut Stats,
    log: *mut c_void,
) -> u32 {
    let astc = core::array::from_fn(|i| block(ASTC_4X4 + i as u32));
    // SAFETY: The count is the exact length of the caller's live buffer slice.
    unsafe {
        pectin_validate_submit(
            dev,
            submit,
            bos.as_ptr(),
            bos.len() as u32,
            stats,
            log,
            &astc,
        )
    }
}

/// # Safety
/// Retain the device, each listed buffer and its mapping until return.
/// Provide an idle submission and an optional writable FILE. The decoder
/// checks command bounds and residency, including deliberately missing BOs.
#[cfg(any(native_command_list, native_shared_jobs, feature = "diagnostic"))]
pub(crate) unsafe fn validate(
    dev: *mut Device,
    submit: &SubmitCl,
    bos: &[*mut Buffer],
    log: *mut c_void,
) -> (u32, Stats) {
    let mut stats = Stats::default();
    // SAFETY: The command owner retains the inputs and lends exclusive statistics.
    let errors = unsafe { validate_record(dev, submit, bos, &mut stats, log) };
    (errors, stats)
}

/// # Safety
/// Lend a complete idle job, its submission and a live writable FILE.
/// All job buffers must remain mapped until the decoder returns.
#[cfg(any(native_command_list, feature = "diagnostic"))]
pub(crate) unsafe fn dump(job: &crate::job::render::Job, submit: &SubmitCl, out: *mut c_void) {
    // SAFETY: The command encoder owns this bounded list of initialized buffers.
    unsafe { mf_clif_dump(job.dev, submit, job.bos.as_ptr(), job.bo_count, out, true) };
}

#[cfg(feature = "diagnostic")]
impl crate::diagnostic::Job<'_> {
    /// Return the error, binning, rendering, tile packet and draw counts.
    ///
    /// # Safety
    /// Supply a writable FILE or null. Keep all GPU mappings idle during validation.
    pub unsafe fn validate(&self, stream: *mut c_void) -> [u32; 5] {
        // SAFETY: The caller keeps the job idle and supplies the stream.
        let [errors, bin, render, tile, draws, _, _] = unsafe { self.validation_counts(stream) };
        [errors, bin, render, tile, draws]
    }

    /// Include the supertile and job buffer counts for the GPU diagnostic.
    ///
    /// # Safety
    /// Supply a writable FILE or null. Keep all GPU mappings idle during validation.
    pub unsafe fn validation_counts(&self, stream: *mut c_void) -> [u32; 7] {
        let (job, submit) = self.raw_commands();
        let bos = &job.bos[..job.bo_count as usize];
        // SAFETY: This job retains the submitted records and all buffers.
        let (errors, stats) = unsafe { validate(job.dev, submit, bos, stream) };
        [
            errors,
            stats.bcl_packets,
            stats.rcl_packets,
            stats.gtl_packets,
            stats.draws,
            stats.supertiles,
            job.bo_count,
        ]
    }

    /// # Safety
    /// Lend a writable FILE and prevent GPU writes during the dump.
    pub unsafe fn dump(&self, stream: *mut c_void) {
        let (job, submit) = self.raw_commands();
        // SAFETY: The command owner outlives this synchronous dump.
        unsafe { dump(job, submit, stream) };
    }
}

#[cfg(any(native_capture, native_command_list))]
pub(crate) mod output {
    use core::ffi::{c_char, c_void};
    use std::ffi::CString;
    use std::os::unix::ffi::OsStrExt;
    use std::path::Path;

    // SAFETY: The system FILE is owned until close. Names and labels are
    // terminated and neither stdio nor the Mesa decoder retains their pointers.
    unsafe extern "C" {
        fn fopen(path: *const c_char, mode: *const c_char) -> *mut c_void;
        fn fclose(file: *mut c_void) -> i32;
        fn perror(name: *const c_char);
    }

    pub(crate) struct Output(*mut c_void);

    impl Output {
        pub(crate) fn open(dir: &Path, name: &str) -> Self {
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
    }

    impl Drop for Output {
        fn drop(&mut self) {
            // SAFETY: This unique stream has no users after this call.
            unsafe { fclose(self.0) };
        }
    }
}
