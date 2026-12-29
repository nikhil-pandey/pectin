//! Attribute passes borrow the same native NIR cursor through the last
//! store. No shader definitions survive the pass.

use super::Scratch;
use crate::render::attributes::{Output, stencil_outputs};
use crate::sampling_nir::{Alu, Def, Pred};
use core::mem::{MaybeUninit, offset_of};

#[repr(C)]
struct Input<'a> {
    alu: Alu<'a>,
    value: Def<'a>,
}

#[repr(C)]
pub(super) struct Ops {
    point: for<'a> unsafe extern "C" fn(Scratch, &mut MaybeUninit<Input<'a>>) -> bool,
    size: for<'a> unsafe extern "C" fn(Scratch, Def<'a>) -> Def<'a>,
    position: unsafe extern "C" fn(Scratch, Def<'_>),
    stencil: for<'a> unsafe extern "C" fn(Scratch, bool, &mut MaybeUninit<Input<'a>>) -> bool,
    finish: unsafe extern "C" fn(Scratch, Option<Pred<'_>>, &[[Output; 2]; 2]),
}

const _: () = {
    assert!(size_of::<Input<'_>>() == 24 && align_of::<Input<'_>>() == 8);
    assert!(offset_of!(Input<'_>, alu) == 0 && offset_of!(Input<'_>, value) == 16);
    assert!(size_of::<Ops>() == 40 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, point) == 0 && offset_of!(Ops, size) == 8);
    assert!(offset_of!(Ops, position) == 16 && offset_of!(Ops, stencil) == 24);
    assert!(offset_of!(Ops, finish) == 32);
};

impl Ops {
    /// # Safety
    /// The private job owns the vertex shader and builder. A successful
    /// point query supplies a scalar widened to 32 bits, a live builder
    /// and synchronous ALU operations for this shader.
    pub(super) unsafe fn point(&self, job: Scratch) {
        let mut input = MaybeUninit::uninit();
        // SAFETY: The job retains the cursor and both output variables.
        if !unsafe { (self.point)(job, &mut input) } {
            return;
        }
        // SAFETY: Success initialized both fields with live handles.
        let Input { alu, value } = unsafe { input.assume_init() };
        let point = alu.point_size(value);
        // SAFETY: The store consumes the widened size in this shader and
        // loads the validated four-component position at the same cursor.
        let position = unsafe { (self.size)(job, point.size) };
        let adjusted = alu.point_position(position, point.hidden);
        // SAFETY: The final store completes the pass before cursor reuse.
        unsafe { (self.position)(job, adjusted) };
    }

    /// # Safety
    /// The private job owns the fragment shader and builder. Step zero
    /// clears stencil and steps one through eight select a writable bit.
    /// A successful stencil query initializes a live cursor and integer
    /// stencil value in that shader.
    pub(super) unsafe fn stencil(&self, job: Scratch, step: u32) {
        let mut input = MaybeUninit::uninit();
        // SAFETY: The job records the stencil variable even if the pass
        // does not require an initial load and discard.
        let discard = if unsafe { (self.stencil)(job, step != 0, &mut input) } {
            // SAFETY: The callback initialized both fields on success.
            let Input { alu, value } = unsafe { input.assume_init() };
            Some(alu.stencil_discard(value, step))
        } else {
            None
        };
        // SAFETY: The callback applies the optional predicate to this
        // shader and reads the output table synchronously.
        unsafe { (self.finish)(job, discard, &stencil_outputs(step)) };
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// The fixture supplies an exclusive compile job containing the selected
/// vertex or fragment clone and the same callbacks as the compiler.
// SAFETY: Sole comparison adapter for the existing attribute fixture.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_test_attributes(ops: &Ops, job: Scratch, stencil: bool, step: u32) {
    if stencil {
        // SAFETY: The fixture supplies a fragment clone and steps 0 to 8.
        unsafe { ops.stencil(job, step) };
    } else {
        // SAFETY: The fixture supplies a vertex clone.
        unsafe { ops.point(job) };
    }
}
