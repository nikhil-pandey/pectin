//! Drive mutable Mesa passes on a stationary per-job shader cursor.
//! Mesa validation, debug hooks and metadata handling use V3D’s native/nir_cursor.h.
//!
//! Adapted from Mesa 26.3.2 src/compiler/nir/nir.h and nir_builder.h.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
#![allow(
    unsafe_code,
    reason = "Synchronous Mesa cursor with private job storage"
)]

use crate::sampling_nir::{Alu, lower};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

type Ptr = *mut c_void;

#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Kind {
    Compute,
    Fragment,
    Vertex,
    Partial,
    Place,
    Pack,
    Config,
    Values,
    Xr,
    Point,
    Base,
}

pub(crate) type Open = for<'a> unsafe extern "C" fn(Ptr, Kind, &mut MaybeUninit<Pass<'a>>);

#[repr(C)]
struct Ops {
    next: unsafe extern "C" fn(Ptr, bool) -> Option<NonNull<c_void>>,
    finish: unsafe extern "C" fn(Ptr) -> bool,
    textures: *const c_void,
}

#[repr(C)]
pub(crate) struct Pass<'a> {
    cursor: Ptr,
    ops: &'a Ops,
    pub(crate) alu: Alu<'a>,
    pub(crate) context: *const c_void,
}

const _: () = {
    assert!(size_of::<Ops>() == 24 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, next) == 0 && offset_of!(Ops, finish) == 8);
    assert!(offset_of!(Ops, textures) == 16);
    assert!(size_of::<Pass>() == 32 && align_of::<Pass>() == 8);
    assert!(offset_of!(Pass, cursor) == 0 && offset_of!(Pass, ops) == 8);
    assert!(offset_of!(Pass, alu) == 16 && offset_of!(Pass, context) == 24);
};

impl Pass<'_> {
    /// # Safety
    /// Visit only the current instruction with this job's builder. Each
    /// visit must finish before requesting the next item, including when
    /// it fails. No callbacks or definitions may escape the traversal.
    /// The visitor must not reenter this cursor or unwind through Mesa.
    pub(crate) unsafe fn run(self, mut visit: impl FnMut(Ptr) -> bool) -> bool {
        let mut changed = false;
        // SAFETY: The native job and cursor stay live through finish.
        // next accounts for the previous edit before entering another
        // function. Neither errors nor a successful edit end the pass early.
        while let Some(instr) = unsafe { (self.ops.next)(self.cursor, changed) } {
            changed = visit(instr.as_ptr());
        }
        // SAFETY: Every function has now reported its progress. Complete
        // the original Mesa debug envelope even for an empty or skipped pass.
        unsafe { (self.ops.finish)(self.cursor) }
    }
}

/// # Safety
/// Choose a kind supported by this job. Hold its private shader and
/// cursor exclusively for 'a. Run the returned pass once before any other
/// use of the job. Interpret context only as the selected kind's table.
pub(crate) unsafe fn begin<'a>(open: Open, job: Ptr, kind: Kind) -> Pass<'a> {
    let mut pass = MaybeUninit::uninit();
    // SAFETY: The matching native entry initializes a stationary cursor,
    // stage tables and all synchronous operations before returning.
    unsafe {
        open(job, kind, &mut pass);
        pass.assume_init()
    }
}

/// # Safety
/// The requested texture stage must own a private clone and an initialized
/// lowering context, retained exclusively through the entire traversal.
pub(crate) unsafe fn textures(open: Open, job: Ptr, kind: Kind) -> bool {
    // SAFETY: Texture stages supply the lowering context and texture table
    // for the same acquisition, consumed by this single traversal.
    unsafe {
        let pass = begin(open, job, kind);
        lower::run(pass.context, pass.ops.textures, pass)
    }
}
