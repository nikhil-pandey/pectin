//! UBO 1 for a WindowServer draw. The picture hash covers the full
//! reservation, including the unwritten tail of each color program block.
#![forbid(unsafe_code)]

use crate::compositor::{X420, YCC_2P, YCC422, YCC422_YF};
use crate::stage;
use core::mem::MaybeUninit;

pub(crate) const STRIDE: usize = 1024;
pub(crate) const PROGRAM_BYTES: usize = 6 * 7 * 16;
pub(crate) const SB_VCM: i32 = 5;

// Opaque copies preserve partially written arrays and all floating-point bit
// patterns. Only the values used in arithmetic cross the ABI as numbers.
type Word = MaybeUninit<f32>;
type Words<const N: usize> = [Word; N];
type Byte = MaybeUninit<u8>;

#[repr(C)]
#[derive(Default)]
pub(crate) struct TextureInput<'a> {
    pub(crate) format: i32,
    pub(crate) normalized: i32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pitch: u32,
    pub(crate) alpha_off: u32,
    pub(crate) alpha_pitch: u32,
    pub(crate) c_width: u32,
    pub(crate) c_height: u32,
    pub(crate) next_mix: f32,
    pub(crate) next: [u32; 4],
    pub(crate) ycc: Option<&'a Words<12>>,
    pub(crate) program: Option<&'a [Byte; PROGRAM_BYTES]>,
}

#[repr(C)]
pub(crate) struct Input<'a> {
    pub(crate) op: i32,
    pub(crate) texfn: i32,
    pub(crate) sb: i32,
    pub(crate) mask: u32,
    pub(crate) glass_ok: i32,
    pub(crate) glass_cm_ok: i32,
    pub(crate) vcm_ok: i32,
    pub(crate) bvcm_ok: i32,
    pub(crate) taps: i32,
    pub(crate) edge: i32,
    pub(crate) blend_state: &'a [Byte; 6],
    pub(crate) st: &'a [Words<12>; 2],
    pub(crate) glass: &'a Words<3>,
    pub(crate) glass_cm: &'a Words<12>,
    pub(crate) glass_op: &'a Word,
    pub(crate) glass_mlc: &'a Word,
    pub(crate) tf: &'a Words<12>,
    pub(crate) vcm: &'a Words<20>,
    pub(crate) vcm_p: &'a Words<2>,
    pub(crate) bvcm: &'a Words<20>,
    pub(crate) bvcm_p: &'a Words<2>,
    pub(crate) blur_off: &'a Words<16>,
    pub(crate) blur_w: &'a Words<8>,
    pub(crate) blur_edr: &'a Word,
    pub(crate) vb: &'a Words<14>,
    pub(crate) vb_edr: &'a Word,
    pub(crate) hk: &'a Words<28>,
    pub(crate) sdf_k: &'a Word,
    pub(crate) copy_rc: &'a Words<4>,
    pub(crate) tex: [TextureInput<'a>; 2],
}

#[repr(C)]
struct Texture {
    sx: f32,
    sy: f32,
    fw: f32,
    fh: f32,
    w: i32,
    h: i32,
    pitch: i32,
    last2: i32,
}

#[repr(C)]
struct Level {
    w: i32,
    h: i32,
    pitch: i32,
    offset: i32,
}

#[repr(C)]
pub(crate) struct Params {
    tex: [Texture; 2],
    blend: [[Byte; 4]; 8],
    vcm: Words<20>,
    vcm_p: Words<2>,
    vcm_ok: i32,
    pad0: i32,
    bvcm: Words<20>,
    bvcm_p: Words<2>,
    bvcm_ok: i32,
    pad1: i32,
    tf: Words<12>,
    st: [Words<12>; 2],
    glass: Words<3>,
    glass_ok: i32,
    blur_crop: [f32; 4],
    blur_off: Words<16>,
    blur_w: Words<8>,
    blur_edr: Word,
    cs_outside: i32,
    cs_n: i32,
    cs_inv_n2: f32,
    alpha_off: [i32; 2],
    alpha_pitch: [i32; 2],
    vb: Words<14>,
    vb_edr: Word,
    pad_vb: f32,
    hk: Words<28>,
    sdf_k: Word,
    next_mix: [f32; 2],
    pad_sdf: f32,
    copy_rc: Words<4>,
    glass_cm: Words<12>,
    glass_op: Word,
    glass_mlc: Word,
    glass_cm_ok: i32,
    pad_gcm: i32,
    ycc: [Words<12>; 2],
    ycc2p: [[f32; 4]; 2],
    next: [Level; 2],
}

// Shader byte offsets come from the same record the upload path writes.
// The comparison workload keeps its own constants.
#[cfg(not(native_compositor_unit))]
pub(crate) mod shader {
    use super::{Params, STRIDE};
    use core::mem::offset_of;

    macro_rules! offsets {
        ($($field:ident),+ $(,)?) => {
            pub(crate) struct Offsets {
                $(pub $field: u32,)+
                pub param_stride: u32,
            }
            pub(crate) const OFFSETS: Offsets = Offsets {
                $($field: offset_of!(Params, $field) as u32,)+
                param_stride: STRIDE as u32,
            };
        };
    }

    offsets! {
        blend, bvcm, bvcm_ok, sdf_k, tf, hk, tex, alpha_off, alpha_pitch,
        ycc, ycc2p, next, next_mix, blur_crop, st, vcm, vcm_ok, glass, blur_off,
        blur_w, blur_edr, cs_n, vb, vb_edr, copy_rc, glass_cm, glass_op,
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Texture>() == 32 && align_of::<Texture>() == 4);
    assert!(offset_of!(Texture, sx) == 0);
    assert!(offset_of!(Texture, sy) == 4);
    assert!(offset_of!(Texture, fw) == 8);
    assert!(offset_of!(Texture, fh) == 12);
    assert!(offset_of!(Texture, w) == 16);
    assert!(offset_of!(Texture, h) == 20);
    assert!(offset_of!(Texture, pitch) == 24);
    assert!(offset_of!(Texture, last2) == 28);
    assert!(size_of::<Level>() == 16 && align_of::<Level>() == 4);
    assert!(offset_of!(Level, w) == 0);
    assert!(offset_of!(Level, h) == 4);
    assert!(offset_of!(Level, pitch) == 8);
    assert!(offset_of!(Level, offset) == 12);
    assert!(size_of::<Params>() == 1024 && align_of::<Params>() == 4);
    assert!(offset_of!(Params, tex) == 0);
    assert!(offset_of!(Params, blend) == 64);
    assert!(offset_of!(Params, vcm) == 96);
    assert!(offset_of!(Params, vcm_p) == 176);
    assert!(offset_of!(Params, vcm_ok) == 184);
    assert!(offset_of!(Params, pad0) == 188);
    assert!(offset_of!(Params, bvcm) == 192);
    assert!(offset_of!(Params, bvcm_p) == 272);
    assert!(offset_of!(Params, bvcm_ok) == 280);
    assert!(offset_of!(Params, pad1) == 284);
    assert!(offset_of!(Params, tf) == 288);
    assert!(offset_of!(Params, st) == 336);
    assert!(offset_of!(Params, glass) == 432);
    assert!(offset_of!(Params, glass_ok) == 444);
    assert!(offset_of!(Params, blur_crop) == 448);
    assert!(offset_of!(Params, blur_off) == 464);
    assert!(offset_of!(Params, blur_w) == 528);
    assert!(offset_of!(Params, blur_edr) == 560);
    assert!(offset_of!(Params, cs_outside) == 564);
    assert!(offset_of!(Params, cs_n) == 568);
    assert!(offset_of!(Params, cs_inv_n2) == 572);
    assert!(offset_of!(Params, alpha_off) == 576);
    assert!(offset_of!(Params, alpha_pitch) == 584);
    assert!(offset_of!(Params, vb) == 592);
    assert!(offset_of!(Params, vb_edr) == 648);
    assert!(offset_of!(Params, pad_vb) == 652);
    assert!(offset_of!(Params, hk) == 656);
    assert!(offset_of!(Params, sdf_k) == 768);
    assert!(offset_of!(Params, next_mix) == 772);
    assert!(offset_of!(Params, pad_sdf) == 780);
    assert!(offset_of!(Params, copy_rc) == 784);
    assert!(offset_of!(Params, glass_cm) == 800);
    assert!(offset_of!(Params, glass_op) == 848);
    assert!(offset_of!(Params, glass_mlc) == 852);
    assert!(offset_of!(Params, glass_cm_ok) == 856);
    assert!(offset_of!(Params, pad_gcm) == 860);
    assert!(offset_of!(Params, ycc) == 864);
    assert!(offset_of!(Params, ycc2p) == 960);
    assert!(offset_of!(Params, next) == 992);
    assert!(size_of::<TextureInput>() == 72 && align_of::<TextureInput>() == 8);
    assert!(offset_of!(TextureInput, format) == 0);
    assert!(offset_of!(TextureInput, normalized) == 4);
    assert!(offset_of!(TextureInput, width) == 8);
    assert!(offset_of!(TextureInput, height) == 12);
    assert!(offset_of!(TextureInput, pitch) == 16);
    assert!(offset_of!(TextureInput, alpha_off) == 20);
    assert!(offset_of!(TextureInput, alpha_pitch) == 24);
    assert!(offset_of!(TextureInput, c_width) == 28);
    assert!(offset_of!(TextureInput, c_height) == 32);
    assert!(offset_of!(TextureInput, next_mix) == 36);
    assert!(offset_of!(TextureInput, next) == 40);
    assert!(offset_of!(TextureInput, ycc) == 56);
    assert!(offset_of!(TextureInput, program) == 64);
    assert!(size_of::<Input>() == 336 && align_of::<Input>() == 8);
    assert!(offset_of!(Input, op) == 0);
    assert!(offset_of!(Input, texfn) == 4);
    assert!(offset_of!(Input, sb) == 8);
    assert!(offset_of!(Input, mask) == 12);
    assert!(offset_of!(Input, glass_ok) == 16);
    assert!(offset_of!(Input, glass_cm_ok) == 20);
    assert!(offset_of!(Input, vcm_ok) == 24);
    assert!(offset_of!(Input, bvcm_ok) == 28);
    assert!(offset_of!(Input, taps) == 32);
    assert!(offset_of!(Input, edge) == 36);
    assert!(offset_of!(Input, blend_state) == 40);
    assert!(offset_of!(Input, st) == 48);
    assert!(offset_of!(Input, glass) == 56);
    assert!(offset_of!(Input, glass_cm) == 64);
    assert!(offset_of!(Input, glass_op) == 72);
    assert!(offset_of!(Input, glass_mlc) == 80);
    assert!(offset_of!(Input, tf) == 88);
    assert!(offset_of!(Input, vcm) == 96);
    assert!(offset_of!(Input, vcm_p) == 104);
    assert!(offset_of!(Input, bvcm) == 112);
    assert!(offset_of!(Input, bvcm_p) == 120);
    assert!(offset_of!(Input, blur_off) == 128);
    assert!(offset_of!(Input, blur_w) == 136);
    assert!(offset_of!(Input, blur_edr) == 144);
    assert!(offset_of!(Input, vb) == 152);
    assert!(offset_of!(Input, vb_edr) == 160);
    assert!(offset_of!(Input, hk) == 168);
    assert!(offset_of!(Input, sdf_k) == 176);
    assert!(offset_of!(Input, copy_rc) == 184);
    assert!(offset_of!(Input, tex) == 192);
};

impl Params {
    fn texture(
        &mut self,
        slot: usize,
        source: &TextureInput<'_>,
        ycc: &Words<12>,
        summed_area: bool,
    ) {
        // The summed-area table includes an extra row and column.
        let border = u32::from(summed_area);
        let width = source.width.wrapping_sub(border);
        let height = source.height.wrapping_sub(border);
        let texture = &mut self.tex[slot];
        texture.sx = if source.normalized != 0 {
            width as f32
        } else {
            1.0
        };
        texture.sy = if source.normalized != 0 {
            height as f32
        } else {
            1.0
        };
        texture.fw = width as f32;
        texture.fh = height as f32;
        texture.w = width as i32;
        texture.h = height as i32;
        texture.pitch = source.pitch as i32;
        if source.next_mix > 0.0 {
            let [w, h, pitch, offset] = source.next.map(|n| n as i32);
            self.next[slot] = Level {
                w,
                h,
                pitch,
                offset,
            };
            self.next_mix[slot] = source.next_mix;
        }
        self.alpha_off[slot] = source.alpha_off as i32;
        self.alpha_pitch[slot] = source.alpha_pitch as i32;
        if matches!(source.format, YCC422 | YCC422_YF | YCC_2P | X420) {
            self.ycc[slot] = *ycc;
        }
        if matches!(source.format, YCC_2P | X420) {
            self.ycc2p[slot] = [
                source.c_width as f32 / source.width as f32,
                source.c_height as f32 / source.height as f32,
                source.c_width.wrapping_sub(1) as f32,
                source.c_height.wrapping_sub(1) as f32,
            ];
            // Byte offset of the last pair of words that contains luma.
            let bytes = if source.format == X420 { 2 } else { 1 };
            let last = source.width.wrapping_sub(1).wrapping_mul(bytes);
            texture.last2 = ((last & !3) as i32).wrapping_sub(4);
        }
    }

    fn blur(&mut self, input: &Input<'_>) {
        self.blur_off = *input.blur_off;
        self.blur_w = *input.blur_w;
        self.blur_edr = *input.blur_edr;
        match input.op {
            stage::BLUR => self.cs_n = input.taps,
            stage::CS_CAP_DS => self.cs_n = if input.edge == 1 { 4 } else { 16 },
            stage::CS_BLUR => {
                self.cs_outside = i32::from(input.edge != 0);
                match input.taps {
                    1..=8 => self.cs_n = input.taps * 2,
                    102.. => {
                        // Even windows sample 2x2 blocks. Odd windows sample individual texels.
                        let n = input.taps - 100;
                        self.cs_n = if n & 1 != 0 { n } else { n / 2 };
                        self.cs_inv_n2 = 1.0 / self.cs_n.wrapping_mul(self.cs_n) as f32;
                    }
                    _ => {}
                }
            }
            _ => unreachable!(),
        }
    }

    pub(crate) fn write(&mut self, input: &Input<'_>, programs: &mut [Byte]) {
        let mut blocks = programs.as_chunks_mut::<STRIDE>().0.iter_mut();
        for (slot, source) in input.tex.iter().enumerate() {
            // Every bound surface has inline matrix storage, even when unused.
            let Some(ycc) = source.ycc else {
                continue;
            };
            self.texture(slot, source, ycc, input.op == stage::VBLUR && slot == 0);
            if let Some(program) = source.program {
                let block = blocks
                    .next()
                    .expect("one block reserved per active color program");
                block[..PROGRAM_BYTES].copy_from_slice(program);
            }
        }

        // Zero-extend each Metal blend byte in the cleared block without
        // interpreting unused client bytes as initialized Rust integers.
        let low = if cfg!(target_endian = "little") { 0 } else { 3 };
        for (word, &byte) in self.blend.iter_mut().zip(input.blend_state) {
            word[low] = byte;
        }
        self.blend[6] = input.mask.to_ne_bytes().map(MaybeUninit::new);
        if matches!(input.op, stage::BVC | stage::VCM) {
            self.vcm = *input.vcm;
            self.vcm_p = *input.vcm_p;
            self.vcm_ok = i32::from(input.vcm_ok != 0);
        }
        if input.sb == SB_VCM {
            self.bvcm = *input.bvcm;
            self.bvcm_p = *input.bvcm_p;
            self.bvcm_ok = i32::from(input.bvcm_ok != 0);
        }
        self.tf = *input.tf;
        self.st = *input.st;
        self.glass = *input.glass;
        self.glass_ok = i32::from(input.glass_ok != 0);
        match input.op {
            stage::GLASS_TEX => {
                self.glass_cm = *input.glass_cm;
                self.glass_op = *input.glass_op;
                self.glass_mlc = *input.glass_mlc;
                self.glass_cm_ok = i32::from(input.glass_cm_ok != 0);
                self.cs_n = 4;
            }
            stage::BLUR | stage::CS_CAP_DS | stage::CS_BLUR => self.blur(input),
            stage::VBLUR => {
                self.vb = *input.vb;
                self.vb_edr = *input.vb_edr;
            }
            _ => {}
        }
        if input.texfn == stage::TF_CM4 {
            self.hk[..20].copy_from_slice(&input.hk[..20]);
        } else if matches!(input.op, stage::SDF_OUT | stage::SDF_RIM | stage::SDF_DKF) {
            self.hk = *input.hk;
            self.sdf_k = *input.sdf_k;
        }
        if matches!(
            input.op,
            stage::COPY_CLAMP | stage::CS_BLUR | stage::HDR_BACKDROP_QUARTER
        ) {
            self.copy_rc = *input.copy_rc;
        }
    }

    pub(crate) fn crop(&mut self, x: u32, y: u32, width: u32, height: u32) {
        self.blur_crop = [x as f32, y as f32, 1.0 / width as f32, 1.0 / height as f32];
    }
}
