// SPDX-License-Identifier: MIT
//! Single and paired changes from drivers/display/hdmi_kms_bcm2712.cpp at
//! 51663b3b. Only borrow the caller's timing during validation. The native
//! notification may overwrite it as soon as preparation returns.
#![deny(unsafe_code)]

use crate::link::completion::{Bus, ModeSetResult};
use crate::link::drive::{Engine, Output, Target, Values};
use crate::link::prepare::{Draft, Session, prepare};
use crate::modes::Timing;
use core::mem::MaybeUninit;
use pectin_platform_mailbox_channel::Mailbox;

#[repr(C)]
pub struct Request<'a, B> {
    timing: *const Timing,
    target: &'a mut Target,
    io: Option<&'a B>,
    result: &'a mut MaybeUninit<ModeSetResult>,
}

const _: () = {
    type Native = Request<'static, super::Phy>;
    assert!(size_of::<Native>() == 32 && align_of::<Native>() == 8);
    assert!(
        core::mem::offset_of!(Native, timing) == 0 && core::mem::offset_of!(Native, target) == 8
    );
    assert!(core::mem::offset_of!(Native, io) == 16 && core::mem::offset_of!(Native, result) == 24);
};

#[cfg(test)]
impl<'a, B> Request<'a, B> {
    /// # Safety
    /// Keep the caller cell unchanged until the notification releases
    /// the preflight borrow. The callback may then reuse the timing.
    #[allow(
        unsafe_code,
        reason = "Model a caller-owned timing reused during notification"
    )]
    pub unsafe fn borrowed(
        timing: &'a core::cell::Cell<Timing>,
        target: &'a mut Target,
        io: &'a B,
        result: &'a mut MaybeUninit<ModeSetResult>,
    ) -> Self {
        Self {
            timing: timing.as_ptr(),
            target,
            io: Some(io),
            result,
        }
    }
}

struct Mode<'a, B> {
    timing: *const Timing,
    target: &'a mut Target,
    io: Option<&'a B>,
    result: &'a mut ModeSetResult,
}

impl<'a, B> Mode<'a, B> {
    fn begin(request: &'a mut Request<'_, B>) -> Self {
        Self {
            timing: request.timing,
            target: request.target,
            io: request.io,
            result: request.result.write(ModeSetResult::default()),
        }
    }

    #[allow(
        unsafe_code,
        reason = "Borrow the native timing only until notification"
    )]
    fn draft<'b>(&'b mut self, values: &'b mut Values) -> Draft<'b> {
        Draft {
            // SAFETY: The native session lends its live timing until the
            // notification. The scripted caller follows the same rule.
            // This borrow ends before entering the callback.
            timing: unsafe { &*self.timing },
            target: self.target,
            values,
        }
    }

    fn output<'b>(&'b mut self, values: &'b Values) -> Output<'b, B> {
        Output {
            io: self.io,
            target: self.target,
            values,
            result: self.result,
        }
    }
}

pub fn program<B: Bus>(
    engine: Option<&mut Engine>,
    session: &impl Session,
    mailbox: &impl Mailbox,
    primary: u32,
    first: &mut Request<'_, B>,
    second: Option<&mut Request<'_, B>>,
    notify: impl FnOnce(),
) -> bool {
    // Failed lock acquisition must still clear both reports before return.
    let mut first = Mode::begin(first);
    let mut second = second.map(Mode::begin);
    let Some(engine) = engine else { return false };
    let mut values = Values::default();
    let mut peer = Values::default();
    let Some(plan) = prepare(
        engine,
        session,
        mailbox,
        primary,
        &mut first.draft(&mut values),
        second.as_mut().map(|mode| mode.draft(&mut peer)).as_mut(),
    ) else {
        return false;
    };
    if second.is_none() {
        notify();
        if !engine.ready.get(primary as usize).copied().unwrap_or(false) {
            first.io = None;
        }
    }
    engine.drive(
        primary,
        mailbox,
        plan,
        &mut first.output(&values),
        second.as_mut().map(|mode| mode.output(&peer)).as_mut(),
    )
}
