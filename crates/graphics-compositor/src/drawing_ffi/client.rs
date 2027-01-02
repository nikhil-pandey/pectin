//! Validation and texture bindings for the active client draw.
use super::descriptor::{ClientDraw, Draw, Source};
use crate::compositor::{BGRA8, X420, XR10_2P, YCC_2P};
use crate::drawing::Stages;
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
        // SAFETY: Read only the fields initialized for this backing and
        // texture or target role. No whole source borrow is formed.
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
