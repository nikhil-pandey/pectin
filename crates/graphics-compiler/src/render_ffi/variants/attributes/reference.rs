//! Original point-size and stencil lowering from attributes_reference.inc
//! at 1666b124, adapted from graphics/compiler/mfcs.c at 9ae9698.
//! Use only the Mesa variable, builder and pass primitives.

use super::{Input, Ops, Pass, Scratch};
use core::mem::MaybeUninit;

/// # Safety
/// Supply the original vertex shader with no other outstanding builders.
pub(in crate::render_ffi::variants) unsafe fn point(ops: &Ops, job: Scratch) {
    // SAFETY: The native job retains both output variables. All SSA
    // definitions belong to its builder until the final position store.
    unsafe {
        let size = (ops.find)(job, false, 12);
        let position = (ops.find)(job, false, 0);
        let (Some(size), Some(position)) = (size, position) else {
            return;
        };
        if !(ops.scalar)(size) || (ops.components)(position) != 4 || (ops.bits)(position) != 32 {
            return;
        }
        let mut input = MaybeUninit::uninit();
        let bits = (ops.begin)(job, false, size, &mut input);
        let Input { alu: b, mut value } = input.assume_init();
        if bits != 32 {
            value = (ops.convert)(job, value, 32).unwrap();
        }
        // Apple clamps NaN and +infinity to 511. V3D's one-pixel minimum
        // requires moving a sub-sixteenth point outside the clip volume.
        let nan = b.fneu(value, value);
        let max = b.imm_float(511.);
        let clamped = b.fmin(value, b.imm_float(511.));
        let value = b.bcsel(nan, max, clamped);
        let hidden = b.flt(value, b.imm_float(1. / 16.));
        let stored = if bits == 32 {
            value
        } else {
            (ops.convert)(job, value, bits).unwrap()
        };
        let p = (ops.size)(job, size, stored, position).unwrap();
        let result = b.bcsel(hidden, b.imm_vec4(-4., -4., 0.5, 1.), p);
        (ops.position)(job, position, result);
    }
}

/// # Safety
/// Supply the original fragment shader and a step from zero through eight.
pub(in crate::render_ffi::variants) unsafe fn stencil(ops: &Ops, job: Scratch, step: u32) {
    // SAFETY: The variable list is stationary during mode changes. Cleanup
    // happens only after this pass has finished reading the last variable.
    unsafe {
        let stencil = (ops.find)(job, true, 1);
        if let Some(out) = stencil
            && step != 0
        {
            let mut input = MaybeUninit::uninit();
            (ops.begin)(job, true, out, &mut input);
            let Input { alu: b, value } = input.assume_init();
            let mask = b.iand_imm(value, 1 << (step - 1));
            (ops.demote)(job, b.ieq_imm(mask, 0));
        }
        let mut previous = None;
        let mut location = 0;
        while let Some(output) = (ops.next)(job, previous, &mut location) {
            previous = Some(output);
            if Some(output) != stencil && step == 0 {
                continue;
            }
            // The sample mask keeps its outputs_written bit.
            (ops.temporary)(job, output, location != 3);
        }
        for pass in [
            Pass::FragmentProgress,
            Pass::FixDerefs,
            Pass::LowerGlobals,
            Pass::LowerVars,
        ] {
            (ops.pass)(job, pass);
        }
    }
}
