//! Independent shader references translated from the original Mesa builders.
//! Use the primitive NIR operations only, never the compositor's emitters.
#![forbid(unsafe_code)]

use super::{Binding, Builder, Def, Operation::*, Probe, VariableKind};
use values::*;

mod color;
mod fragment;
mod shader;
mod texture;
mod values;

// graphics/compositor/mfws.c at 63519a1, via shader_reference.inc.
// Attribute 0 holds NDC xy, attribute 1 holds both UV pairs and attribute 2 holds color.
fn vertex(b: Builder<'_>) {
    let pos = b.reference_io(Binding::Attribute0, true, 2, c"pos");
    let uv = b.reference_io(Binding::Attribute1, true, 4, c"uv");
    let col = b.reference_io(Binding::Attribute2, true, 4, c"col");
    let position = b.reference_io(Binding::Position, false, 4, c"position");
    let v_uv = b.reference_io(Binding::Varying0, false, 4, c"v_uv");
    let v_col = b.reference_io(Binding::Varying1, false, 4, c"v_col");
    let p = b.load(pos);
    b.store(
        position,
        b.vec4(
            b.channel(p, 0),
            b.channel(p, 1),
            b.imm_float(0.0),
            b.imm_float(1.0),
        ),
    );
    b.store(v_uv, b.load(uv));
    b.store(v_col, b.load(col));
}

// Keep the reference key decoding and shader program IDs separate from
// the compositor's cache, selectors and descriptor tables.
struct Reference<'a> {
    b: Builder<'a>,
    key: u64,
    programs: [u32; 31],
}

pub(super) fn emit(b: Builder<'_>, probe: Probe) {
    let mut programs = [0; 31];
    if probe.operation == Program {
        programs[0] = probe.value;
    } else {
        programs[0] = 5 | (1 << 5) | (6 << 10);
        programs[1] = 15 | (1 << 5) | (17 << 10) | (20 << 15) | (1 << 20) | (16 << 25);
    }
    let reference = Reference {
        b,
        key: probe.key,
        programs,
    };
    match probe.operation {
        Vertex => vertex(b),
        Fragment => reference.build_fs(),
        _ => {
            let result = reference.expression(probe);
            let output = b.reference_io(Binding::Result0, false, 4, c"color");
            b.store(output, result);
        }
    }
}

impl<'a> Reference<'a> {
    fn op(&self) -> u32 {
        (self.key & 31) as u32
    }

    fn input(&self, slot: u32) -> u32 {
        ((self.key >> if slot == 0 { 5 } else { 10 }) & 31) as u32
    }

    fn format(&self, slot: u32) -> u32 {
        ((self.key >> if slot == 0 { 15 } else { 20 }) & 15) as u32
    }

    fn linear(&self, slot: u32) -> bool {
        self.key & (1 << if slot == 0 { 19 } else { 24 }) != 0
    }

    fn blend(&self) -> u32 {
        ((self.key >> 27) & 15) as u32
    }

    fn texfn_id(&self) -> u32 {
        ((self.key >> 31) & 15) as u32
    }

    fn extra(&self) -> u32 {
        ((self.key >> 35) & 31) as u32
    }

    fn program_id(&self, slot: u32) -> u32 {
        ((self.key >> if slot == 0 { 47 } else { 52 }) & 31) as u32
    }

    fn next(&self, slot: u32) -> bool {
        self.key & (1 << if slot == 0 { 61 } else { 62 }) != 0
    }

    fn clamp(&self, slot: u32) -> bool {
        self.key & (1 << if slot == 0 { 57 } else { 58 }) != 0
    }

    fn xr(&self) -> bool {
        self.key & (1 << 26) != 0
    }

    fn f16(&self) -> bool {
        self.key & (1 << 40) != 0
    }

    fn xr2p(&self) -> bool {
        self.key & (1 << 41) != 0
    }

    fn xr1p(&self) -> bool {
        self.key & (1 << 42) != 0
    }

    fn unb(&self) -> bool {
        self.key & (1 << 44) != 0
    }

    fn blur_tmu(&self) -> bool {
        self.key & (1 << 46) != 0
    }

    fn ycc_texels(&self) -> bool {
        self.key & (1 << 59) != 0
    }

    fn expression(&self, p: Probe) -> Def<'a> {
        let b = self.b;
        let src = b.undef(4);
        let dst = b.undef(4);
        let scale = b.undef(1);
        match p.operation {
            Program => self.color_program(p.stage, src),
            CopyOpcodes => {
                let mut rgb = b.channels(src, 7);
                for k in 0..CPROG_OPS {
                    rgb = self.color_opcode(
                        (p.value >> (5 * k)) & 31,
                        rgb,
                        PARAM_STRIDE + k * 7 * 16,
                    );
                }
                self.with_alpha(rgb, b.imm_float(1.0))
            }
            Matrix => self.vcm(OFFSET_VCM, src, scale, true),
            Texture => self.texfn(p.value, src, scale, (p.value == TF_MIX).then_some(dst)),
            Round => self.round_rgba(src),
            Blend => self.shader_blend(p.value, src, dst, p.raw),
            Fetch | FetchZero | Bilinear => {
                let read = match p.operation {
                    FetchZero => Self::fetch_zero,
                    Bilinear => Self::cs_bilinear,
                    _ => Self::fetch,
                };
                read(
                    self,
                    p.stage,
                    p.value,
                    b.undef(1),
                    b.undef(1),
                    [b.undef(1), b.undef(1), b.undef(1)],
                )
            }
            Sample => self.sample(p.stage, p.value, self.linear(p.stage), b.undef(2)),
            Blur => self.blur_sample(b.undef(2)),
            Tile => self.tlb_dst(self.xr(), self.f16(), self.xr2p(), self.xr1p(), p.raw),
            BoxFilter => self.vblur_box(b.undef(1), b.undef(1), scale),
            Stages => self.fragment_stages(
                src,
                b.undef(2),
                b.undef(2),
                b.imm_float(1.0),
                scale,
                self.key_reads_dst().then_some(dst),
            ),
            Vertex | Fragment => unreachable!("complete shaders have no probe inputs"),
        }
    }
}
