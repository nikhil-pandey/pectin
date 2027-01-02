//! Native mfws_draw and mfws_surface layouts checked in drawing.h.
//! Client fields can be uninitialized. Read individual fields through raw
//! pointers and never create a reference to a whole draw or surface.

#![forbid(unsafe_code)]

use crate::batch::SurfaceRef;
use crate::geometry::Vertex;
use core::mem::offset_of;

pub(super) type Draw = *const core::ffi::c_void;

#[repr(C)]
#[cfg_attr(
    any(test, native_failure_test, native_shared_jobs, native_window_test),
    derive(Default, Clone)
)]
pub(crate) struct Source {
    pub(crate) reference: SurfaceRef,
    pub(crate) va: u32,
    pub(crate) offset: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pitch: u32,
    pub(super) len: u32,
    pub(super) bpp: u32,
    pub(super) fmt: i32,
    pub(crate) normalized: i32,
    pub(super) linear: i32,
    pub(super) next_width: u32,
    pub(super) next_height: u32,
    pub(super) next_pitch: u32,
    pub(super) next_offset: u32,
    pub(crate) next_mix: f32,
    pub(super) cpu: *const u8,
    pub(super) alpha_offset: u32,
    pub(super) alpha_pitch: u32,
    pub(super) alpha_cpu: *const u8,
    pub(super) chroma_width: u32,
    pub(super) chroma_height: u32,
    pub(super) matrix: [f32; 12],
    pub(super) program: u32,
    pub(super) parameters: *const f32,
    pub(super) clamp: u8,
    pub(super) clean: u8,
    pub(super) no_post_sync: u8,
    pub(super) generation: u64,
}

const _: () = {
    assert!(size_of::<Source>() == 184 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, reference) == 0 && offset_of!(Source, va) == 8);
    assert!(offset_of!(Source, offset) == 12 && offset_of!(Source, width) == 16);
    assert!(offset_of!(Source, height) == 20 && offset_of!(Source, pitch) == 24);
    assert!(offset_of!(Source, len) == 28 && offset_of!(Source, bpp) == 32);
    assert!(offset_of!(Source, fmt) == 36 && offset_of!(Source, normalized) == 40);
    assert!(offset_of!(Source, linear) == 44 && offset_of!(Source, next_width) == 48);
    assert!(offset_of!(Source, next_height) == 52 && offset_of!(Source, next_pitch) == 56);
    assert!(offset_of!(Source, next_offset) == 60 && offset_of!(Source, next_mix) == 64);
    assert!(offset_of!(Source, cpu) == 72 && offset_of!(Source, alpha_offset) == 80);
    assert!(offset_of!(Source, alpha_pitch) == 84 && offset_of!(Source, alpha_cpu) == 88);
    assert!(offset_of!(Source, chroma_width) == 96 && offset_of!(Source, chroma_height) == 100);
    assert!(offset_of!(Source, matrix) == 104 && offset_of!(Source, program) == 152);
    assert!(offset_of!(Source, parameters) == 160 && offset_of!(Source, clamp) == 168);
    assert!(offset_of!(Source, clean) == 169 && offset_of!(Source, no_post_sync) == 170);
    assert!(offset_of!(Source, generation) == 176);
};

#[repr(C)]
#[cfg_attr(
    any(test, native_failure_test, native_shared_jobs, native_window_test),
    derive(Default)
)]
pub(crate) struct ClientDraw {
    pub(super) dst: Source,
    pub(super) fs: i32,
    pub(super) op: i32,
    pub(super) inputs: [i32; 2],
    pub(super) textures: [Source; 2],
    pub(super) blend: i32,
    pub(super) blend_state: [u8; 6],
    pub(super) st: [[f32; 12]; 2],
    pub(super) glass: [f32; 3],
    pub(super) glass_ok: i32,
    pub(super) glass_cm: [f32; 12],
    pub(super) glass_op: f32,
    pub(super) glass_mlc: f32,
    pub(super) glass_cm_ok: i32,
    pub(super) texfn: i32,
    pub(super) tf: [f32; 12],
    pub(super) vcm_ok: i32,
    pub(super) vcm: [f32; 20],
    pub(super) vcm_p: [f32; 2],
    pub(super) bvcm_ok: i32,
    pub(super) bvcm: [f32; 20],
    pub(super) bvcm_p: [f32; 2],
    pub(super) blur_off: [f32; 16],
    pub(super) blur_w: [f32; 8],
    pub(super) blur_edr: f32,
    pub(super) blur_taps: i32,
    pub(super) blur_div_a: i32,
    pub(super) blur_sym: i32,
    pub(super) vb: [f32; 14],
    pub(super) vb_edr: f32,
    pub(super) hk: [f32; 28],
    pub(super) sdf_k: f32,
    pub(super) copy_rc: [f32; 4],
    pub(super) copy_edge: i32,
    pub(super) write_mask: u8,
    pub(super) unbounded: i32,
    pub(super) clip_x0: i32,
    pub(super) clip_y0: i32,
    pub(super) clip_x1: i32,
    pub(super) clip_y1: i32,
    pub(super) verts: *const Vertex,
    pub(super) vok: *const u8,
    pub(super) count: u32,
    pub(super) strip: i32,
}

const _: () = {
    assert!(size_of::<ClientDraw>() == 1344 && align_of::<ClientDraw>() == 8);
    assert!(offset_of!(ClientDraw, dst) == 0 && offset_of!(ClientDraw, fs) == 184);
    assert!(offset_of!(ClientDraw, op) == 188 && offset_of!(ClientDraw, inputs) == 192);
    assert!(offset_of!(ClientDraw, textures) == 200 && offset_of!(ClientDraw, blend) == 568);
    assert!(offset_of!(ClientDraw, blend_state) == 572 && offset_of!(ClientDraw, st) == 580);
    assert!(offset_of!(ClientDraw, glass) == 676 && offset_of!(ClientDraw, glass_ok) == 688);
    assert!(offset_of!(ClientDraw, glass_cm) == 692 && offset_of!(ClientDraw, glass_op) == 740);
    assert!(offset_of!(ClientDraw, glass_mlc) == 744 && offset_of!(ClientDraw, glass_cm_ok) == 748);
    assert!(offset_of!(ClientDraw, texfn) == 752 && offset_of!(ClientDraw, tf) == 756);
    assert!(offset_of!(ClientDraw, vcm_ok) == 804 && offset_of!(ClientDraw, vcm) == 808);
    assert!(offset_of!(ClientDraw, vcm_p) == 888 && offset_of!(ClientDraw, bvcm_ok) == 896);
    assert!(offset_of!(ClientDraw, bvcm) == 900 && offset_of!(ClientDraw, bvcm_p) == 980);
    assert!(offset_of!(ClientDraw, blur_off) == 988 && offset_of!(ClientDraw, blur_w) == 1052);
    assert!(offset_of!(ClientDraw, blur_edr) == 1084 && offset_of!(ClientDraw, blur_taps) == 1088);
    assert!(offset_of!(ClientDraw, blur_div_a) == 1092 && offset_of!(ClientDraw, blur_sym) == 1096);
    assert!(offset_of!(ClientDraw, vb) == 1100 && offset_of!(ClientDraw, vb_edr) == 1156);
    assert!(offset_of!(ClientDraw, hk) == 1160 && offset_of!(ClientDraw, sdf_k) == 1272);
    assert!(offset_of!(ClientDraw, copy_rc) == 1276 && offset_of!(ClientDraw, copy_edge) == 1292);
    assert!(
        offset_of!(ClientDraw, write_mask) == 1296 && offset_of!(ClientDraw, unbounded) == 1300
    );
    assert!(offset_of!(ClientDraw, clip_x0) == 1304 && offset_of!(ClientDraw, clip_y0) == 1308);
    assert!(offset_of!(ClientDraw, clip_x1) == 1312 && offset_of!(ClientDraw, clip_y1) == 1316);
    assert!(offset_of!(ClientDraw, verts) == 1320 && offset_of!(ClientDraw, vok) == 1328);
    assert!(offset_of!(ClientDraw, count) == 1336 && offset_of!(ClientDraw, strip) == 1340);
};
