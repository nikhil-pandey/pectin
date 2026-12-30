//! In-flight compositor jobs. A queue entry borrows its destination until the
//! wait and any post-sync finish under g_lock. Slot-owned BOs remain native.
#![forbid(unsafe_code)]

use crate::order::Jobs;
use crate::recording::Recording;
use crate::runtime;
use crate::schedule::Pending;
use crate::storage::{Buffer, Foreign};
use crate::submission::{self, SLOTS, Slots};

#[repr(C)]
pub struct Publication {
    sequence: u64,
    submitted: u64,
    sync_bytes: u64,
    draws: u32,
    width: u32,
    height: u32,
    ops: u32,
    small: u32,
    large: u32,
    post: bool,
    user_sync: bool,
    big: bool,
}

#[repr(C)]
struct Flight {
    target: Buffer,
    sequence: u64,
    submitted: u64,
    draws: u32,
    width: u32,
    height: u32,
    ops: u32,
    textures: u32,
    texture_kib: u32,
    upload_kib: u32,
    sync_kib: u32,
    post: bool,
    user_sync: bool,
}

#[repr(C)]
pub struct Queue {
    pub(crate) slots: Slots,
    pub(crate) pending: Pending,
    pub(crate) cache_readers: Pending,
    jobs: [Flight; SLOTS as usize],
}

#[repr(u32)]
pub enum Wait {
    Idle,
    Sequence,
    SkipSync,
    CacheSync,
}

impl Queue {
    #[cfg(not(feature = "comparison"))]
    pub(crate) fn submission_trace(
        &self,
        slot: usize,
        elapsed_us: u64,
        load: i32,
        render_px: u64,
        big: bool,
        blur: &core::ffi::CStr,
    ) -> runtime::report::Report<160> {
        let sl = &self.jobs[slot];
        let marker = if big { "B" } else { "" };
        let sync = if sl.user_sync { 'U' } else { 'K' };
        let blur = blur.to_str().expect("internal ASCII blur trace");
        runtime::report::Report::new(format_args!(
            "J{}x{}/h{}/d{}/L{load}/r{render_px}/o{:x}/t{}/k{}/u{}{marker}/s{}{sync}{blur}:{elapsed_us}",
            sl.width,
            sl.height,
            sl.target.handle,
            sl.draws,
            sl.ops,
            sl.textures,
            sl.texture_kib,
            sl.upload_kib,
            sl.sync_kib,
        ))
    }

    #[cfg(not(feature = "comparison"))]
    pub(crate) fn wait_error(&self, index: i32, status: u32) -> runtime::report::Report<96> {
        let job = &self.jobs[index as usize];
        runtime::report::job_error("WAIT_SEQNO", status, job.draws, job.width, job.height)
    }

    pub(crate) fn producing(&self, slot: usize, handle: u32) -> bool {
        self.pending[slot] && self.jobs[slot].target.handle == handle
    }

    // Only successful asynchronous submissions enter this queue. The native
    // job will be reused, so snapshot its destination and diagnostic fields.
    pub fn publish(&mut self, target: Buffer, sources: &Foreign, job: Publication) -> i32 {
        let slot = self.slots.current;
        let i = slot as usize;
        let (textures, texture_kib) = sources.trace(target.handle);
        self.jobs[i] = Flight {
            target,
            sequence: job.sequence,
            submitted: job.submitted,
            draws: job.draws,
            width: job.width,
            height: job.height,
            ops: job.ops,
            textures,
            texture_kib,
            upload_kib: job.small.wrapping_add(job.large) / 1024,
            sync_kib: (job.sync_bytes / 1024) as u32,
            post: job.post,
            user_sync: job.user_sync,
        };
        self.pending[i] = true;
        self.cache_readers[i] = job.big;
        self.slots = self.slots.submitted();
        slot
    }

    // Clear both flags before the native wait. Even if it fails the slot
    // must not be waited twice, or keep the shared upload cache pinned.
    pub fn start_wait(&mut self, index: i32) -> Wait {
        let i = index as usize;
        if !self.pending[i] {
            return Wait::Idle;
        }
        self.pending[i] = false;
        self.cache_readers[i] = false;
        let flight = &self.jobs[i];
        if !flight.post {
            Wait::Sequence
        } else if flight.target.no_post_sync {
            Wait::SkipSync
        } else {
            Wait::CacheSync
        }
    }

    // Handing out a sequence number never retires the job. A later flush
    // still waits for it, and a held clear cannot be represented by it.
    pub fn latest(&self, dead: bool, held: bool) -> u64 {
        let i = self.slots.last as usize;
        if !dead && !held && self.pending[i] {
            self.jobs[i].sequence
        } else {
            0
        }
    }
}

// Only the device operations can run with the slot borrowed. Failure
// recovery can change slot ownership and publish the open job's receipts.
pub trait Device {
    fn needs_wait(&self, target: &Buffer, post: bool) -> bool;
    fn now_us(&self) -> u64;
    fn wait(&self, sequence: u64) -> bool;
    fn now_ns(&self) -> u64;
    fn latency(&self, ns: u64);
    fn skipped(&self, bytes: u32);
    fn sync(&self, target: &Buffer) -> bool;
}

pub trait Completions {
    fn state(&mut self) -> (&mut Queue, &impl Device);
    fn parts(&self) -> u32;
    fn failed(&mut self, index: i32);
}

pub fn wait_slot(jobs: &mut impl Completions, index: i32) {
    let (queue, device) = jobs.state();
    let i = index as usize;
    let job = &queue.jobs[i];
    if !queue.pending[i] || !device.needs_wait(&job.target, job.post) {
        return;
    }
    let action = queue.start_wait(index);
    let job = &queue.jobs[i];
    let start = device.now_us();
    let mut ok = device.wait(job.sequence);
    if ok {
        if job.submitted != 0 {
            device.latency(device.now_ns().wrapping_sub(job.submitted));
        }
        match action {
            Wait::SkipSync => device.skipped(job.target.size),
            Wait::CacheSync => ok = device.sync(&job.target),
            Wait::Sequence | Wait::Idle => {}
        }
    }
    runtime::elapsed(start, device.now_us(), true);
    if !ok {
        jobs.failed(index);
    }
}

pub fn wait_all(jobs: &mut impl Completions, traced: bool) {
    let slots = jobs.state().0.slots;
    // A flush starts with the oldest job. For a traced submission, finish
    // every other slot before measuring the job just published.
    let start = if traced {
        slots.last + 1
    } else {
        slots.current
    };
    submission::visit(start, |index| wait_slot(jobs, index));
}

pub fn wait_dependencies(jobs: &mut impl Completions) -> bool {
    let parts = jobs.parts();
    wait_all(jobs, false);
    // Even a single failure can release shared passes without pausing the GPU.
    !runtime::dead() && jobs.parts() == parts
}

pub struct Closed {
    pub(crate) discard: bool,
    pub(crate) big: bool,
    pub(crate) clear: bool,
    pub(crate) failed: bool,
}

pub struct Outputs {
    pub(crate) target: Buffer,
    pub(crate) sync_bytes: u64,
    pub(crate) twin: u32,
    pub(crate) copy_only: bool,
    pub(crate) user_sync: bool,
}

#[repr(u32)]
pub enum Fault {
    Overflow,
    Synchronous,
    Asynchronous,
}

pub trait Commands {
    type Encoded;

    fn remember(&self, recording: &Recording) -> bool;
    fn trace_picture(&self, same: bool);
    fn encode(&self) -> Option<Self::Encoded>;
    fn destroy(&self);
    fn asynchronous(&self) -> bool;
    fn dependencies(&self, job: &Self::Encoded) -> bool;
    fn now_us(&self) -> u64;
    fn submit(&self, job: &Self::Encoded) -> bool;
    fn submit_async(&self, job: &Self::Encoded, post: &mut bool) -> u64;
    fn failed(&self, fault: Fault);
    fn publish(&self, sequence: u64);
    fn outputs(&self, job: &Self::Encoded) -> Outputs;
    fn sources(&self) -> &Foreign;
    fn note_write(&self, handle: u32, sequence: u64);
    fn tracing(&self) -> bool;
    fn wait_traced(&self);
    fn trace(&self, job: &Self::Encoded, slot: i32, elapsed_us: u64, big: bool);
}

pub fn finish(jobs: &mut impl Jobs, commands: &impl Commands, batch: Closed) {
    if batch.discard {
        commands.destroy();
        return;
    }
    if jobs.state().open.eligible(batch.clear, batch.failed) && !jobs.off(c"samepic") {
        // Record the new generation even when this picture can be skipped.
        let same = commands.remember(jobs.state().open);
        if commands.tracing() {
            commands.trace_picture(same);
        }
        if same {
            commands.destroy();
            return;
        }
    }
    submission::dispatch(
        || commands.encode(),
        || commands.destroy(),
        |job| {
            let asynchronous = commands.asynchronous();
            (!asynchronous || commands.dependencies(job)).then_some(asynchronous)
        },
        |job, asynchronous| {
            let start = commands.now_us();
            let mut post = false;
            let receipt = if asynchronous {
                commands.submit_async(job, &mut post)
            } else {
                // MF_PART_DONE for a successful synchronous job.
                u64::from(commands.submit(job))
            };
            runtime::elapsed(start, commands.now_us(), false);
            (receipt, post)
        },
        |job, asynchronous, sequence, post| {
            commands.publish(sequence);
            if !asynchronous {
                return;
            }
            let outputs = commands.outputs(job);
            if !outputs.copy_only {
                commands.note_write(outputs.target.handle, sequence);
            }
            if outputs.twin != 0 {
                commands.note_write(outputs.twin, sequence);
            }
            let submitted = jobs.clock();
            let state = jobs.state();
            let open = state.open;
            let publication = Publication {
                sequence,
                submitted,
                sync_bytes: outputs.sync_bytes,
                draws: open.progress.draws,
                width: open.target.width,
                height: open.target.height,
                ops: open.progress.ops,
                small: open.small,
                large: open.large,
                post,
                user_sync: outputs.user_sync,
                big: batch.big,
            };
            let index = state
                .queue
                .publish(outputs.target, commands.sources(), publication);
            if commands.tracing() {
                commands.wait_traced();
                commands.trace(
                    job,
                    index,
                    jobs.clock().wrapping_sub(submitted) / 1000,
                    batch.big,
                );
            }
        },
        |route| {
            commands.failed(match route {
                None => Fault::Overflow,
                Some(false) => Fault::Synchronous,
                Some(true) => Fault::Asynchronous,
            })
        },
    );
}

#[repr(C)]
pub struct Timing {
    pub(crate) total: u64,
    pub(crate) submission: u64,
    pub(crate) wait: u64,
    pub(crate) batches: u64,
}

impl Timing {
    // Failed calls contribute to the same counters as successful ones.
    pub fn elapsed(mut self, start: u64, end: u64, waiting: bool) -> Self {
        let us = end.wrapping_sub(start);
        self.total = self.total.wrapping_add(us);
        if waiting {
            self.wait = self.wait.wrapping_add(us);
        } else {
            self.submission = self.submission.wrapping_add(us);
            self.batches = self.batches.wrapping_add(1);
        }
        self
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Publication>() == 56 && align_of::<Publication>() == 8);
    assert!(offset_of!(Publication, sequence) == 0 && offset_of!(Publication, submitted) == 8);
    assert!(offset_of!(Publication, sync_bytes) == 16 && offset_of!(Publication, draws) == 24);
    assert!(offset_of!(Publication, width) == 28 && offset_of!(Publication, height) == 32);
    assert!(offset_of!(Publication, ops) == 36 && offset_of!(Publication, small) == 40);
    assert!(offset_of!(Publication, large) == 44 && offset_of!(Publication, post) == 48);
    assert!(offset_of!(Publication, user_sync) == 49 && offset_of!(Publication, big) == 50);
    assert!(size_of::<Flight>() == 128 && align_of::<Flight>() == 8);
    assert!(offset_of!(Flight, target) == 0 && offset_of!(Flight, sequence) == 72);
    assert!(offset_of!(Flight, submitted) == 80 && offset_of!(Flight, draws) == 88);
    assert!(offset_of!(Flight, width) == 92 && offset_of!(Flight, height) == 96);
    assert!(offset_of!(Flight, ops) == 100 && offset_of!(Flight, textures) == 104);
    assert!(offset_of!(Flight, texture_kib) == 108 && offset_of!(Flight, upload_kib) == 112);
    assert!(offset_of!(Flight, sync_kib) == 116 && offset_of!(Flight, post) == 120);
    assert!(offset_of!(Flight, user_sync) == 121);
    assert!(size_of::<Queue>() == 3136 && align_of::<Queue>() == 8);
    assert!(offset_of!(Queue, slots) == 0 && offset_of!(Queue, pending) == 16);
    assert!(offset_of!(Queue, cache_readers) == 40 && offset_of!(Queue, jobs) == 64);
    assert!(size_of::<Wait>() == 4 && align_of::<Wait>() == 4);
    assert!(size_of::<Timing>() == 32 && align_of::<Timing>() == 8);
    assert!(offset_of!(Timing, total) == 0 && offset_of!(Timing, submission) == 8);
    assert!(offset_of!(Timing, wait) == 16 && offset_of!(Timing, batches) == 24);
};
