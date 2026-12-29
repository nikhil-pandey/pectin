//! Metal system values and point coverage during render specialization.
#![forbid(unsafe_code)]

use crate::sampling_nir::{Alu, Def, Pred};

pub(crate) struct PointSize<'a> {
    pub(crate) size: Def<'a>,
    pub(crate) hidden: Pred<'a>,
}

impl<'a> Alu<'a> {
    pub(crate) fn base_vertex(self) -> Def<'a> {
        // V3D lacks this system value. Render stages reuse the grid offset
        // in the parameter block (RP_PARAM_BASE_VERTEX in mfcs.c).
        self.parameter(0, 1)
    }

    pub(crate) fn point_size(self, size: Def<'a>) -> PointSize<'a> {
        // Match tests/graphics/mfcs/pt_capture.m, including NaN and +infinity.
        let size = self.bcsel(
            self.fneu(size, size),
            self.imm_float(511.0),
            self.fmin(size, self.imm_float(511.0)),
        );
        PointSize {
            size,
            hidden: self.flt(size, self.imm_float(1.0 / 16.0)),
        }
    }

    pub(crate) fn point_position(self, position: Def<'a>, hidden: Pred<'a>) -> Def<'a> {
        // V3D clamps to at least one pixel. Move smaller, invisible points
        // outside the clip window. As in the original pass, sizes between
        // 1/16 and 1 draw one pixel, and negative sizes draw nothing.
        self.bcsel(hidden, self.imm_vec4(-4.0, -4.0, 0.5, 1.0), position)
    }

    pub(crate) fn point_coord(self, coord: Def<'a>) -> Def<'a> {
        // pointCoordYFlipEnabled selects a lower-left origin.
        self.vec2(
            self.channel(coord, 0),
            self.fsub_imm(1.0, self.channel(coord, 1)),
        )
    }

    pub(crate) fn stencil_discard(self, value: Def<'a>, step: u32) -> Pred<'a> {
        // V3D cannot write stencil in a fragment shader. After the initial
        // clear, draw once per writable bit and discard pixels missing it.
        let bit = 1u32 << (step - 1);
        self.ieq_imm(self.iand_imm(value, u64::from(bit)), 0)
    }
}

#[repr(u8)]
pub(crate) enum Output {
    Keep,
    Temporary,
    ClearWritten,
}

// Indexed by whether the output is the stencil variable, then by whether
// its location is the sample mask. Mesa walks the variable list once.
pub(crate) fn stencil_outputs(step: u32) -> [[Output; 2]; 2] {
    [false, true].map(|stencil| [false, true].map(|mask| stencil_output(step, stencil, mask)))
}

fn stencil_output(step: u32, stencil: bool, sample_mask: bool) -> Output {
    if step == 0 && !stencil {
        Output::Keep
    } else if sample_mask {
        // The original pass retains the sample mask in outputs_written.
        Output::Temporary
    } else {
        Output::ClearWritten
    }
}
