//! Shared descriptors for the scalar reference and the compositor workload.
use super::entry_ffi;
use crate::drawing_ffi::{ClientDraw, Source, submit};
use core::ptr::{from_ref, null_mut};

#[derive(Default)]
pub(super) struct Texture {
    pub base: *const u8,
    pub width: i32,
    pub height: i32,
    pub pitch: i32,
    pub format: i32,
    pub normalized: i32,
    pub linear: i32,
    pub alpha: *const u8,
    pub alpha_pitch: i32,
    pub matrix: *const f32,
    pub chroma_width: i32,
    pub chroma_height: i32,
}

#[derive(Default)]
pub(super) struct Picture<'a> {
    pub x0: i32,
    pub y0: i32,
    pub x1: i32,
    pub y1: i32,
    pub uv: [[f32; 4]; 2],
    pub color: [f32; 4],
    pub op: i32,
    pub inputs: [i32; 2],
    pub textures: [Option<&'a Texture>; 2],
    pub blend: i32,
    pub blend_state: [u8; 6],
    pub write_mask: u8,
    pub texfn: i32,
    pub tf: [f32; 12],
    pub vcm_ok: i32,
    pub vcm: [f32; 20],
    pub vcm_p: [f32; 2],
    pub bvcm_ok: i32,
    pub bvcm: [f32; 20],
    pub bvcm_p: [f32; 2],
    pub unbounded: i32,
    pub st: [[f32; 12]; 2],
    pub glass: [f32; 3],
    pub glass_ok: i32,
    pub blur_off: [f32; 16],
    pub blur_w: [f32; 8],
    pub blur_edr: f32,
    pub blur_taps: i32,
    pub blur_div_a: i32,
    pub blur_sym: i32,
    pub vb: [f32; 14],
    pub vb_edr: f32,
    pub hk: [f32; 28],
    pub sdf_k: f32,
}

impl Picture<'_> {
    /// # Safety
    /// Supply the active source slots indicated by the reference texture
    /// pointers. Lend all CPU sources through staging and retain GPU buffers
    /// on the connection through completion.
    pub(super) unsafe fn encode(&self, conn: u32, dst: &Source, sources: &[Source]) -> i32 {
        let vertices = core::array::from_fn::<_, 4, _>(|i| {
            let x = if i & 1 == 0 { self.x0 } else { self.x1 };
            let y = if i < 2 { self.y0 } else { self.y1 };
            let u = 2 * (i & 1);
            let v = (i & 2) + 1;
            let [r, g, b, a] = self.color;
            [
                x as f32,
                y as f32,
                self.uv[0][u],
                self.uv[0][v],
                self.uv[1][u],
                self.uv[1][v],
                r,
                g,
                b,
                a,
            ]
        });
        let textures = core::array::from_fn(|i| {
            if self.textures[i].is_none() {
                Source::default()
            } else {
                sources[i].clone()
            }
        });
        let draw = ClientDraw {
            dst: dst.clone(),
            op: self.op,
            inputs: self.inputs,
            textures,
            blend: self.blend,
            blend_state: self.blend_state,
            write_mask: self.write_mask,
            texfn: self.texfn,
            tf: self.tf,
            vcm_ok: self.vcm_ok,
            vcm: self.vcm,
            vcm_p: self.vcm_p,
            bvcm_ok: self.bvcm_ok,
            bvcm: self.bvcm,
            bvcm_p: self.bvcm_p,
            unbounded: self.unbounded,
            st: self.st,
            glass: self.glass,
            glass_ok: self.glass_ok,
            blur_off: self.blur_off,
            blur_w: self.blur_w,
            blur_edr: self.blur_edr,
            blur_taps: self.blur_taps,
            blur_div_a: self.blur_div_a,
            blur_sym: self.blur_sym,
            vb: self.vb,
            vb_edr: self.vb_edr,
            hk: self.hk,
            sdf_k: self.sdf_k,
            clip_x1: dst.width as i32,
            clip_y1: dst.height as i32,
            verts: vertices.as_ptr().cast(),
            count: 4,
            strip: 1,
            ..ClientDraw::default()
        };
        // SAFETY: All four vertices and the client record remain live through
        // staging. The caller retains each backing allocation until retirement.
        unsafe {
            submit(
                entry_ffi::draw_ops(),
                conn,
                from_ref(&draw).cast(),
                null_mut(),
            )
        }
    }
}
