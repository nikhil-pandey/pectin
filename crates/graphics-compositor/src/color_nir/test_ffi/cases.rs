//! Inputs and case order from tests/graphics/test_color_nir.c at 4137c958.
#![forbid(unsafe_code)]

use super::{Builder, Checks, Def, Operation::*, Probe, VariableKind, message};
use crate::compositor::{BGRA8, RG8, RGBA16F_RAW, RGBA32F, X420, YCC_2P, YCC422, YCC422_YF};
use crate::fragment::output::reads_destination;
use crate::{pipeline, stage};

const TONE: u32 = 31;
const SB_ADC: u32 = 9;
const FIRST: u32 = 5 | (1 << 5) | (6 << 10);
const SECOND: u32 = 15 | (1 << 5) | (17 << 10) | (20 << 15) | (1 << 20) | (16 << 25);
const XR: u64 = 1 << 26;
const F16: u64 = 1 << 40;
const BLUR_TMU: u64 = 1 << 46;

fn programs(key: u64) -> [u32; 2] {
    let mut table = [0; 31];
    table[0] = FIRST;
    table[1] = SECOND;
    pipeline::programs(&table, key)
}

impl Probe {
    pub(super) fn emit(self, b: Builder<'_>) {
        match self.operation {
            Vertex => b.build_vertex(),
            Fragment => b.build_fragment(self.key, programs(self.key)),
            _ => {
                let result = self.expression(b);
                let target = b.variable(VariableKind::Color, 0, c"color");
                b.store(target, result);
            }
        }
    }

    fn expression<'a>(self, b: Builder<'a>) -> Def<'a> {
        let Self {
            operation,
            value,
            key,
            stage: slot,
            raw,
        } = self;
        let src = b.undef(4);
        let dst = b.undef(4);
        let scale = b.undef(1);
        let format = ((key >> (15 + 5 * slot)) & 15) as i32;
        let linear = key & (1 << (19 + 5 * slot)) != 0;
        let texels = key & (1 << 59) != 0;
        let next = key & (1 << (61 + slot)) != 0;
        match operation {
            Program => {
                if pipeline::program_index(key, slot as usize).is_none() {
                    return src;
                }
                // Every active ID in the single-program probes is 1.
                let stride = b.offsets().param_stride;
                let block = if slot == 1 && pipeline::program_index(key, 0).is_some() {
                    2 * stride
                } else {
                    stride
                };
                let ycc = matches!(format, YCC422 | YCC422_YF | YCC_2P | X420);
                let input = ((key >> (5 + 5 * slot)) & 31) as i32;
                let clamp = key & (1 << (57 + slot)) != 0;
                b.program(src, value, block, !ycc && input != stage::XRG, clamp)
            }
            CopyOpcodes => {
                let rgb = b.opcodes(b.channels(src, 7), value, b.offsets().param_stride);
                b.with_alpha(rgb, b.imm_float(1.0))
            }
            Matrix => b.vcm(b.offsets().vcm, src, scale, true),
            Texture => b.texfn(
                value,
                src,
                scale,
                (value == stage::TF_MIX as u32).then_some(dst),
            ),
            Round => b.round_rgba(src),
            Blend => b.blend(value, src, dst, raw),
            Fetch | FetchZero | Bilinear => {
                let x = b.undef(1);
                let y = b.undef(1);
                let level = b
                    .texture(slot, value as i32)
                    .level(b.undef(1), b.undef(1), b.undef(1));
                if operation == Bilinear {
                    level.cs_bilinear(x, y)
                } else {
                    level.fetch(x, y, operation == FetchZero)
                }
            }
            Sample => b
                .texture(slot, value as i32)
                .sample(b.undef(2), linear, texels, next),
            Blur if key & BLUR_TMU != 0 => b.blur_sample(b.undef(2)),
            Blur => b
                .texture(0, format)
                .sample(b.undef(2), linear, texels, next),
            Tile => b.tlb_dst(
                key & XR != 0,
                key & F16 != 0,
                key & (1 << 41) != 0,
                key & (1 << 42) != 0,
                raw,
            ),
            BoxFilter => b.vblur_box(b.undef(1), b.undef(1), scale),
            Stages => {
                let blend = key & XR != 0 || (key >> 27) & 15 != 0;
                crate::fragment::Fragment {
                    builder: b,
                    key,
                    programs: programs(key),
                    color: src,
                    uv: [b.undef(2), b.undef(2)],
                    one: b.imm_float(1.0),
                    alpha: scale,
                    destination: (blend || reads_destination(key, (key & 31) as i32))
                        .then_some(dst),
                }
                .build()
            }
            Vertex | Fragment => unreachable!("complete shaders do not use expression probes"),
        }
    }
}

impl Checks {
    pub(super) fn run(mut self) {
        self.compare(Program, 0, 0, 0, false);
        // Keep the opcode set independent of the selector, including in release builds.
        for op in 0..32 {
            let supported = matches!(op, 0..=6 | 13..=17 | 20 | TONE);
            for i in 0..6 {
                let program = op << (5 * i);
                if pipeline::program_supported(program) != supported {
                    message(
                        true,
                        format_args!("unexpected color opcode selection for {op} at slot {i}"),
                    );
                }
                if op != 0 && supported {
                    self.programs(program);
                }
            }
        }
        self.programs(FIRST);
        self.programs(TONE | (5 << 5) | (1 << 10) | (6 << 15));
        self.programs(TONE | (5 << 5) | (1 << 10) | (16 << 15));
        self.programs(SECOND);
        self.compare(Matrix, 0, 0, 0, false);
        self.compare(Round, 0, 0, 0, false);
        for tf in 0..=stage::TF_CM4 {
            self.compare(Texture, tf as u32, 0, 0, false);
        }
        for blend in 0..=SB_ADC {
            self.compare(Blend, blend, 0, 0, false);
            self.compare(Blend, blend, 0, 0, true);
        }
        self.report("compositor color");
        self.textures();
        self.report("compositor texture");
        self.fragments();
        self.report("compositor fragment");
        self.compare(Vertex, 0, 0, 0, false);
        message(
            false,
            format_args!("PASS compositor vertex shader NIR comparison"),
        );
        self.count = 0;
        self.shaders();
        self.report("complete compositor shader");
    }

    fn report(&mut self, name: &str) {
        message(
            false,
            format_args!("PASS {} {name} NIR comparisons", self.count),
        );
        self.count = 0;
    }

    fn programs(&mut self, program: u32) {
        self.compare(CopyOpcodes, program, 0, 0, false);
        // Stage 1 uses the second block only when stage 0 has a program.
        for (slot, id) in [(0, 1_u64 << 47), (1, 1 << 52), (1, (1 << 52) | (1 << 47))] {
            for (format, input) in [
                (BGRA8, stage::TEX),
                (YCC422, stage::TEX),
                (BGRA8, stage::XRG),
            ] {
                let key =
                    id | ((format as u64) << (15 + 5 * slot)) | ((input as u64) << (5 + 5 * slot));
                for clamp in 0..2_u64 {
                    self.compare(Program, program, key | (clamp << (57 + slot)), slot, false);
                }
            }
        }
    }

    fn textures(&mut self) {
        for slot in 0..2 {
            for format in BGRA8 as u32..=X420 as u32 {
                self.compare(Fetch, format, 0, slot, false);
                self.compare(FetchZero, format, 0, slot, false);
                self.compare(Bilinear, format, 0, slot, false);
                for flags in 0..8_u64 {
                    let linear = (flags & 1) << (19 + 5 * slot);
                    let next = ((flags >> 1) & 1) << (61 + slot);
                    let texels = (flags >> 2) << 59;
                    self.compare(Sample, format, linear | next | texels, slot, false);
                }
            }
        }
        self.compare(Blur, 0, 1 << 19, 0, false);
        self.compare(Blur, 0, BLUR_TMU, 0, false);
        self.compare(BoxFilter, 0, 0, 0, false);
        for key in [0, F16, XR, XR | (1 << 41), XR | (1 << 42)] {
            self.compare(Tile, 0, key, 0, false);
            self.compare(Tile, 0, key, 0, true);
        }
    }

    fn fragments(&mut self) {
        let mut stages = |key| self.compare(Stages, 0, key, 0, false);
        let mix = stage::IMG as u64 | ((stage::TF_MIX as u64) << 31);
        let programs = (1 << 47) | (2 << 52) | (3 << 57);
        // Exercise every input in both positions, including RG8 swizzles,
        // program block selection and the two sets of shape parameters.
        for slot in 0..2 {
            for input in 0..25_u64 {
                for format in [BGRA8, RG8, YCC422, YCC_2P] {
                    let key =
                        mix | (input << (5 + 5 * slot)) | ((format as u64) << (15 + 5 * slot));
                    stages(key);
                    let flags = (1 << (19 + 5 * slot)) | (1 << (61 + slot)) | (1 << 59);
                    stages(key | flags | programs);
                }
            }
        }
        for op in stage::COLOR..=stage::S1A {
            if op == stage::GLASS {
                continue;
            }
            let key = op as u64 | ((stage::XRG as u64) << 5) | ((stage::RRG as u64) << 10);
            stages(key);
            stages(key | (u64::from(SB_ADC) << 27) | programs);
        }
        for tf in 0..=stage::TF_CM4 {
            stages(stage::IMG as u64 | ((tf as u64) << 31) | (2 << 52));
        }
        for op in stage::SDF_OUT..=stage::SDF_DKF {
            for input in [stage::TEX, stage::RSD, stage::REF, stage::DFR, stage::DFA] {
                let key = op as u64 | ((input as u64) << 5);
                stages(key);
                stages(key | ((RGBA16F_RAW as u64) << 15) | (1 << 19));
            }
        }
    }

    fn shaders(&mut self) {
        let mut shader = |key| self.compare(Fragment, 0, key, 0, false);
        shader(1 << 60);
        // Output types, unbounded half-float, write masks and every blend.
        for target in [0, F16, F16 | (1 << 44), XR, XR | (1 << 41), XR | (1 << 42)] {
            for blend in 0..=SB_ADC {
                let key = target | (u64::from(blend) << 27);
                shader(key | stage::COLOR as u64);
                shader(key | stage::IMG as u64 | ((stage::DST as u64) << 5));
                shader(key | stage::COPY_CLAMP as u64 | (2 << 47));
            }
        }
        for op in 0..24_u64 {
            shader(op);
            shader(op | F16 | ((stage::RSD as u64) << 5) | ((stage::DST as u64) << 10));
        }
        shader(stage::IMG as u64 | ((stage::TF_MIX as u64) << 31) | ((stage::DST as u64) << 10));
        // Effects interpret the three low extra bits independently.
        for extra in 0..8_u64 {
            let key = F16 | (extra << 35) | ((RGBA16F_RAW as u64) << 15) | (1 << 19);
            shader(key | stage::BLUR as u64);
            shader(key | stage::BLUR as u64 | BLUR_TMU);
            shader(key | stage::GLASS_TEX as u64 | ((RGBA16F_RAW as u64) << 20));
            shader(key | stage::COPY_CLAMP as u64);
            shader(key | stage::CS_CAP_DS as u64);
            shader(key | stage::CS_BLUR as u64);
            shader(key | stage::HDR_BACKDROP_QUARTER as u64);
            let variable = stage::VBLUR as u64 | (extra << 35) | ((RGBA32F as u64) << 15);
            shader(variable);
            shader(variable | ((stage::WHITE as u64) << 10));
        }
    }
}
