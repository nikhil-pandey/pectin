//! Metal raster state for a V3D draw. The encoder retains the draw and its buffers.

#[cfg(test)]
pub(crate) mod parity;

use super::{MetalStencil, Stencil};
use core::mem::offset_of;

#[repr(C)]
#[derive(Default)]
pub(crate) struct Viewport {
    pub(crate) viewport: [f32; 6],
    pub(crate) scissor: [u32; 4],
    pub(crate) has_scissor: bool,
    pub(crate) empty: bool,
}

pub(crate) fn viewport(viewport: [f64; 6], enabled: bool, scissor: [u32; 4]) -> Viewport {
    let [x, y, width, height] = scissor;
    let empty = enabled && (width == 0 || height == 0);
    Viewport {
        viewport: viewport.map(|coordinate| coordinate as f32),
        // mf_draw takes half-open bounds. The original operands are uint32_t.
        scissor: if enabled && !empty {
            [x, y, x.wrapping_add(width), y.wrapping_add(height)]
        } else {
            [0; 4]
        },
        has_scissor: enabled && !empty,
        empty,
    }
}

#[repr(C)]
pub(crate) struct DepthStencil {
    pub(crate) depth_enable: bool,
    pub(crate) depth_write: bool,
    pub(crate) depth_bias_enable: bool,
    pub(crate) depth_bounds_enable: bool,
    pub(crate) stencil_enable: bool,
}

pub(crate) fn depth_stencil(
    has_depth: bool,
    has_stencil: bool,
    compare: u8,
    write: bool,
    bounds: bool,
    stencil: bool,
    bias: [f32; 2],
) -> DepthStencil {
    // Metal skips each test without its attachment. An always-passing depth
    // test is still needed for writes. Bounds apply to the stored depth.
    let depth_enable = has_depth && (compare != 7 || write);
    DepthStencil {
        depth_enable,
        depth_write: depth_enable && write,
        depth_bias_enable: bias[0] != 0.0 || bias[1] != 0.0,
        depth_bounds_enable: has_depth && bounds,
        stencil_enable: has_stencil && stencil,
    }
}

#[repr(C)]
pub(crate) struct StencilFaces {
    pub(crate) front: Stencil,
    pub(crate) back: Stencil,
    pub(crate) two_sided: bool,
}

pub(crate) fn stencil_faces(
    front: MetalStencil,
    back: MetalStencil,
    front_ref: u32,
    back_ref: u32,
) -> StencilFaces {
    // Compare after conversion. V3D uses only the low byte of each reference.
    let front = front.face(front_ref);
    let back = back.face(back_ref);
    let two_sided = front != back;
    StencilFaces {
        front,
        back,
        two_sided,
    }
}

#[repr(C)]
pub(crate) struct Raster {
    pub(crate) cull_mode: u8,
    pub(crate) front_ccw: bool,
    pub(crate) provoking_first: bool,
    pub(crate) wireframe: bool,
    pub(crate) wirepoints: bool,
    pub(crate) index_type: u8,
}

pub(crate) fn raster(cull: u8, winding: u8, last: bool, fill: u8, index_type: u8) -> Raster {
    Raster {
        cull_mode: match cull {
            1 | 2 => cull,
            _ => 0,
        },
        front_ccw: winding == 1,
        // Metal takes flat values from the first vertex. OpenGL may override it.
        provoking_first: !last,
        wireframe: fill != 0,
        wirepoints: fill == 2,
        index_type: u8::from(index_type == 1),
    }
}

const _: () = {
    assert!(size_of::<Viewport>() == 44 && align_of::<Viewport>() == 4);
    assert!(offset_of!(Viewport, viewport) == 0);
    assert!(offset_of!(Viewport, scissor) == 24);
    assert!(offset_of!(Viewport, has_scissor) == 40);
    assert!(offset_of!(Viewport, empty) == 41);
    assert!(size_of::<DepthStencil>() == 5 && align_of::<DepthStencil>() == 1);
    assert!(offset_of!(DepthStencil, depth_enable) == 0);
    assert!(offset_of!(DepthStencil, depth_write) == 1);
    assert!(offset_of!(DepthStencil, depth_bias_enable) == 2);
    assert!(offset_of!(DepthStencil, depth_bounds_enable) == 3);
    assert!(offset_of!(DepthStencil, stencil_enable) == 4);
    assert!(size_of::<StencilFaces>() == 15 && align_of::<StencilFaces>() == 1);
    assert!(offset_of!(StencilFaces, front) == 0);
    assert!(offset_of!(StencilFaces, back) == 7);
    assert!(offset_of!(StencilFaces, two_sided) == 14);
    assert!(size_of::<Raster>() == 6 && align_of::<Raster>() == 1);
    assert!(offset_of!(Raster, cull_mode) == 0);
    assert!(offset_of!(Raster, front_ccw) == 1);
    assert!(offset_of!(Raster, provoking_first) == 2);
    assert!(offset_of!(Raster, wireframe) == 3);
    assert!(offset_of!(Raster, wirepoints) == 4);
    assert!(offset_of!(Raster, index_type) == 5);
};
