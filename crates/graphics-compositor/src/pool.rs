//! Start a compositor job in a retired slot, or link an AIR pass into the
//! active job. The caller holds the compositor lock throughout.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use crate::display::{Displays, Scanout, Target};
use crate::order::{self, Jobs};
use crate::recording::Receipt;
use crate::runtime;
use crate::storage::Raster;
use core::ffi::CStr;

#[repr(C)]
pub struct Source {
    pub(crate) generation: u64,
    pub(crate) surface: u32,
    pub(crate) same_clear: bool,
}

pub trait Pool {
    fn target(&self) -> Target;
    fn source(&self, target: &Target) -> Source;
    fn wait(&self, slot: i32);
    fn create(
        &self,
        target: &Target,
        raster: Raster,
        twin: Option<&Scanout>,
        clear: Option<&[f32; 4]>,
    ) -> bool;
    fn configure(&self, paired: bool, bbox: bool, tile_cover: bool);
    fn destroy(&self, fault: Option<&CStr>);
}

pub fn begin(
    jobs: &mut impl Jobs,
    pool: &impl Pool,
    displays: &Displays,
    target: Target,
    mut clear: Option<[f32; 4]>,
) -> bool {
    let source = pool.source(&target);
    let pass = jobs.state().held.begin(
        target.handle,
        source.generation,
        source.same_clear,
        clear.is_none(),
    );
    if pass.fold {
        clear = Some(jobs.state().held.color);
    } else if pass.submit {
        order::replay(jobs);
    }
    // Replay can submit work and rotate the pool. Only now is the incoming
    // slot known. Its previous user must retire before any BO can be reused.
    let slot = jobs.state().queue.slots.current;
    pool.wait(slot);
    if runtime::dead() {
        return false;
    }

    let raster = target.raster();
    // BGRA8 can store its tiles twice. A half-float display needs the second
    // render target at job creation, before any draws are recorded.
    let twin = if raster.twin && target.handle != 0 && !jobs.off(c"onepass") {
        displays.find(&target)
    } else {
        None
    };
    if !pool.create(&target, raster, twin, clear.as_ref()) {
        pool.destroy(Some(c"job begin failed"));
        return false;
    }
    let load = clear.is_none();
    pool.configure(twin.is_some(), load, load && !jobs.off(c"tilecover"));
    jobs.state()
        .open
        .begin(target, source.surface, pass.generation);
    true
}

fn shareable(jobs: &mut impl Jobs, target: &Target, adding: bool) -> bool {
    let state = jobs.state();
    state.open.can_share(target, state.held.active, adding)
}

pub fn submit_others(jobs: &mut impl Jobs, pool: &impl Pool) {
    order::restore(jobs);
    if !shareable(jobs, &pool.target(), false) {
        order::submit(jobs, order::SUBMIT);
    }
}

pub fn join(
    jobs: &mut impl Jobs,
    pool: &impl Pool,
    displays: &Displays,
    initialized: bool,
    receipt: Option<Receipt>,
    mut attach: impl FnMut() -> Option<u32>,
) -> bool {
    if !initialized || runtime::dead() {
        return false;
    }
    let Some(receipt) = receipt else {
        return false;
    };
    order::restore(jobs);
    let target = pool.target();
    let draws = if shareable(jobs, &target, true)
        && let Some(draws) = attach()
    {
        draws
    } else {
        // An otherwise compatible job may lack enough command or BO space.
        // Submit it and try once more in a freshly opened pass.
        order::submit(jobs, order::SUBMIT);
        if runtime::dead() || !begin(jobs, pool, displays, target, None) {
            return false;
        }
        let Some(draws) = attach() else {
            jobs.state().open.active = false;
            pool.destroy(None);
            return false;
        };
        draws
    };
    // Both branches have a free receipt slot. Retain the receipt only after
    // the native job accepted the part, including all its buffer dependencies.
    jobs.state().open.add(receipt, draws);
    true
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Source>() == 16 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, generation) == 0);
    assert!(offset_of!(Source, surface) == 8 && offset_of!(Source, same_clear) == 12);
};
