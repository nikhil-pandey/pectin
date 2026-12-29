//! Native mfws_draw and mfws_surface layouts checked in drawing.h.
//! Client fields can be uninitialized. Read individual fields through raw
//! pointers and never create a reference to a whole draw or surface.

use super::Draw;
use crate::batch::SurfaceRef;
use crate::compositor::{BGRA8, X420, XR10_2P, YCC_2P};
use crate::drawing::Stages;
use crate::geometry_ffi::Vertex;
use crate::stage::{self, BLUR, COPY_CLAMP, CS_BLUR, CS_CAP_DS, HDR_BACKDROP_QUARTER};
use crate::validation::Surface;
#[cfg(not(feature = "comparison"))]
use crate::{
    compositor::Image,
    drawing::{Fields, Texture},
    storage::{self, Client},
    upload_ffi::Upload,
};
use core::ffi::CStr;
use core::mem::offset_of;

#[repr(C)]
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

impl ClientDraw {
    /// # Safety
    /// The initialized client lends fs, texfn and the fields selected by
    /// those stages. Only supported texture inputs require a blend mode.
    pub(super) unsafe fn stages(draw: Draw) -> Option<Stages> {
        let draw = draw.cast::<Self>();
        // SAFETY: Shorthand fragments do not initialize the explicit stages.
        // Only explicit blur initializes its tap count and symmetry here.
        let inputs = unsafe {
            let fs = (*draw).fs;
            let (op, kinds) = if fs == 0 {
                ((*draw).op, (*draw).inputs)
            } else {
                (0, [0; 2])
            };
            let (taps, symmetry) = if op == BLUR {
                ((*draw).blur_taps, (*draw).blur_sym)
            } else {
                (0, 0)
            };
            stage::normalise(fs, op, kinds, (*draw).texfn, taps, symmetry)?
        };
        Stages::resolve(
            inputs,
            // SAFETY: Only active slots are queried. Old BGRA8 images use
            // the byte width to distinguish R8. Other formats need no bpp.
            |slot| unsafe {
                let source = &raw const (*draw).textures[slot];
                let fmt = (*source).fmt;
                (fmt, if fmt == BGRA8 { (*source).bpp } else { 0 })
            },
            // SAFETY: Resolve requests blend after all selected formats.
            || unsafe { (*draw).blend },
        )
    }

    /// # Safety
    /// Supply the same live draw that produced these stages. It must lend
    /// the destination fields and the active copy or compute blur settings.
    pub(super) unsafe fn validate(draw: Draw, stages: &Stages) -> Result<(), &'static CStr> {
        let draw = draw.cast::<Self>();
        // SAFETY: Stage normalization succeeded. Read neither the inactive
        // stage arguments nor any of the destination's texture-only fields.
        unsafe {
            let dst = &raw const (*draw).dst;
            let surface = Source::surface(dst, (*dst).fmt, false);
            let edge = match stages.op {
                COPY_CLAMP | CS_CAP_DS | HDR_BACKDROP_QUARTER => (*draw).copy_edge,
                _ => 0,
            };
            let taps = if stages.op == CS_BLUR {
                (*draw).blur_taps
            } else {
                0
            };
            surface.target(stages.op, (*draw).blend, edge, taps, stages.formats)
        }
    }

    #[cfg(not(feature = "comparison"))]
    /// # Safety
    /// Supply a live client draw and one of its active texture slots.
    pub(super) unsafe fn texture(draw: Draw, slot: usize) -> *const Source {
        // SAFETY: Stages limits slot to 0 or 1. This takes the address only.
        unsafe { &raw const (*draw.cast::<Self>()).textures[slot] }
    }
}

impl Source {
    /// # Safety
    /// Supply the active descriptor fields for the resolved format and use.
    /// A CPU image needs no GPU address. Only live mip and plane descriptors
    /// lend the corresponding layout fields.
    unsafe fn surface(src: *const Self, fmt: i32, texture: bool) -> Surface {
        // SAFETY: Each branch selects just the fields projected by
        // surface_fields in validation.h. No whole source borrow is formed.
        unsafe {
            let handle = (*src).reference.handle;
            let mut surface = Surface {
                handle,
                va: if handle != 0 { (*src).va } else { 0 },
                offset: if handle != 0 { (*src).offset } else { 0 },
                width: (*src).width,
                height: (*src).height,
                pitch: (*src).pitch,
                len: (*src).len,
                bpp: if texture { 0 } else { (*src).bpp },
                fmt,
                ..Surface::default()
            };
            let ycc = matches!(fmt, YCC_2P | X420);
            if fmt == XR10_2P || (texture && ycc) {
                surface.alpha_pitch = (*src).alpha_pitch;
                if handle != 0 {
                    surface.alpha_offset = (*src).alpha_offset;
                } else if texture {
                    surface.alpha_cpu = u32::from(!(*src).alpha_cpu.is_null());
                }
                if ycc {
                    surface.chroma_width = (*src).chroma_width;
                    surface.chroma_height = (*src).chroma_height;
                }
            }
            if texture {
                surface.cpu = u32::from(handle == 0 && !(*src).cpu.is_null());
                surface.mip = u32::from((*src).next_mix > 0.0);
                if handle != 0 && surface.mip != 0 {
                    surface.normalized = u32::from((*src).normalized != 0);
                    surface.linear = u32::from((*src).linear != 0);
                    surface.next_width = (*src).next_width;
                    surface.next_height = (*src).next_height;
                    surface.next_pitch = (*src).next_pitch;
                    surface.next_offset = (*src).next_offset;
                }
            }
            surface
        }
    }
}

#[cfg(not(feature = "comparison"))]
impl Source {
    /// # Safety
    /// Supply a CPU-backed image of the resolved format. Only two-plane
    /// video images initialize the chroma dimensions.
    unsafe fn image(src: *const Self, fmt: i32) -> Image {
        // SAFETY: A selected texture always lends its base dimensions.
        unsafe {
            let (chroma_width, chroma_height) = if matches!(fmt, YCC_2P | X420) {
                ((*src).chroma_width, (*src).chroma_height)
            } else {
                (0, 0)
            };
            Image {
                width: (*src).width,
                height: (*src).height,
                chroma_width,
                chroma_height,
                fmt,
            }
        }
    }

    /// # Safety
    /// Supply one active image for texture validation. A CPU image also
    /// lends the original pointer identities and pitches for snapshot lookup.
    pub(super) unsafe fn fields(src: *const Self, format: i32) -> Fields {
        // SAFETY: The caller resolved this slot and its format before use.
        let surface = unsafe { Self::surface(src, format, true) };
        let mut source = storage::Source::default();
        if surface.handle == 0 {
            // SAFETY: Storage keys use integer addresses only. Keep the
            // second plane pitch even when the client pointer is null.
            unsafe {
                source.image = Self::image(src, format);
                source.pitch = (*src).pitch;
                source.cpu = (*src).cpu.addr();
                if source.image.two_planes() {
                    source.alpha_pitch = (*src).alpha_pitch;
                    source.alpha_cpu = (*src).alpha_cpu.addr();
                }
            }
        }
        Fields { surface, source }
    }

    /// # Safety
    /// Supply a validated BO texture with the layout and tracking fields
    /// required by client_texture, including both plane layout words.
    pub(super) unsafe fn binding(src: *const Self) -> Texture {
        // SAFETY: All BO-backed textures lend the surface identity, generation
        // and sync flag. Texture bindings never read the target post-sync flag.
        unsafe {
            Texture {
                client: Client {
                    handle: (*src).reference.handle,
                    va: (*src).va,
                    size: (*src).len,
                    surface_id: (*src).reference.surface_id,
                    generation: (*src).generation,
                    clean: (*src).clean != 0,
                    ..Client::default()
                },
                offset: (*src).offset,
                pitch: (*src).pitch,
                alpha_offset: (*src).alpha_offset,
                alpha_pitch: (*src).alpha_pitch,
            }
        }
    }

    /// # Safety
    /// Supply a validated CPU image that remains readable through comparison
    /// or upload. Preserve original pointer provenance for the actual copies.
    pub(super) unsafe fn upload(src: *const Self, format: i32) -> Upload {
        // SAFETY: Only two-plane images supply a second pointer. upload_data
        // uses zero pitch when that pointer is null.
        unsafe {
            let image = Self::image(src, format);
            let second = if image.two_planes() {
                (*src).alpha_cpu
            } else {
                core::ptr::null()
            };
            Upload {
                image,
                pitch: (*src).pitch,
                second_pitch: if second.is_null() {
                    0
                } else {
                    (*src).alpha_pitch
                },
                pixels: (*src).cpu,
                second,
            }
        }
    }
}
