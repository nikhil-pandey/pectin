//! Queue ordering, cache maintenance and submissions for IOAccelV3DUserClient.
//! Keep the kernel records separate from the renderer descriptors in abi.rs.

#[cfg(not(test))]
pub(crate) mod compiler;
pub(crate) mod ffi;
mod sys;
#[cfg(not(test))]
pub use sys::monotonic_us;
#[cfg(native_shared_jobs)]
pub use sys::shared;

use crate::abi::{MAX_JOB_BOS, SubmitCl, SubmitCsd, SubmitTfu};
use crate::device_ffi::{now_ns, record_kcall, record_sync};
use core::mem::{align_of, offset_of, size_of};
use core::sync::atomic::{AtomicU32, AtomicU64, Ordering::Relaxed};

// graphics/v3d/mfv3d_iokit.h. Allocation, waiting and rendering can overlap.
// Share the stable connection settings and update individual counters and
// diagnostics without borrowing the whole C object exclusively. Concurrent
// native accesses to these same fields use matching relaxed atomics.
#[repr(C)]
pub(crate) struct Client {
    service: u32,
    pub(crate) conn: u32,
    pub(crate) info: GpuInfo,
    pub(crate) last_job_us: AtomicU64,
    pub(crate) last_kr: AtomicU32,
    last_fault: AtomicU32,
    pub(crate) live_bos: AtomicU32,
    pub(crate) has_v2: bool,
    queued_compute: bool,
    render_pending: AtomicU32,
    borrowed: bool,
    wait_timeout_us: u32,
}

// drivers/gpu/jobs.h. Only the seven identity registers are needed for
// Mesa. The diagnostic reads the additional GET_INFO fields after a probe.
#[repr(C)]
pub(crate) struct GpuInfo {
    pub(crate) ident: [u32; 7],
    pub(crate) details: [u32; 19],
    pub(crate) counters: [u64; 4],
}

impl GpuInfo {
    // enum drm_v3d_param in Mesa 26.3.2 include/drm-uapi/v3d_drm.h.
    fn param(&self, param: u32) -> Option<u64> {
        match param {
            1..=6 => Some(self.ident[param as usize].into()),
            7..=9 => Some(1), // TFU, CSD and cache flush
            _ => None,
        }
    }
}

const QUEUE_WORDS: usize = 7;
#[cfg(not(test))]
const QUEUE_PAIRED: u32 = 5;
const QUEUE_FAULT: usize = 6;
const FAULT_OTHER: u32 = 4;
const JOB_CACHE_SYNC: u32 = 1;
const JOB_SYNC_WRITTEN: u32 = 2;

// IOKit/IOReturn.h. Keep the kern_return_t bit pattern in last_kr.
const BAD_ARGUMENT: u32 = 0xe000_02c2;
const IO_ERROR: u32 = 0xe000_02ca;
const BUSY: u32 = 0xe000_02d5;
const TIMEOUT: u32 = 0xe000_02d6;

// enum mf_perf_kcall in graphics/v3d/mfv3d.h.
const K_CL_SUBMIT: u32 = 0;
const K_WAIT: u32 = 1;
const K_CL_SYNC: u32 = 2;
const K_TFU: u32 = 3;
const K_CSD: u32 = 4;
const K_BUSY: u32 = 5;

type ClJob = [u32; 7];
type TfuJob = [u32; 12];

#[repr(C)]
struct CsdJob {
    cfg: [u32; 7],
    cfg7: u32,
}

#[repr(C)]
struct QueuedCl {
    cl: ClJob,
    flags: u32,
    bo_count: u32,
    bo_handles: [u32; MAX_JOB_BOS],
    sync_bytes: [u32; MAX_JOB_BOS],
}

#[repr(C)]
struct QueuedTfu {
    tfu: TfuJob,
    flags: u32,
    bo_count: u32,
    bo_handles: [u32; MAX_JOB_BOS],
}

#[repr(C)]
struct QueuedCsd {
    csd: CsdJob,
    bo_count: u32,
    bo_handles: [u32; MAX_JOB_BOS],
}

#[derive(Clone, Copy)]
enum Request<'a> {
    Cl(&'a ClJob),
    Tfu(&'a TfuJob),
    Csd(&'a CsdJob),
    QueuedCl(&'a QueuedCl),
    QueuedTfu(&'a QueuedTfu),
    QueuedCsd(&'a QueuedCsd),
}

// Match mfv3d_device_abi.c and PECTIN_JOB_LAYOUT in drivers/gpu/jobs.h.
const _: () = {
    assert!(size_of::<Client>() == 184 && align_of::<Client>() == 8);
    assert!(offset_of!(Client, service) == 0);
    assert!(offset_of!(Client, conn) == 4);
    assert!(offset_of!(Client, info) == 8);
    assert!(offset_of!(Client, last_job_us) == 144);
    assert!(offset_of!(Client, last_kr) == 152);
    assert!(offset_of!(Client, last_fault) == 156);
    assert!(offset_of!(Client, live_bos) == 160);
    assert!(offset_of!(Client, has_v2) == 164);
    assert!(offset_of!(Client, queued_compute) == 165);
    assert!(offset_of!(Client, render_pending) == 168);
    assert!(offset_of!(Client, borrowed) == 172);
    assert!(offset_of!(Client, wait_timeout_us) == 176);
    assert!(offset_of!(SubmitCl, bo_handles) == 32);
    assert!(offset_of!(SubmitCl, bo_handle_count) == 288);
    assert!(offset_of!(SubmitCl, bo_nosync_mask) == 296);
    assert!(offset_of!(SubmitCl, bo_upload_bytes) == 304);
    assert!(offset_of!(SubmitCl, prefer_userspace_sync) == 560);
    assert!(offset_of!(SubmitTfu, coef) == 28);
    assert!(offset_of!(SubmitTfu, v71_ioc) == 44);
    assert!(offset_of!(SubmitTfu, bo_handles) == 48);
    assert!(offset_of!(SubmitTfu, bo_pre_nosync_mask) == 64);
    assert!(offset_of!(SubmitTfu, bo_post_nosync_mask) == 68);
    assert!(offset_of!(SubmitCsd, cfg7) == 28);
    assert!(offset_of!(SubmitCsd, bo_handles) == 32);
    assert!(offset_of!(SubmitCsd, bo_handle_count) == 288);
    assert!(offset_of!(SubmitCsd, bo_pre_nosync_mask) == 296);
    assert!(offset_of!(SubmitCsd, bo_post_nosync_mask) == 304);
    assert!(size_of::<GpuInfo>() == 136 && offset_of!(GpuInfo, details) == 28);
    assert!(offset_of!(GpuInfo, counters) == 104);
    assert!(size_of::<ClJob>() == 28 && size_of::<TfuJob>() == 48);
    assert!(size_of::<CsdJob>() == 32 && offset_of!(CsdJob, cfg7) == 28);
    assert!(size_of::<QueuedCl>() == 548 && offset_of!(QueuedCl, bo_handles) == 36);
    assert!(offset_of!(QueuedCl, sync_bytes) == 292);
    assert!(size_of::<QueuedTfu>() == 312 && offset_of!(QueuedTfu, bo_handles) == 56);
    assert!(size_of::<QueuedCsd>() == 292 && offset_of!(QueuedCsd, bo_handles) == 36);
};

fn cl_job(s: &SubmitCl) -> ClJob {
    [
        s.bcl_start,
        s.bcl_end,
        s.rcl_start,
        s.rcl_end,
        s.qma,
        s.qms,
        s.qts,
    ]
}

fn tfu_job(s: &SubmitTfu) -> TfuJob {
    // The kernel expects IOC before the coefficients, unlike mf_submit_tfu.
    [
        s.icfg, s.iia, s.iis, s.ica, s.iua, s.ioa, s.ios, s.v71_ioc, s.coef[0], s.coef[1],
        s.coef[2], s.coef[3],
    ]
}

// Shared across renderers. Completed jobs up through the most recent failure
// or timeout still require a kernel query. If the oldest entry was evicted,
// any buffer might depend on that job until the queue passes it.
struct Writes {
    jobs: [(u32, u64); 64],
    count: usize,
    done: u64,
    unsure: u64,
    dropped: u64,
}

impl Writes {
    const EMPTY: Self = Self {
        jobs: [(0, 0); 64],
        count: 0,
        done: 0,
        unsure: 0,
        dropped: 0,
    };

    fn remove(&mut self, index: usize) {
        self.jobs.copy_within(index + 1..self.count, index);
        self.count -= 1;
    }

    fn note(&mut self, handle: u32, seqno: u64) {
        if let Some(i) = self.jobs[..self.count]
            .iter()
            .position(|&(h, _)| h == handle)
        {
            self.remove(i);
        }
        if self.count == self.jobs.len() {
            self.dropped = self.dropped.max(self.jobs[0].1);
            self.remove(0);
        }
        self.jobs[self.count] = (handle, seqno);
        self.count += 1;
    }

    fn finished(&mut self, seqno: u64, failed: u64) {
        self.done = self.done.max(seqno);
        self.unsure = self.unsure.max(failed);
        for i in (0..self.count).rev() {
            if self.jobs[i].1 <= self.done {
                self.remove(i);
            }
        }
    }

    fn writer(&self, handle: u32) -> u64 {
        let dropped = if self.dropped > self.done {
            self.dropped
        } else {
            0
        };
        self.jobs[..self.count]
            .iter()
            .find(|&&(h, _)| h == handle)
            .map_or(dropped, |&(_, seqno)| dropped.max(seqno))
    }
}

fn elapsed(start: u64) -> u64 {
    now_ns().wrapping_sub(start)
}

pub(crate) struct WaitError {
    status: u32,
    pub(crate) fault: u32,
}

impl Client {
    fn job_fault(&self, seqno: u64) -> u32 {
        let (status, state, words) = self.query_queue();
        if status != 0
            || words <= QUEUE_FAULT as u32
            || state[2] != seqno
            || state[QUEUE_FAULT] == 0
        {
            FAULT_OTHER
        } else {
            state[QUEUE_FAULT] as u32
        }
    }

    fn wait_error(&self, seqno: u64, status: u32) -> WaitError {
        self.last_kr.store(status, Relaxed);
        let fault = if status == IO_ERROR {
            self.job_fault(seqno)
        } else {
            FAULT_OTHER
        };
        self.last_fault.store(fault, Relaxed);
        WaitError { status, fault }
    }

    pub(crate) fn wait_seqno(&self, seqno: u64) -> Result<(), WaitError> {
        if sys::with_writes(|writes| seqno > writes.unsure && seqno <= writes.done) {
            return Ok(());
        }
        let start = now_ns();
        let (status, out) = self.wait(seqno);
        record_kcall(K_WAIT, elapsed(start), 0);
        if status != 0 {
            let error = self.wait_error(seqno, status);
            sys::with_writes(|writes| writes.finished(0, seqno));
            return Err(error);
        }
        sys::with_writes(|writes| writes.finished(out[0].max(seqno), out[2]));
        if out[2] == seqno {
            return Err(self.wait_error(seqno, IO_ERROR));
        }
        Ok(())
    }

    fn wait_writer(&self, handle: u32) -> bool {
        let seqno = sys::with_writes(|writes| writes.writer(handle));
        // A failed writer has retired. A timeout means the CPU must keep
        // waiting. Another waiter can overwrite last_kr during job_fault.
        seqno == 0 || !self.wait_seqno(seqno).is_err_and(|e| e.status == TIMEOUT)
    }

    fn wait_queue(&self) -> bool {
        let (status, state, _) = self.query_queue();
        if status != 0 {
            return false;
        }
        let (done, submitted) = (state[0], state[1]);
        if submitted <= done {
            return true;
        }
        // Wait for half of the full queue. These jobs can belong to other
        // clients, so only a stalled queue or invalid wait ends the retry.
        let halfway = done + (submitted - done).wrapping_add(1) / 2;
        let start = now_ns();
        let status = self.wait_for_room(halfway);
        record_kcall(K_WAIT, elapsed(start), 0);
        !matches!(status, TIMEOUT | BAD_ARGUMENT)
    }

    fn submit_queued(&self, request: Request<'_>, kind: u32) -> u64 {
        let start = now_ns();
        loop {
            let before = now_ns();
            let (status, seqno) = self.submit(request);
            record_kcall(kind, elapsed(before), 0);
            if status == 0 && seqno != 0 {
                return seqno;
            }
            if status == BUSY {
                record_kcall(K_BUSY, 0, 0);
                if elapsed(start) < u64::from(self.wait_timeout_us) * 1000 && self.wait_queue() {
                    continue;
                }
            }
            self.last_kr.store(status, Relaxed);
            return 0;
        }
    }

    fn success(&self, status: u32) -> bool {
        if status != 0 {
            self.last_kr.store(status, Relaxed);
        }
        status == 0
    }

    pub(crate) fn cache_sync(&self, handle: u32, size: u32) -> bool {
        let start = now_ns();
        let status = self.sync_buffer(handle);
        let bytes = if size == u32::MAX { 0 } else { u64::from(size) };
        record_sync(elapsed(start), bytes, 0, 1, 0);
        self.success(status)
    }

    // Clean and invalidate cacheable mappings before handing them to the GPU
    // and again before CPU reads. Finish all requested syncs even on error.
    fn sync_handles(&self, handles: &[u32], mask: u64) -> bool {
        let mut ok = true;
        let mut ns = 0u64;
        let mut calls = 0;
        let mut skipped = 0;
        for (i, &handle) in handles.iter().enumerate() {
            if handle == 0 {
                continue;
            }
            if mask & (1 << i) != 0 {
                skipped += 1;
                continue;
            }
            let start = now_ns();
            let status = self.sync_buffer(handle);
            ns = ns.wrapping_add(elapsed(start));
            calls += 1;
            ok &= self.success(status);
        }
        if calls != 0 || skipped != 0 {
            record_sync(ns, 0, 0, calls, skipped);
        }
        ok
    }

    pub(crate) fn submit_cl_async(&self, s: &SubmitCl, post: &mut bool) -> u64 {
        *post = false;
        let count = s.bo_handle_count as usize;
        if !self.has_v2 || count > MAX_JOB_BOS {
            return 0;
        }
        let mut job = QueuedCl {
            cl: cl_job(s),
            flags: JOB_CACHE_SYNC,
            bo_count: s.bo_handle_count,
            bo_handles: [0; MAX_JOB_BOS],
            sync_bytes: [0; MAX_JOB_BOS],
        };
        // Pin the entire list, even when only CPU-written ranges need a sync.
        job.bo_handles[..count].copy_from_slice(&s.bo_handles[..count]);
        if s.prefer_userspace_sync {
            let mut synced = 0;
            for (i, &handle) in job.bo_handles[..count].iter().enumerate() {
                if handle == 0 || s.bo_nosync_mask & (1 << i) != 0 {
                    continue;
                }
                let upload = s.bo_upload_bytes[i];
                if upload == 0 && !self.wait_writer(handle) {
                    return 0;
                }
                job.sync_bytes[i] = if upload == 0 { u32::MAX } else { upload };
                synced += 1;
            }
            record_sync(0, 0, 0, synced, s.bo_handle_count - synced);
            job.flags = JOB_SYNC_WRITTEN;
            *post = true;
        }
        self.submit_queued(Request::QueuedCl(&job), K_CL_SUBMIT)
    }

    fn finish_cl(&self, s: &SubmitCl, seqno: u64, post: bool) -> bool {
        if self.wait_seqno(seqno).is_err() {
            return false;
        }
        if !post {
            return true;
        }
        let Some(handles) = s.bo_handles.get(..s.bo_handle_count as usize) else {
            return false;
        };
        let mut mask = s.bo_nosync_mask;
        for (i, &bytes) in s.bo_upload_bytes[..handles.len()].iter().enumerate() {
            if bytes != 0 {
                mask |= 1 << i; // the GPU never writes upload memory
            }
        }
        self.sync_handles(handles, mask)
    }

    fn submit_cl(&self, s: &SubmitCl) -> bool {
        let Some(handles) = s.bo_handles.get(..s.bo_handle_count as usize) else {
            return false;
        };
        if self.has_v2 {
            let start = sys::monotonic();
            let mut post = false;
            let seqno = self.submit_cl_async(s, &mut post);
            if seqno == 0 {
                return false;
            }
            let ok = self.finish_cl(s, seqno, post);
            let us = start.elapsed_us();
            self.last_job_us.store(us, Relaxed);
            record_kcall(K_CL_SYNC, us.wrapping_mul(1000), 0);
            return ok;
        }
        self.sync_handles(handles, s.bo_nosync_mask)
            && self.submit_sync(Request::Cl(&cl_job(s)), K_CL_SYNC)
            && self.sync_handles(handles, s.bo_nosync_mask)
    }

    fn submit_tfu_async(&self, s: &SubmitTfu) -> u64 {
        if !self.has_v2 || s.bo_post_nosync_mask & 1 == 0 {
            return 0;
        }
        for (i, &handle) in s.bo_handles.iter().enumerate() {
            if handle != 0 && s.bo_pre_nosync_mask & (1 << i) == 0 && !self.wait_writer(handle) {
                return 0;
            }
        }
        if !self.sync_handles(&s.bo_handles, s.bo_pre_nosync_mask.into()) {
            return 0;
        }
        let mut job = QueuedTfu {
            tfu: tfu_job(s),
            flags: 0,
            bo_count: 0,
            bo_handles: [0; MAX_JOB_BOS],
        };
        for &handle in &s.bo_handles {
            if handle != 0 {
                job.bo_handles[job.bo_count as usize] = handle;
                job.bo_count += 1;
            }
        }
        let seqno = self.submit_queued(Request::QueuedTfu(&job), K_TFU);
        if seqno != 0 {
            sys::with_writes(|writes| writes.note(s.bo_handles[0], seqno));
        }
        seqno
    }

    fn submit_tfu(&self, s: &SubmitTfu) -> bool {
        // A direct copy bypasses the queue and waits even on GPU-clean BOs.
        for &handle in &s.bo_handles {
            if handle != 0 && !self.wait_writer(handle) {
                return false;
            }
        }
        self.sync_handles(&s.bo_handles, s.bo_pre_nosync_mask.into())
            && self.submit_sync(Request::Tfu(&tfu_job(s)), K_TFU)
            && self.sync_handles(&s.bo_handles, s.bo_post_nosync_mask.into())
    }

    fn submit_csd(&self, s: &SubmitCsd) -> bool {
        let Some(handles) = s.bo_handles.get(..s.bo_handle_count as usize) else {
            return false;
        };
        if !self.sync_handles(handles, s.bo_pre_nosync_mask) {
            return false;
        }
        let csd = CsdJob {
            cfg: s.cfg,
            cfg7: s.cfg7,
        };
        let ok = if self.render_pending.load(Relaxed) != 0 && self.queued_compute {
            // The first compute slice can run beside a render. It must retire
            // before the next slice reuses the same scratch memory.
            let start = now_ns();
            if handles.is_empty() {
                return false;
            }
            let mut job = QueuedCsd {
                csd,
                bo_count: s.bo_handle_count,
                bo_handles: [0; MAX_JOB_BOS],
            };
            job.bo_handles[..handles.len()].copy_from_slice(handles);
            let (status, seqno) = self.submit(Request::QueuedCsd(&job));
            let mut us = 0;
            if status == 0 {
                if seqno == 0 || self.wait_seqno(seqno).is_err() {
                    return false;
                }
                us = elapsed(start) / 1000;
            }
            self.record_submit(K_CSD, start, status, us)
        } else {
            self.submit_sync(Request::Csd(&csd), K_CSD)
        };
        ok && self.sync_handles(handles, s.bo_post_nosync_mask)
    }

    fn submit_sync(&self, request: Request<'_>, kind: u32) -> bool {
        let start = now_ns();
        let (status, us) = self.submit(request);
        self.record_submit(kind, start, status, us)
    }

    fn record_submit(&self, kind: u32, start: u64, status: u32, us: u64) -> bool {
        record_kcall(kind, elapsed(start), if status == 0 { us } else { 0 });
        self.last_job_us.store(us, Relaxed);
        self.success(status)
    }
}
