//! Buffer sizes, per-frame timing counters and bounded event traces.
#![cfg_attr(
    all(test, not(native_device_test)),
    allow(
        dead_code,
        reason = "only the device workload exercises all frame recorders"
    )
)]
#![forbid(unsafe_code)]

use core::ffi::CStr;
use core::mem::{align_of, offset_of, size_of};
use core::num::Wrapping;

pub(crate) mod report;

pub(crate) const PAGE_SIZE: u32 = 4096;

pub(crate) fn page_aligned(size: u32) -> u32 {
    // The public API and both backends use unsigned 32-bit sizes.
    size.wrapping_add(PAGE_SIZE - 1) & !(PAGE_SIZE - 1)
}

pub(crate) fn copy_name(out: &mut [u8], name: &CStr) {
    if let Some((_, prefix)) = out.split_last() {
        let bytes = name.to_bytes();
        let len = bytes.len().min(prefix.len());
        out[..len].copy_from_slice(&bytes[..len]);
        out[len] = 0;
    }
}

// C unsigned counters roll over, including in debug builds. Wrapping<T> has
// the same layout as T. Peak values are compared without arithmetic.
// Name the LP64 gaps so zeroing initializes every byte in a native snapshot.
// Typed Rust assignments need not preserve implicit structure padding.
type Count = Wrapping<u32>;
type Total = Wrapping<u64>;

#[repr(C)]
struct FlushCaller {
    ra: usize,
    n: Count,
    _after_n: [u8; 4],
    ns: Total,
}

#[repr(C)]
pub(crate) struct Counters {
    air_ns: Total,
    variant_ns: Total,
    compiler_ns: Total,
    cache_ns: Total,
    acquire_ns: Total,
    mem_hits: Count,
    disk_hits: Count,
    builds: Count,
    stored: Count,
    disk_attempts: Count,
    direct: Count,
    staged: Count,
    fresh: Count,
    full: Count,
    fused: Count,
    first_slot: Count,
    same_source: Count,
    other_slot: Count,
    lost: Count,
    remapped: Count,
    _after_remapped: [u8; 4],
    csd_ns: Total,
    csd_count: Count,
    _after_csd_count: [u8; 4],
    csd_top_ns: u64,
    csd_top_name: [u8; 64],
    shadow_tfu_ns: Total,
    shadow_hits: Count,
    shadow_misses: Count,
    mfrp_ns: Total,
    mfrp_passes: Count,
    queued_passes: Count,
    queued_surfaces: Count,
    queued_behind: Count,
    rp_bcl_peak: u32,
    rp_indirect_peak: u32,
    rp_rcl_peak: u32,
    rp_cl_splits: Count,
    rp_resource_splits: Count,
    rp_barriers: Count,
    rp_st_emit: Count,
    rp_st_grid: Count,
    rp_st_full: Count,
    _after_rp_st_full: [u8; 4],
    mfws_ns: Total,
    mfws_flushes: Count,
    _after_mfws_flushes: [u8; 4],
    sync_ns: Total,
    sync_bytes: Total,
    sync_skipped_bytes: Total,
    sync_calls: Count,
    sync_skipped: Count,
    k_cl_submit_ns: Total,
    k_cl_submits: Count,
    _after_k_cl_submits: [u8; 4],
    k_wait_ns: Total,
    k_waits: Count,
    _after_k_waits: [u8; 4],
    k_cl_sync_ns: Total,
    k_cl_sync_gpu_us: Total,
    k_cl_syncs: Count,
    _after_k_cl_syncs: [u8; 4],
    k_tfu_ns: Total,
    k_tfu_gpu_us: Total,
    k_tfus: Count,
    _after_k_tfus: [u8; 4],
    k_csd_ns: Total,
    k_csd_gpu_us: Total,
    k_csds: Count,
    k_busy: Count,
    job_lat_ns: Total,
    job_lats: Count,
    flush_calls: Count,
    flush_work: Count,
    _after_flush_work: [u8; 4],
    flush_ns: Total,
    flush_top: [FlushCaller; 6],
    jobs: Count,
    jobs_load: Count,
    jobs_clear: Count,
    _after_jobs_clear: [u8; 4],
    jobs_target_px: Total,
    jobs_render_px: Total,
}

// Only these fields of mf_job are used by the frame recorder. A failed job
// can still be queued, but its lists and supertile counts are unavailable.
#[derive(Default)]
pub(crate) struct Pass {
    pub bcl: u32,
    pub indirect: u32,
    pub rcl: u32,
    pub emit: u32,
    pub grid: u32,
    pub valid: bool,
    pub has_surface: bool,
}

// Match LP64 graphics/v3d/mfv3d.h.
const _: () = {
    assert!(size_of::<FlushCaller>() == 24 && offset_of!(FlushCaller, ns) == 16);
    assert!(size_of::<Counters>() == 632 && align_of::<Counters>() == 8);
    assert!(offset_of!(Counters, mem_hits) == 40);
    assert!(offset_of!(Counters, direct) == 60);
    assert!(offset_of!(Counters, csd_ns) == 104);
    assert!(offset_of!(Counters, csd_top_name) == 128);
    assert!(offset_of!(Counters, shadow_tfu_ns) == 192);
    assert!(offset_of!(Counters, mfrp_ns) == 208);
    assert!(offset_of!(Counters, rp_bcl_peak) == 232);
    assert!(offset_of!(Counters, mfws_ns) == 272);
    assert!(offset_of!(Counters, sync_ns) == 288);
    assert!(offset_of!(Counters, k_cl_submit_ns) == 320);
    assert!(offset_of!(Counters, k_busy) == 420);
    assert!(offset_of!(Counters, job_lat_ns) == 424);
    assert!(offset_of!(Counters, flush_calls) == 436);
    assert!(offset_of!(Counters, flush_top) == 456);
    assert!(offset_of!(Counters, jobs) == 600);
    assert!(offset_of!(Counters, jobs_target_px) == 616);
};

impl Counters {
    #[cfg(native_window_test)]
    pub(crate) fn window_metrics(&self) -> (u32, u64, u32, u64) {
        (
            self.jobs.0,
            self.sync_bytes.0,
            self.k_tfus.0,
            self.k_tfu_ns.0,
        )
    }

    #[cfg(native_window_test)]
    pub(crate) fn shader_cache(&self) -> (u32, u32, u32) {
        (self.builds.0, self.stored.0, self.disk_hits.0)
    }

    pub fn setup(&mut self, air_ns: u64, variant_ns: u64) {
        self.air_ns += air_ns;
        self.variant_ns += variant_ns;
    }

    pub fn compile(
        &mut self,
        compiler_ns: u64,
        total_ns: u64,
        cached: bool,
        disk_hit: bool,
        disk_attempt: bool,
        stored: bool,
    ) {
        self.compiler_ns += compiler_ns;
        self.cache_ns += total_ns.wrapping_sub(compiler_ns);
        self.mem_hits += u32::from(cached && !disk_hit);
        self.disk_hits += u32::from(disk_hit);
        self.builds += u32::from(!cached);
        self.disk_attempts += u32::from(disk_attempt);
        self.stored += u32::from(stored);
    }

    pub fn scanout(&mut self, ns: u64, slot: i32, flags: [i32; 7]) {
        let [fresh, full, fused, same_source, other_slot, lost, remapped] = flags;
        self.acquire_ns += ns;
        self.direct += u32::from(slot >= 0);
        self.staged += u32::from(slot < 0);
        self.first_slot += u32::from(slot == 0);
        self.fresh += u32::from(fresh != 0);
        self.full += u32::from(full != 0);
        self.fused += u32::from(fused != 0);
        self.same_source += u32::from(same_source != 0);
        self.other_slot += u32::from(other_slot != 0);
        self.lost += u32::from(lost != 0);
        self.remapped += u32::from(remapped != 0);
    }

    pub fn csd(&mut self, ns: u64, name: Option<&CStr>) {
        self.csd_ns += ns;
        self.csd_count += 1;
        if ns >= self.csd_top_ns {
            self.csd_top_ns = ns;
            if let Some(name) = name {
                copy_name(&mut self.csd_top_name, name);
            }
        }
    }

    pub fn shadow_tfu(&mut self, ns: u64) {
        self.shadow_tfu_ns += ns;
    }

    pub fn shadow_hit(&mut self) {
        self.shadow_hits += 1;
    }

    pub fn shadow_miss(&mut self) {
        self.shadow_misses += 1;
    }

    pub fn render_pass(&mut self, ns: u64, pass: Pass, reason: u32, pending: u32) {
        self.mfrp_ns += ns;
        self.mfrp_passes += 1;
        if pending != 0 {
            self.queued_passes += 1;
            self.queued_behind += u32::from(pending > 1);
            self.queued_surfaces += u32::from(pass.has_surface);
        }
        if pass.valid {
            self.rp_bcl_peak = self.rp_bcl_peak.max(pass.bcl);
            self.rp_indirect_peak = self.rp_indirect_peak.max(pass.indirect);
            self.rp_rcl_peak = self.rp_rcl_peak.max(pass.rcl);
            // enum mf_rp_end in mfv3d.h.
            match reason {
                1 => self.rp_cl_splits += 1,
                2 => self.rp_resource_splits += 1,
                3 => self.rp_barriers += 1,
                _ => {}
            }
            self.rp_st_emit += pass.emit;
            self.rp_st_grid += pass.grid;
            self.rp_st_full += u32::from(pass.emit == pass.grid);
        }
    }

    pub fn mfws(&mut self, ns: u64) {
        self.mfws_ns += ns;
        self.mfws_flushes += 1;
    }

    pub fn sync(&mut self, ns: u64, bytes: u64, skipped_bytes: u64, calls: u32, skipped: u32) {
        self.sync_ns += ns;
        self.sync_bytes += bytes;
        self.sync_skipped_bytes += skipped_bytes;
        self.sync_calls += calls;
        self.sync_skipped += skipped;
    }

    pub fn kcall(&mut self, kind: u32, ns: u64, gpu_us: u64) {
        // enum mf_perf_kcall in mfv3d.h.
        match kind {
            0 => {
                self.k_cl_submit_ns += ns;
                self.k_cl_submits += 1;
            }
            1 => {
                self.k_wait_ns += ns;
                self.k_waits += 1;
            }
            2 => {
                self.k_cl_sync_ns += ns;
                self.k_cl_sync_gpu_us += gpu_us;
                self.k_cl_syncs += 1;
            }
            3 => {
                self.k_tfu_ns += ns;
                self.k_tfu_gpu_us += gpu_us;
                self.k_tfus += 1;
            }
            4 => {
                self.k_csd_ns += ns;
                self.k_csd_gpu_us += gpu_us;
                self.k_csds += 1;
            }
            5 => self.k_busy += 1,
            _ => {}
        }
    }

    pub fn latency(&mut self, ns: u64) {
        self.job_lat_ns += ns;
        self.job_lats += 1;
    }

    pub fn flush(&mut self, ns: u64) {
        self.flush_calls += 1;
        self.flush_ns += ns;
    }

    pub fn flush_work(&mut self, caller: usize, ns: u64) {
        self.flush_work += 1;
        // A full table retains the first six callers.
        if let Some(entry) = self
            .flush_top
            .iter_mut()
            .find(|entry| entry.ra == caller || entry.ra == 0)
        {
            entry.ra = caller;
            entry.n += 1;
            entry.ns += ns;
        }
    }

    pub fn job(&mut self, target_px: u64, render_px: u64, load_action: i32) {
        self.jobs += 1;
        self.jobs_target_px += target_px;
        self.jobs_render_px += render_px;
        self.jobs_load += u32::from(load_action == 1); // MF_LOAD_LOAD
        self.jobs_clear += u32::from(load_action == 2); // MF_LOAD_CLEAR
    }
}

pub(crate) struct Trace {
    bytes: [u8; 8192],
    len: usize,
}

impl Trace {
    pub fn append(&mut self, event: &[u8]) {
        // Preserve the strict limit (space, NUL, and one spare byte).
        if !event.is_empty() && event.len() + 2 < self.bytes.len() - self.len {
            let end = self.len + event.len();
            self.bytes[self.len..end].copy_from_slice(event);
            self.bytes[end] = b' ';
            self.len = end + 1;
        }
    }

    pub fn take(&mut self, cap: usize) -> &[u8] {
        let copied = self.len.min(cap.saturating_sub(1));
        self.len = 0;
        &self.bytes[..copied]
    }
}
