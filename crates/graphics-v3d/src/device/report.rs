//! WindowServer snapshots and diagnostic frame records, in microseconds.
#![forbid(unsafe_code)]

use super::Counters;
use core::ffi::CStr;
use core::fmt::{self, Write};
use core::mem::{align_of, offset_of, size_of};

// mfcs_perf_take zeroes the entire mfcs.h record, including the three LP64 gaps.
#[repr(C)]
pub(crate) struct Snapshot {
    csd_us: u64,
    csd_count: u32,
    csd_pad: u32,
    csd_top_us: u64,
    csd_top_name: [u8; 64],
    shadow_tfu_us: u64,
    pub(crate) shadow_hits: u32,
    pub(crate) shadow_misses: u32,
    mfrp_us: u64,
    mfrp_passes: u32,
    mfrp_pad: u32,
    mfws_us: u64,
    mfws_flushes: u32,
    mfws_pad: u32,
    sync_us: u64,
    sync_bytes: u64,
    sync_skipped_bytes: u64,
    sync_calls: u32,
    sync_skipped: u32,
}

impl Counters {
    pub(crate) fn snapshot(&self) -> Snapshot {
        Snapshot {
            csd_us: self.csd_ns.0 / 1000,
            csd_count: self.csd_count.0,
            csd_pad: 0,
            csd_top_us: self.csd_top_ns / 1000,
            csd_top_name: self.csd_top_name,
            shadow_tfu_us: self.shadow_tfu_ns.0 / 1000,
            shadow_hits: self.shadow_hits.0,
            shadow_misses: self.shadow_misses.0,
            mfrp_us: self.mfrp_ns.0 / 1000,
            mfrp_passes: self.mfrp_passes.0,
            mfrp_pad: 0,
            mfws_us: self.mfws_ns.0 / 1000,
            mfws_flushes: self.mfws_flushes.0,
            mfws_pad: 0,
            sync_us: self.sync_ns.0 / 1000,
            sync_bytes: self.sync_bytes.0,
            sync_skipped_bytes: self.sync_skipped_bytes.0,
            sync_calls: self.sync_calls.0,
            sync_skipped: self.sync_skipped.0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Times {
    pub(crate) wall: u64,
    pub(crate) thread: u64,
    pub(crate) user: u64,
    pub(crate) system: u64,
}

struct Line {
    len: u32,
    trace_next: bool,
    bytes: [u8; 1536],
}

const _: () = {
    assert!(size_of::<Snapshot>() == 168 && align_of::<Snapshot>() == 8);
    assert!(offset_of!(Snapshot, csd_top_us) == 16);
    assert!(offset_of!(Snapshot, csd_top_name) == 24);
    assert!(offset_of!(Snapshot, shadow_tfu_us) == 88);
    assert!(offset_of!(Snapshot, shadow_hits) == 96);
    assert!(offset_of!(Snapshot, shadow_misses) == 100);
    assert!(offset_of!(Snapshot, mfrp_us) == 104);
    assert!(offset_of!(Snapshot, mfws_us) == 120);
    assert!(offset_of!(Snapshot, sync_us) == 136);
    assert!(offset_of!(Snapshot, sync_skipped) == 164);
    assert!(size_of::<Times>() == 32 && align_of::<Times>() == 8);
};

pub(crate) trait Output {
    fn enabled(&self) -> bool;
    fn open(&self) -> i32;
    fn close(&self, fd: i32);
    fn write(&self, fd: i32, bytes: &[u8]);
    fn sample(&self, compare_thread: bool) -> (Times, bool);
    fn offset(&self, address: usize) -> usize;
    fn tracing(&self) -> bool;
    fn set_tracing(&self, enabled: bool);
    fn drain_trace(&self, out: &mut [u8]) -> usize;
}

pub(crate) struct Session {
    polls: u32,
    lines: u32,
    fd: i32,
    last: Times,
    trace: [u8; 8192 + 16],
}

impl Session {
    pub(crate) const fn new() -> Self {
        Self {
            polls: 0,
            lines: 0,
            fd: -1,
            last: Times {
                wall: 0,
                thread: 0,
                user: 0,
                system: 0,
            },
            trace: [0; 8192 + 16],
        }
    }

    pub(crate) fn record(&mut self, counters: &Counters, output: &impl Output) {
        let poll = self.polls.is_multiple_of(16);
        self.polls = self.polls.wrapping_add(1);
        if poll {
            if output.enabled() {
                if self.fd < 0 {
                    self.fd = output.open();
                    self.lines = 0;
                    self.last.wall = 0;
                }
            } else if self.fd >= 0 {
                output.close(self.fd);
                self.fd = -1;
            }
        }
        let traced = output.tracing();
        if self.fd < 0 || self.lines >= 20_000 {
            if traced {
                output.set_tracing(false);
                output.drain_trace(&mut [0; 8]);
            }
            return;
        }
        let (now, same_thread) = output.sample(self.last.wall != 0);
        let line = counters.line(now, self.last, same_thread, traced, self.lines, |address| {
            output.offset(address)
        });
        if line.len != 0 {
            output.write(self.fd, &line.bytes[..line.len as usize]);
            self.lines += 1;
        }
        if traced {
            let end = self.trace.len() - 1;
            let len = output.drain_trace(&mut self.trace[6..end]);
            self.trace[..6].copy_from_slice(b"trace ");
            self.trace[6 + len] = b'\n';
            output.write(self.fd, &self.trace[..7 + len]);
        }
        output.set_tracing(line.trace_next);
        self.last = now;
    }
}

// Like snprintf, reserve the last byte and retain even the partial field
// on overflow. The caller list and trace events use the truncated result.
struct Buffer<'a> {
    bytes: &'a mut [u8],
    len: usize,
}

impl Write for Buffer<'_> {
    fn write_str(&mut self, text: &str) -> fmt::Result {
        self.append(text.as_bytes())
    }
}

impl Buffer<'_> {
    fn append(&mut self, text: &[u8]) -> fmt::Result {
        let available = self.bytes.len() - 1 - self.len;
        let n = available.min(text.len());
        self.bytes[self.len..self.len + n].copy_from_slice(&text[..n]);
        self.len += n;
        if n < text.len() {
            Err(fmt::Error)
        } else {
            Ok(())
        }
    }
}

pub(crate) enum TimedEvent<'a> {
    Compute(Option<&'a CStr>),
    ShadowTfu,
    Flush,
}

impl TimedEvent<'_> {
    // Match the 160-byte snprintf event buffer. Names are raw C
    // strings, so truncation may occur at any byte, even within a character.
    pub(crate) fn format(self, ns: u64, bytes: &mut [u8; 160]) -> &[u8] {
        let mut out = Buffer { bytes, len: 0 };
        let _ = self.write(&mut out, ns / 1000);
        &out.bytes[..out.len]
    }

    fn write(self, out: &mut Buffer<'_>, us: u64) -> fmt::Result {
        match self {
            Self::Compute(name) => {
                out.append(b"C")?;
                out.append(name.unwrap_or(c"?").to_bytes())?;
                out.append(b":")?;
            }
            Self::ShadowTfu => out.append(b"T")?,
            Self::Flush => out.append(b"F")?,
        }
        write!(out, "{us}")
    }
}

fn delta(current: u64, previous: u64, valid: bool) -> i64 {
    if valid {
        current.wrapping_sub(previous) as i64
    } else {
        -1
    }
}

impl Counters {
    fn line(
        &self,
        now: Times,
        last: Times,
        same_thread: bool,
        traced: bool,
        lines: u32,
        offset: impl Fn(usize) -> usize,
    ) -> Line {
        let mut top = Buffer {
            bytes: &mut [0; 200],
            len: 0,
        };
        for caller in self.flush_top.iter().take_while(|caller| caller.ra != 0) {
            let separator = if top.len == 0 { "" } else { "," };
            if write!(
                top,
                "{separator}+0x{:x}:{}:{}",
                offset(caller.ra),
                caller.n,
                caller.ns.0 / 1000
            )
            .is_err()
            {
                break;
            }
        }
        let callers: &[u8] = if top.len == 0 {
            b"-"
        } else {
            &top.bytes[..top.len]
        };
        let mut bytes = [0; 1536];
        let mut line = Buffer {
            bytes: &mut bytes,
            len: 0,
        };
        let formatted = self.write_line(&mut line, now, last, same_thread, traced, callers);
        let len = if formatted.is_ok() {
            line.len as u32
        } else {
            0
        };
        // Count formatted lines even when write fails. The odd interval alternates
        // parity so two alternating kinds of commits are both sampled.
        let trace_next = lines.wrapping_add(u32::from(len != 0)) % 61 == 32;
        Line {
            len,
            trace_next,
            bytes,
        }
    }

    fn write_line(
        &self,
        line: &mut Buffer<'_>,
        now: Times,
        last: Times,
        same_thread: bool,
        traced: bool,
        callers: &[u8],
    ) -> fmt::Result {
        let valid = last.wall != 0;
        let dt = delta(now.wall, last.wall, valid);
        let thread = delta(now.thread, last.thread, same_thread);
        let user = delta(now.user, last.user, valid);
        let system = delta(now.system, last.system, valid);
        let marker = if traced { " traced" } else { "" };
        write!(
            line,
            "t={} dt={dt} thr={thread} pu={user} ps={system}",
            now.wall
        )?;
        write!(line, " csd={}/{}", self.csd_ns.0 / 1000, self.csd_count)?;
        write!(
            line,
            " sh={}/{}/{}",
            self.shadow_tfu_ns.0 / 1000,
            self.shadow_hits,
            self.shadow_misses
        )?;
        write!(line, " mfrp={}/{}", self.mfrp_ns.0 / 1000, self.mfrp_passes)?;
        write!(
            line,
            " queued={}/{}/{}",
            self.queued_passes, self.queued_surfaces, self.queued_behind
        )?;
        write!(
            line,
            " mfws={}/{}",
            self.mfws_ns.0 / 1000,
            self.mfws_flushes
        )?;
        write!(
            line,
            " sync={}/{}/{}",
            self.sync_ns.0 / 1000,
            self.sync_calls,
            self.sync_bytes
        )?;
        write!(
            line,
            " cl2={}/{}",
            self.k_cl_submits,
            self.k_cl_submit_ns.0 / 1000
        )?;
        write!(line, " wait={}/{}", self.k_waits, self.k_wait_ns.0 / 1000)?;
        write!(line, " lat={}/{}", self.job_lats, self.job_lat_ns.0 / 1000)?;
        write!(
            line,
            " clsync={}/{}",
            self.k_cl_syncs,
            self.k_cl_sync_ns.0 / 1000
        )?;
        write!(
            line,
            " tfu={}/{}({})",
            self.k_tfus,
            self.k_tfu_ns.0 / 1000,
            self.k_tfu_gpu_us
        )?;
        write!(
            line,
            " kcsd={}/{}({})",
            self.k_csds,
            self.k_csd_ns.0 / 1000,
            self.k_csd_gpu_us
        )?;
        write!(line, " busy={}", self.k_busy)?;
        write!(
            line,
            " fl={}/{}/{}",
            self.flush_calls,
            self.flush_work,
            self.flush_ns.0 / 1000
        )?;
        write!(
            line,
            " jobs={}/{}/{}/{}/{}",
            self.jobs, self.jobs_load, self.jobs_clear, self.jobs_target_px, self.jobs_render_px
        )?;
        write!(
            line,
            " rpcl={}/{}/{}",
            self.rp_bcl_peak, self.rp_indirect_peak, self.rp_rcl_peak
        )?;
        write!(
            line,
            " rps={}/{}/{}",
            self.rp_cl_splits, self.rp_resource_splits, self.rp_barriers
        )?;
        write!(
            line,
            " rpst={}/{}/{}",
            self.rp_st_emit, self.rp_st_grid, self.rp_st_full
        )?;
        write!(
            line,
            " setup={}/{}/{}/{}",
            self.air_ns.0 / 1000,
            self.variant_ns.0 / 1000,
            self.compiler_ns.0 / 1000,
            self.cache_ns.0 / 1000
        )?;
        write!(
            line,
            " cache={}/{}/{}/{}/{}",
            self.mem_hits, self.disk_hits, self.builds, self.disk_attempts, self.stored
        )?;
        write!(
            line,
            " scan={}/{}/{}/{}/{}/{}",
            self.acquire_ns.0 / 1000,
            self.direct,
            self.staged,
            self.fresh,
            self.full,
            self.fused
        )?;
        write!(
            line,
            " route={}/{}/{}/{}/{}",
            self.first_slot, self.same_source, self.other_slot, self.lost, self.remapped
        )?;
        write!(line, " {marker} top=")?;
        line.append(callers)?;
        line.write_char('\n')
    }
}
