//! Order desktop work, independent passes and deferred clears under g_lock.
//! Each native operation may change the state, including through a failed wait.
#![forbid(unsafe_code)]

#[cfg(test)]
pub(crate) mod tests;

use crate::batch::{self, Batch, SurfaceRef};
use crate::display::Target;
use crate::flight::Queue;
use crate::recording::Recording;
use crate::runtime;
use crate::schedule::{self, HeldClear, Status, Taken};
use crate::submission::Closing;
use core::ffi::CStr;

pub(crate) const QUEUE: u32 = 0;
pub(crate) const DRAIN: u32 = 1;
const FORCE: u32 = 2;
pub(crate) const SUBMIT: u32 = 3;
const SUBMIT_OPEN: u32 = 4;

pub struct State<'a> {
    pub open: &'a mut Recording,
    pub parked: &'a mut Recording,
    pub queue: &'a mut Queue,
    pub held: &'a mut HeldClear,
    pub cache: &'a mut bool,
    pub clear: Option<[f32; 4]>,
}

impl Batch {
    #[cfg(not(feature = "comparison"))]
    pub(crate) fn snapshot(
        state: &State<'_>,
        failed: bool,
        second_store: bool,
        copy: bool,
    ) -> Self {
        Self {
            parked: state.parked.active,
            active: state.open.active,
            draws: state.open.progress.draws != 0,
            failed,
            second_store,
            copy,
            large_cache: *state.cache,
            large_upload: state.open.large != 0,
        }
    }
}

impl State<'_> {
    pub fn status(&self) -> Status {
        schedule::status(
            &self.queue.pending,
            self.open.active,
            self.parked.active,
            self.held.active,
            runtime::dead(),
        )
    }

    fn closing(&self, forcing: bool) -> Closing {
        Closing {
            draws: self.open.progress.draws,
            clear: self.clear.is_some(),
            held: self.held.active,
            forcing,
            target: self.open.target.handle != 0,
        }
    }
}

// The job contains pointers into native storage. Moving it, retaining a
// surface and encoding a command list all require the original allocation.
// Never keep a borrow of State across one of these operations.
pub trait Jobs {
    fn state(&mut self) -> State<'_>;
    fn asynchronous(&self) -> bool;
    fn off(&self, word: &CStr) -> bool;
    fn copy_job(&mut self, restoring: bool);
    fn save_clear(&mut self);
    fn begin_clear(&mut self) -> bool;
    fn finish(&mut self, discard: bool, used_cache: bool);
    fn wait(&mut self);
    fn clock(&self) -> u64;
    fn elapsed(&self, ns: u64);
}

pub fn restore(jobs: &mut impl Jobs) {
    let state = jobs.state();
    if !state.parked.active {
        return;
    }
    if state.open.active {
        submit(jobs, QUEUE);
    }
    // A failed submission can release the parked job's shared passes.
    if jobs.state().parked.active {
        jobs.copy_job(true);
        let state = jobs.state();
        state.parked.transferred(&mut state.queue.slots, true);
    }
}

pub fn replay(jobs: &mut impl Jobs) {
    let state = jobs.state();
    if !state.held.active || runtime::dead() {
        return;
    }
    // Neither the displaced job nor this clear can reuse the held surface.
    state.held.active = false;
    if state.open.active {
        submit(jobs, FORCE);
    }
    if !runtime::dead() && jobs.begin_clear() {
        submit(jobs, FORCE);
    }
}

pub fn submit(jobs: &mut impl Jobs, mode: u32) -> bool {
    let plan = schedule::flush(mode, jobs.asynchronous());
    if plan.restore {
        restore(jobs);
    }
    if plan.force {
        replay(jobs);
    }
    // Both operations above can submit the open job.
    let state = jobs.state();
    let active = state.open.active;
    let had_work = active || (plan.wait && state.status().work);
    let empty = state.closing(plan.force).empty();
    if active
        && let Some(color) = state.clear
        && state.closing(plan.force).can_hold()
        && !jobs.off(c"clearfold")
    {
        let state = jobs.state();
        *state.held = HeldClear {
            generation: state.open.before,
            handle: state.open.target.handle,
            active: true,
            color,
        };
        state.open.close(state.cache);
        jobs.save_clear();
        return false;
    }

    let start = had_work.then(|| jobs.clock());
    if active {
        let state = jobs.state();
        let used_cache = state.open.close(state.cache);
        jobs.finish(empty, used_cache);
    }
    if plan.wait {
        jobs.wait();
    }
    if let Some(start) = start {
        jobs.elapsed(jobs.clock().wrapping_sub(start));
    }
    had_work
}

pub fn nowait(jobs: &mut impl Jobs) -> u64 {
    restore(jobs);
    if !jobs.state().status().nowait || !jobs.asynchronous() {
        return 0;
    }
    submit(jobs, QUEUE);
    let state = jobs.state();
    state.queue.latest(runtime::dead(), state.held.active)
}

// Query the diagnostic before the caller starts measuring the flush.
// The full path reacquires g_lock through the ordinary mfws_flush entry.
pub fn selective_flush(jobs: &impl Jobs) -> bool {
    !jobs.off(c"clearkeep")
}

pub fn flush_for(jobs: &mut impl Jobs, reads_held: impl FnOnce(&HeldClear) -> bool) -> bool {
    restore(jobs);
    let mut work = submit(jobs, QUEUE);
    let state = jobs.state();
    if state.held.active && reads_held(state.held) {
        replay(jobs);
        work = true;
    }
    work = work || jobs.state().status().work;
    jobs.wait();
    work
}

#[repr(u32)]
pub enum Clear {
    Reject,
    Replace,
    Begin,
}

pub fn clear(jobs: &mut impl Jobs, target: &Target) -> Clear {
    let open = jobs.state().open;
    let pass = schedule::clear_pass(open.active, open.progress.draws, open.target == *target);
    if pass.submit {
        submit(jobs, QUEUE);
    }
    if runtime::dead() {
        Clear::Reject
    } else if pass.replace {
        Clear::Replace
    } else if pass.begin {
        Clear::Begin
    } else {
        Clear::Reject
    }
}

pub fn take(jobs: &mut impl Jobs, target: &Target, held_matches: bool) -> bool {
    let state = jobs.state();
    let open = state.open.active && state.open.progress.draws == 0 && state.open.target == *target;
    let color = if open { state.clear.as_ref() } else { None };
    match state.held.take(runtime::dead(), held_matches, color) {
        Taken::None => false,
        Taken::Held => true,
        Taken::Open => {
            let used = state.open.close(state.cache);
            jobs.finish(true, used);
            true
        }
    }
}

// The first texture can prove a read outside the rendered tiles. Formats
// and auxiliary planes are deliberately absent from this raster comparison.
#[repr(C)]
#[derive(PartialEq)]
pub struct Raster {
    pub(crate) handle: u32,
    pub(crate) va: u32,
    pub(crate) offset: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pitch: u32,
}

impl From<&Target> for Raster {
    fn from(target: &Target) -> Self {
        Self {
            handle: target.handle,
            va: target.va,
            offset: target.offset,
            width: target.width,
            height: target.height,
            pitch: target.pitch,
        }
    }
}

pub fn reads_buffer(
    target: u32,
    dst: SurfaceRef,
    mut buffers: impl Iterator<Item = SurfaceRef>,
) -> bool {
    buffers.any(|bo| bo.handle != target && bo.aliases(dst))
}

pub fn passes(
    target: SurfaceRef,
    twin: u32,
    dst: SurfaceRef,
    reads: &[SurfaceRef],
    reads_dst: impl Fn() -> bool,
    untouched: impl Fn() -> bool,
    trace: Option<impl FnOnce(bool, bool, bool)>,
) -> bool {
    if let Some(report) = trace {
        let samples_target = reads.iter().take(2).any(|r| r.aliases(target));
        report(reads_dst(), samples_target, untouched());
    }
    batch::lets_pass(target, twin, dst, reads, reads_dst, untouched)
}

// Independent GPU work (no target key) must still submit the smaller job
// after parking. A draw can keep recording directly in the vacated slot.
pub fn switch(
    jobs: &mut impl Jobs,
    dst: Option<&Target>,
    candidate: Batch,
    pixels: u64,
    mut passes: impl FnMut(Raster) -> bool,
) {
    let state = jobs.state();
    let resume = state.parked.active && dst == Some(&state.parked.target);
    let target = schedule::Target {
        parked: state.parked.active,
        active: state.open.active,
        same_parked: resume,
        same_open: dst == Some(&state.open.target),
        passes: state.parked.active && !resume && passes(Raster::from(&state.parked.target)),
        before: dst.is_none(),
    };
    let plan = target.switch();
    if plan.restore {
        restore(jobs);
    }
    if plan.try_park {
        let open = jobs.state().open;
        let size = u64::from(open.target.width) * u64::from(open.target.height);
        let raster = Raster::from(&open.target);
        if candidate.can_park(size, pixels)
            && jobs.asynchronous()
            && passes(raster)
            && !jobs.off(c"park")
        {
            jobs.copy_job(false);
            let state = jobs.state();
            state.open.transferred(&mut state.queue.slots, false);
            if dst.is_some() {
                return;
            }
        }
    }
    if plan.submit {
        submit(jobs, if dst.is_some() { QUEUE } else { SUBMIT_OPEN });
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Raster>() == 24 && align_of::<Raster>() == 4);
    assert!(offset_of!(Raster, handle) == 0 && offset_of!(Raster, va) == 4);
    assert!(offset_of!(Raster, offset) == 8 && offset_of!(Raster, width) == 12);
    assert!(offset_of!(Raster, height) == 16 && offset_of!(Raster, pitch) == 20);
};
