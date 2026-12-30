//! Attribute passes borrow the same native NIR cursor through the last
//! store. No shader definitions survive the pass.

use super::Scratch;
use crate::render::attributes::{Output, stencil_output};
use crate::sampling_nir::{Alu, Def, Pred};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

type Variable = NonNull<c_void>;

// Locations checked against Mesa in native/attribute_pass.h.
const POSITION: i32 = 0;
const POINT_SIZE: i32 = 12;
const STENCIL: i32 = 1;
const SAMPLE_MASK: i32 = 3;

#[repr(u8)]
enum Pass {
    FragmentProgress,
    FixDerefs,
    LowerGlobals,
    LowerVars,
    RemoveDeadCode,
    RemoveDeadOutputs,
    LowerVertexReturns,
}

#[repr(C)]
struct Input<'a> {
    alu: Alu<'a>,
    value: Def<'a>,
}

#[repr(C)]
pub(super) struct Ops {
    find: unsafe extern "C" fn(Scratch, bool, i32) -> Option<Variable>,
    scalar: unsafe extern "C" fn(Variable) -> bool,
    components: unsafe extern "C" fn(Variable) -> u32,
    bits: unsafe extern "C" fn(Variable) -> u32,
    begin:
        for<'a> unsafe extern "C" fn(Scratch, bool, Variable, &mut MaybeUninit<Input<'a>>) -> u32,
    convert: for<'a> unsafe extern "C" fn(Scratch, Def<'a>, u32) -> Option<Def<'a>>,
    size: for<'a> unsafe extern "C" fn(Scratch, Variable, Def<'a>, Variable) -> Option<Def<'a>>,
    position: unsafe extern "C" fn(Scratch, Variable, Def<'_>),
    demote: unsafe extern "C" fn(Scratch, Pred<'_>),
    next: unsafe extern "C" fn(Scratch, Option<Variable>, &mut i32) -> Option<Variable>,
    temporary: unsafe extern "C" fn(Scratch, Variable, bool),
    pass: unsafe extern "C" fn(Scratch, Pass),
}

const _: () = {
    assert!(size_of::<Input<'_>>() == 24 && align_of::<Input<'_>>() == 8);
    assert!(offset_of!(Input<'_>, alu) == 0 && offset_of!(Input<'_>, value) == 16);
    assert!(size_of::<Ops>() == 96 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, find) == 0 && offset_of!(Ops, scalar) == 8);
    assert!(offset_of!(Ops, components) == 16 && offset_of!(Ops, bits) == 24);
    assert!(offset_of!(Ops, begin) == 32 && offset_of!(Ops, convert) == 40);
    assert!(offset_of!(Ops, size) == 48 && offset_of!(Ops, position) == 56);
    assert!(offset_of!(Ops, demote) == 64 && offset_of!(Ops, next) == 72);
    assert!(offset_of!(Ops, temporary) == 80 && offset_of!(Ops, pass) == 88);
};

impl Ops {
    /// # Safety
    /// The private job owns the validated XR clone. The instruction
    /// visitor and all of its borrowed output handles have expired.
    pub(super) unsafe fn clean_xr(&self, job: Scratch) {
        // SAFETY: These consecutive passes operate on the same private clone.
        unsafe {
            (self.pass)(job, Pass::RemoveDeadCode);
            (self.pass)(job, Pass::RemoveDeadOutputs);
        }
    }

    /// # Safety
    /// The job holds a fresh vertex clone with no outstanding cursors.
    pub(super) unsafe fn lower_returns(&self, job: Scratch) {
        // SAFETY: This runs before opening the base vertex visitor.
        unsafe { (self.pass)(job, Pass::LowerVertexReturns) };
    }

    /// # Safety
    /// The private job owns the vertex shader and builder. Both output
    /// variables remain linked and valid through the final store. The
    /// builder callbacks supply live definitions in this shader.
    pub(super) unsafe fn point(&self, job: Scratch) {
        // SAFETY: Both queries inspect the same unchanged vertex graph.
        let (Some(size), Some(position)) = (unsafe {
            (
                (self.find)(job, false, POINT_SIZE),
                (self.find)(job, false, POSITION),
            )
        }) else {
            return;
        };
        // SAFETY: Query the bit width only after checking the vector shape.
        if !unsafe {
            (self.scalar)(size) && (self.components)(position) == 4 && (self.bits)(position) == 32
        } {
            return;
        }
        let mut input = MaybeUninit::uninit();
        // SAFETY: Loading the selected scalar initializes both fields and
        // reports its original width. The cursor stays live through the stores.
        let bits = unsafe { (self.begin)(job, false, size, &mut input) };
        // SAFETY: The begin callback populated both fields unconditionally.
        let Input { alu, value } = unsafe { input.assume_init() };
        let value = if bits == 32 {
            value
        } else {
            // SAFETY: The source is the live floating point scalar just loaded.
            unsafe { (self.convert)(job, value, 32) }.expect("Mesa failed to widen point size")
        };
        let point = alu.point_size(value);
        let result = if bits == 32 {
            point.size
        } else {
            // SAFETY: Restore the original scalar width before the store.
            unsafe { (self.convert)(job, point.size, bits) }
                .expect("Mesa failed to restore point size")
        };
        // SAFETY: Store first, then load the checked four-component position.
        let value = unsafe { (self.size)(job, size, result, position) }
            .expect("Mesa failed to load position");
        let adjusted = alu.point_position(value, point.hidden);
        // SAFETY: The final store completes the pass before cursor reuse.
        unsafe { (self.position)(job, position, adjusted) };
    }

    /// # Safety
    /// The private job owns the fragment shader and builder. Step zero
    /// clears stencil and steps one through eight select a writable bit.
    /// Mode changes preserve the variable list until cleanup begins.
    pub(super) unsafe fn stencil(&self, job: Scratch, step: u32) {
        // SAFETY: The job keeps the stencil variable live through the walk.
        let stencil = unsafe { (self.find)(job, true, STENCIL) };
        if let Some(out) = stencil.filter(|_| step != 0) {
            let mut input = MaybeUninit::uninit();
            // SAFETY: Load the integer stencil variable at the fragment exit.
            unsafe { (self.begin)(job, true, out, &mut input) };
            // SAFETY: The load initialized both the builder and definition.
            let Input { alu, value } = unsafe { input.assume_init() };
            let discard = alu.stencil_discard(value, step);
            // SAFETY: Consume the predicate at the same cursor.
            unsafe { (self.demote)(job, discard) };
        }

        let mut previous = None;
        let mut location = 0;
        // SAFETY: Each output remains linked even when made temporary.
        while let Some(out) = unsafe { (self.next)(job, previous, &mut location) } {
            previous = Some(out);
            let clear = match stencil_output(step, Some(out) == stencil, location == SAMPLE_MASK) {
                Output::Keep => continue,
                Output::Temporary => false,
                Output::ClearWritten => true,
            };
            // SAFETY: Only the current output changes mode. Native code
            // clears its written bit while the location is still live.
            unsafe { (self.temporary)(job, out, clear) };
        }
        // SAFETY: All variable and instruction handles have expired. These
        // passes may now rewrite dereferences and unlink temporary variables.
        unsafe {
            (self.pass)(job, Pass::FragmentProgress);
            (self.pass)(job, Pass::FixDerefs);
            (self.pass)(job, Pass::LowerGlobals);
            (self.pass)(job, Pass::LowerVars);
        }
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
