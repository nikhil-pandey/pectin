//! Scheduling under the WindowServer compositor lock. Native jobs can fail
//! during submission, so a decision only describes the next operation.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

use crate::submission::SLOTS;

#[repr(C)]
pub struct HeldClear {
    pub(crate) generation: u64,
    pub(crate) handle: u32,
    pub active: bool,
    pub(crate) color: [f32; 4],
}

#[repr(C)]
pub struct Pass {
    pub(crate) generation: u64,
    pub(crate) fold: bool,
    pub(crate) submit: bool,
}

impl HeldClear {
    // A second clear replaces the held color but retains the generation from
    // before either clear. A different view of this BO must see the old clear.
    pub fn begin(&mut self, handle: u32, generation: u64, same: bool, load: bool) -> Pass {
        let consume = self.active && same;
        let submit = self.active && !same && handle == self.handle;
        if consume {
            self.active = false;
        }
        Pass {
            generation: if consume && self.generation != 0 {
                self.generation
            } else {
                generation
            },
            fold: consume && load,
            submit,
        }
    }

    pub fn needed(&self, handle: u32, same: bool, reads: &[u32]) -> bool {
        self.active && ((!same && handle == self.handle) || reads.contains(&self.handle))
    }

    // A transparent clear can be transferred to the caller's render pass.
    // Prefer the held clear, leaving a second open clear alone.
    pub fn take(&mut self, dead: bool, same: bool, open: Option<&[f32; 4]>) -> Taken {
        if dead {
            Taken::None
        } else if self.active && same && self.color == [0.0; 4] {
            self.active = false;
            Taken::Held
        } else if open == Some(&[0.0; 4]) {
            Taken::Open
        } else {
            Taken::None
        }
    }
}

#[repr(u32)]
pub enum Taken {
    None,
    Held,
    Open,
}

// A draw or clear can resume an older desktop batch. Independent GPU work
// (submit_before) must submit the open batch even if no target changes.
#[repr(C)]
pub struct Target {
    pub(crate) parked: bool,
    pub(crate) active: bool,
    pub(crate) same_parked: bool,
    pub(crate) same_open: bool,
    pub(crate) passes: bool,
    pub(crate) before: bool,
}

#[repr(C)]
pub struct Switch {
    pub(crate) restore: bool,
    pub(crate) submit: bool,
    pub(crate) try_park: bool,
}

impl Target {
    pub fn switch(self) -> Switch {
        let restore = self.parked && (self.same_parked || !self.passes);
        let submit = if self.before {
            true
        } else if restore {
            !self.same_parked
        } else {
            self.active && !self.same_open
        };
        Switch {
            restore,
            submit,
            try_park: submit && !self.parked,
        }
    }
}

#[repr(C)]
pub struct ClearPass {
    pub(crate) submit: bool,
    pub(crate) replace: bool,
    pub(crate) begin: bool,
}

pub fn clear_pass(active: bool, draws: u32, same: bool) -> ClearPass {
    let submit = active && draws != 0;
    ClearPass {
        submit,
        replace: active && !submit && same,
        begin: !active || submit,
    }
}

#[repr(C)]
pub struct Flush {
    pub(crate) restore: bool,
    pub(crate) force: bool,
    pub(crate) wait: bool,
}

// A normal target change may hold back a clear. Emitting a held clear must
// disable this for both the displaced job and the clear itself. Only an
// explicit flush or a synchronous submit waits for the entire queue.
pub fn flush(request: u32, asynchronous: bool) -> Flush {
    const QUEUE: u32 = 0;
    const DRAIN: u32 = 1;
    const SUBMIT: u32 = 3;
    const SUBMIT_OPEN: u32 = 4;
    let wait = request == DRAIN || (!asynchronous && matches!(request, SUBMIT | SUBMIT_OPEN));
    Flush {
        restore: wait || request == SUBMIT,
        force: request != QUEUE,
        wait,
    }
}

pub type Pending = [bool; SLOTS as usize];

#[repr(C)]
pub struct Status {
    pub(crate) work: bool,
    pub(crate) fused: bool,
    pub(crate) pending: bool,
    pub(crate) nowait: bool,
}

pub fn status(slots: &Pending, active: bool, parked: bool, held: bool, dead: bool) -> Status {
    // A held clear by itself does not count as work for flush timing.
    let work = active || slots.contains(&true);
    Status {
        work,
        fused: !dead && (active || parked),
        pending: !dead && (work || parked || held),
        nowait: !dead && active && !held,
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<HeldClear>() == 32 && align_of::<HeldClear>() == 8);
    assert!(offset_of!(HeldClear, generation) == 0 && offset_of!(HeldClear, handle) == 8);
    assert!(offset_of!(HeldClear, active) == 12 && offset_of!(HeldClear, color) == 16);
    assert!(size_of::<Pass>() == 16 && align_of::<Pass>() == 8);
    assert!(offset_of!(Pass, generation) == 0 && offset_of!(Pass, fold) == 8);
    assert!(offset_of!(Pass, submit) == 9);
    assert!(size_of::<Taken>() == 4 && align_of::<Taken>() == 4);
    assert!(size_of::<Target>() == 6 && align_of::<Target>() == 1);
    assert!(offset_of!(Target, parked) == 0 && offset_of!(Target, active) == 1);
    assert!(offset_of!(Target, same_parked) == 2 && offset_of!(Target, same_open) == 3);
    assert!(offset_of!(Target, passes) == 4 && offset_of!(Target, before) == 5);
    assert!(size_of::<Switch>() == 3 && align_of::<Switch>() == 1);
    assert!(offset_of!(Switch, restore) == 0 && offset_of!(Switch, submit) == 1);
    assert!(offset_of!(Switch, try_park) == 2);
    assert!(size_of::<ClearPass>() == 3 && align_of::<ClearPass>() == 1);
    assert!(offset_of!(ClearPass, submit) == 0 && offset_of!(ClearPass, replace) == 1);
    assert!(offset_of!(ClearPass, begin) == 2);
    assert!(size_of::<Flush>() == 3 && align_of::<Flush>() == 1);
    assert!(offset_of!(Flush, restore) == 0 && offset_of!(Flush, force) == 1);
    assert!(offset_of!(Flush, wait) == 2);
    assert!(size_of::<Pending>() == 24 && align_of::<Pending>() == 1);
    assert!(size_of::<Status>() == 4 && align_of::<Status>() == 1);
    assert!(offset_of!(Status, work) == 0 && offset_of!(Status, fused) == 1);
    assert!(offset_of!(Status, pending) == 2 && offset_of!(Status, nowait) == 3);
};
