//! Decode the WindowServer raster state before binding textures and again
//! after the encoder resolves their availability. Adapted from device.m and
//! graphics/compositor/mfws_glue.inc at f264b6e.
#![forbid(unsafe_code)]

use crate::draw::Vertex;
use crate::sampling::Sampling;
use crate::uniform::Fields;

// _rvDraw: raster bounds at 4d2a62c and stage selection at d543941.
#[repr(C)]
pub(crate) struct Target {
    pub size: [i32; 2],
    pub pitch: usize,
    pub length: usize,
    pub pixel_bytes: usize,
    pub format: usize,
    pub viewport: [f64; 4],
    pub scissor: [usize; 4],
    pub blending: i32,
    pub state: [u8; 6],
    pub has_scissor: bool,
    pub unbounded: bool,
    pub vertex: i32,
    pub fragment: i32,
    pub operation: i32,
    pub input: [i32; 2],
    pub texture: i32,
    pub blend: i32,
    pub glass_tint: i32,
}

#[repr(C)]
pub(crate) struct InitialRaster {
    pub size: [i32; 2],
    pub clip: [i32; 4],
    pub blending: i32,
    pub state: [u8; 6],
    pub unbounded: bool,
    pub uniforms: Fields,
    pub texture_slots: [u8; 2],
    pub quartz: bool,
}

impl Target {
    pub(crate) fn initial_raster(self) -> InitialRaster {
        let columns = self.pitch.checked_div(self.pixel_bytes).unwrap_or(0);
        let rows = self.length.checked_div(self.pitch).unwrap_or(0);
        let size = [
            (self.size[0] as usize).min(columns) as i32,
            (self.size[1] as usize).min(rows) as i32,
        ];
        let mut clip = [0; 4];
        for axis in 0..2 {
            let start = self.viewport[axis];
            let end = start + self.viewport[axis + 2];
            // Round only the far edge. A disjoint scissor can leave an inverted interval.
            clip[axis] = start.max(0.0) as i32;
            clip[axis + 2] = if end > f64::from(size[axis]) {
                size[axis]
            } else {
                (end + 0.5) as i32
            };
            if self.has_scissor {
                let origin = self.scissor[axis];
                let limit = origin.wrapping_add(self.scissor[axis + 2]);
                clip[axis] = clip[axis].max(origin as i32);
                clip[axis + 2] = clip[axis + 2].min(limit as i32);
            }
        }
        let quartz =
            self.vertex == Vertex::Quartz as i32 || self.vertex == Vertex::QuartzGeneric as i32;
        let glass = self.glass_tint != 0;
        InitialRaster {
            size,
            clip,
            blending: if glass { 1 } else { self.blending },
            state: if glass { SOURCE_OVER } else { self.state },
            unbounded: self.unbounded && self.format == 115,
            uniforms: Fields::select(
                self.fragment,
                self.operation,
                self.input,
                self.texture,
                self.blend,
                self.glass_tint,
            ),
            texture_slots: if quartz { [3, 4] } else { [0, 1] },
            quartz,
        }
    }
}

// The encoder can receive unknown or negative shader codes. Decode those
// signed values here and use typed MFWS codes only for the outgoing plan.
#[repr(C)]
pub(crate) struct Raster {
    pub fragment: i32,
    pub operation: i32,
    pub input: [i32; 2],
    pub texture: i32,
    pub blend: i32,
    pub state: [u8; 6],
    pub blending: bool,
    pub plus_darker: bool,
    pub unbounded: bool,
}

#[repr(C)]
pub(crate) struct Reads {
    pub blend: i32,
    pub destination: bool,
    pub sdf: bool,
    pub float_out: bool,
    pub texture: [bool; 2],
    pub sampling: Sampling,
}

#[repr(C)]
pub(crate) struct Bindings {
    pub size: [i32; 2],
    pub table_size: [i32; 2],
    pub taps: i32,
    pub weights: [f32; 8],
    pub gain: f32,
    pub has: [bool; 2],
    pub program: [bool; 2],
    pub alpha_only: bool,
    pub table: bool,
    pub uniform_weight: bool,
    pub gain_valid: bool,
    pub sdf: bool,
    pub float_out: bool,
    pub hdr: bool,
    pub mask: u8,
}

const QUARTZ: i32 = 7;
const IMAGE: i32 = 1;
const MIX: i32 = 4;
const SDF_UNION: i32 = 2;
const SOURCE_OVER: [u8; 6] = [1, 5, 0, 1, 5, 0];
pub(crate) fn source_over(state: [u32; 6]) -> bool {
    state == SOURCE_OVER.map(u32::from)
}

pub(crate) fn sdf_output(
    blend: i32,
    blending: bool,
    over: bool,
    unbounded: bool,
    opaque_field: bool,
) -> bool {
    if blending {
        blend == 0 && over && unbounded && opaque_field
    } else {
        matches!(blend, 0 | SDF_UNION)
    }
}

impl Raster {
    // Read dependencies are determined before disabling the union blend
    // for non-SDF targets. The two decisions deliberately use different
    // blend codes on that path.
    pub(crate) fn reads(
        &self,
        half_source: bool,
        half_target: bool,
        float_output: bool,
        ignore_color: bool,
    ) -> Reads {
        let [first, second] = self.input;
        let quartz = self.fragment == QUARTZ;
        let image = quartz && self.operation == IMAGE;
        let second_input = self.operation != IMAGE || self.texture == MIX;
        let destination = self.blend != 0
            || (quartz
                && (matches!(self.operation, 4 | 6)
                    || first == 25
                    || (second_input && second == 25)));

        // Analytic and encoded fields can be written unmodulated. A sampled
        // half-float source additionally needs the pipeline's float output.
        let field = matches!(first, 15 | 16 | 24);
        let sampled = first == 1 && half_source;
        let float_out = image
            && self.texture == 0
            && half_target
            && (field || (sampled && float_output))
            && !self.plus_darker
            && sdf_output(
                self.blend,
                self.blending,
                source_over(self.state.map(u32::from)),
                self.unbounded,
                field && ignore_color,
            );
        let sdf = float_out
            || (image
                && match self.texture {
                    5 | 12 => field || sampled,           // highlight or fill
                    7 => first == 23 || field || sampled, // rim
                    _ => false,
                });
        let blend = if self.blend == SDF_UNION && !float_out {
            0
        } else {
            self.blend
        };
        let texture = [
            matches!(self.fragment, 2..=5 | 9 | 10) || (quartz && textured(first)),
            matches!(self.fragment, 4 | 11) || (quartz && second_input && textured(second)),
        ];
        // Variable blur also binds an optional mask, even when marked dirty.
        // Glass can use a clean background alongside its required second input.
        let glass = self.fragment == 11;
        let sampling = Sampling {
            bind: [texture[0] || glass, texture[1] || self.fragment == 9],
            required: [
                matches!(self.fragment, 2..=5) || (quartz && texture[0]),
                glass || (quartz && texture[1]),
            ],
            filtered: quartz || matches!(self.fragment, 2..=5),
            alpha_only: self.fragment == 3,
            linear: glass,
        };
        Reads {
            blend,
            destination,
            sdf,
            float_out,
            texture,
            sampling,
        }
    }
}

// RV_IN_SRC through RV_IN_DFA. Constants, shapes and the destination do not
// require an image, even when they occur in the second slot of a mix.
pub(crate) fn textured(input: i32) -> bool {
    (1..=16).contains(&input)
}

#[repr(u8)]
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Operation {
    #[default]
    Color = 0,
    Image = 1,
    Mua = 2,
    M1a = 3,
    Shadow = 4,
    Pnc = 5,
    Bds = 6,
    Glass = 7,
    Bvc = 8,
    Vcm = 9,
    Lerp = 10,
    Add = 11,
    Spl = 12,
    S1a = 13,
    Blur = 14,
    VariableBlur = 15,
    SdfOut = 16,
    SdfRim = 17,
    SdfHighlight = 18,
    GlassTexture = 20,
}

#[repr(u8)]
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Texture {
    #[default]
    None = 0,
    Curve = 1,
    Matrix3Bias = 2,
    Normalize = 3,
    Mix = 4,
    Gain = 5,
    Premultiply = 6,
    Matrix3 = 7,
    Matrix4 = 8,
}

#[repr(u8)]
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Blend {
    #[default]
    None = 0,
    SourceOver = 1,
    State = 2,
    PlusDarker = 3,
    Vcm = 4,
    Dodge = 5,
    SdfUnion = 6,
    Darken = 7,
    Add = 8,
}

#[repr(u8)]
#[derive(Default)]
pub(crate) enum Reason {
    #[default]
    Accepted = 0,
    BlendFunction = 2,
    TextureFunction = 3,
    Fragment = 6,
    Operation = 7,
    Input = 8,
    WriteMask = 9,
    Primitive = 10,
    Blend = 11,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Plan {
    pub detail: u32,
    pub gain: f32,
    pub weights: [f32; 8],
    pub reason: Reason,
    pub operation: Operation,
    pub input: [u8; 2],
    pub texture: Texture,
    pub blend: Blend,
    pub mask: u8,
    pub unbounded: bool,
    pub used: [bool; 2],
    pub raw_half: [bool; 2],
}

type Decline = (Reason, u32);

const TEX: u8 = 0;
const ALPHA: u8 = 2;
const WHITE: u8 = 6;
const ZERO: u8 = 7;

// Indexed by RV_IN_*, yielding MFWS_IN_*. An absent texture normally means
// white, except for the omitted second input of a single-image mix.
const INPUTS: [u8; 26] = [
    WHITE, TEX, 1, 22, 21, 23, 24, 3, 13, 14, ALPHA, 15, 16, 17, 4, 19, 20, 5, WHITE, ZERO, 9, 8,
    11, 18, 12, 10,
];

impl Raster {
    fn stage(&self, bindings: &Bindings, slot: usize) -> Result<u8, Decline> {
        let input = self.input[slot];
        let detail = (slot as u32) << 8 | input as u32;
        let &code = INPUTS.get(input as usize).ok_or((Reason::Input, detail))?;
        Ok(if textured(input) && !bindings.has[slot] {
            WHITE
        } else {
            code
        })
    }

    fn quartz(&self, bindings: &Bindings, plan: &mut Plan) -> Result<(), Decline> {
        use Operation::*;
        let unsupported = (Reason::TextureFunction, self.texture as u32);
        if bindings.sdf {
            plan.operation = match self.texture {
                7 => SdfRim,
                _ if bindings.float_out => SdfOut,
                5 => SdfHighlight,
                _ => return Err(unsupported),
            };
            plan.input[0] = self.stage(bindings, 0)?;
            return Ok(());
        }
        plan.operation = match self.texture {
            8 => {
                plan.texture = Texture::Premultiply;
                plan.input[0] = WHITE;
                plan.operation = Image;
                return Ok(());
            }
            9 => Spl,
            10 => S1a,
            _ => {
                let operation = match self.operation {
                    1 => Image,
                    2 => Mua,
                    3 => M1a,
                    4 => Vcm,
                    5 => Pnc,
                    6 => Bds,
                    7 => Bvc,
                    8 => Lerp,
                    9 => Add,
                    _ => return Err((Reason::Operation, self.operation as u32)),
                };
                plan.texture = match self.texture {
                    0 => Texture::None,
                    _ if operation != Image => return Err(unsupported),
                    1 => Texture::Curve,
                    2 => Texture::Matrix3Bias,
                    3 => Texture::Normalize,
                    MIX => Texture::Mix,
                    6 => {
                        plan.gain = if !bindings.gain_valid {
                            1.0
                        } else if bindings.gain < 0.0 {
                            0.0
                        } else {
                            bindings.gain
                        };
                        Texture::Gain
                    }
                    11 => Texture::Matrix3,
                    13 => Texture::Matrix4,
                    _ => return Err(unsupported),
                };
                operation
            }
        };
        plan.input[0] = self.stage(bindings, 0)?;
        if plan.second_input() {
            plan.input[1] = if plan.texture == Texture::Mix && self.input[1] == 0 {
                ZERO
            } else {
                self.stage(bindings, 1)?
            };
        }
        Ok(())
    }

    fn fragment(&self, b: &Bindings, plan: &mut Plan) -> Result<(), Decline> {
        use Operation::*;
        let tex = if b.has[0] { TEX } else { WHITE };
        plan.operation = match self.fragment {
            1 => Color,
            2 | 3 => {
                plan.input[0] = if b.has[0] && (b.alpha_only || self.fragment == 3) {
                    ALPHA
                } else {
                    tex
                };
                Image
            }
            4 => {
                plan.input = [tex, if b.has[1] { ALPHA } else { WHITE }];
                Mua
            }
            5 => {
                plan.input[0] = tex;
                Shadow
            }
            QUARTZ => return self.quartz(b, plan),
            8 => Glass,
            9 if b.table && b.table_size.iter().all(|&d| d > 0) => {
                plan.input = [TEX, if b.has[1] { TEX } else { WHITE }];
                VariableBlur
            }
            10 if b.has[0] && (1..=8).contains(&b.taps) => {
                let weights = &mut plan.weights[..b.taps as usize];
                if b.uniform_weight {
                    weights.fill(b.weights[0]);
                } else {
                    weights.copy_from_slice(&b.weights[..b.taps as usize]);
                }
                Blur
            }
            11 if b.has[1] => {
                plan.input[0] = if b.size.iter().all(|&d| d > 0) {
                    tex
                } else {
                    WHITE
                };
                GlassTexture
            }
            _ => return Err((Reason::Fragment, self.fragment as u32)),
        };
        Ok(())
    }

    fn blend(&self, op: Operation) -> Result<Blend, Decline> {
        let [src, dst, rgb, src_a, dst_a, alpha] = self.state;
        Ok(match self.blend {
            SDF_UNION if op == Operation::SdfOut => Blend::SdfUnion,
            _ if op == Operation::SdfOut => Blend::None,
            1 => Blend::Vcm,
            3 => Blend::Dodge,
            4 => Blend::Darken,
            5 => Blend::Add,
            _ if self.plus_darker => Blend::PlusDarker,
            _ if !self.blending => Blend::None,
            _ if source_over(self.state.map(u32::from)) => Blend::SourceOver,
            _ if src <= 10 && dst <= 10 && src_a <= 10 && dst_a <= 10 && rgb <= 4 && alpha <= 4 => {
                Blend::State
            }
            _ => {
                let detail = u32::from(src) << 12
                    | u32::from(dst) << 8
                    | u32::from(rgb) << 4
                    | u32::from(alpha);
                return Err((Reason::Blend, detail));
            }
        })
    }

    fn resolve(&self, b: &Bindings, primitive: usize) -> Result<Plan, Decline> {
        if !matches!(self.blend, 0 | 1 | 3..=5)
            && !(b.sdf && b.float_out && self.blend == SDF_UNION)
        {
            return Err((Reason::BlendFunction, self.blend as u32));
        }
        if !matches!(primitive, 3 | 4) {
            return Err((Reason::Primitive, primitive as u32));
        }
        let mask = b.mask & 15;
        if mask == 0 {
            return Err((Reason::WriteMask, 0));
        }
        let mut plan = Plan {
            mask,
            ..Plan::default()
        };
        self.fragment(b, &mut plan)?;
        use Operation::*;
        plan.used = [
            !matches!(plan.operation, Color | Glass | VariableBlur)
                && plan.texture != Texture::Premultiply
                && samples(plan.input[0]),
            plan.second_input() && samples(plan.input[1]),
        ];
        let program = (plan.used[0] && b.program[0]) || (plan.used[1] && b.program[1]);
        plan.unbounded = b.hdr
            || (self.unbounded
                && (program || matches!(self.blend, 1 | 4 | 5) || self.texture == 13));
        plan.blend = self.blend(plan.operation)?;
        let raw = b.hdr
            || (plan.unbounded && (plan.blend == Blend::Add || plan.texture == Texture::Matrix4));
        plan.raw_half = [
            raw || b.program[0] || plan.operation == Blur || b.sdf,
            raw || b.program[1] || plan.operation == GlassTexture,
        ];
        Ok(plan)
    }

    pub(crate) fn plan(&self, bindings: &Bindings, primitive: usize) -> Plan {
        self.resolve(bindings, primitive)
            .unwrap_or_else(|(reason, detail)| Plan {
                reason,
                detail,
                ..Plan::default()
            })
    }
}

impl Plan {
    fn second_input(&self) -> bool {
        use Operation::*;
        matches!(
            self.operation,
            Mua | M1a | Pnc | Bds | Bvc | Lerp | Add | VariableBlur | GlassTexture
        ) || (self.operation == Image && self.texture == Texture::Mix)
    }
}

fn samples(code: u8) -> bool {
    matches!(code, 0..=4 | 13..=17 | 19..=24)
}

pub(crate) fn area(vertices: impl Iterator<Item = [f32; 2]>, clip: [i32; 4]) -> u64 {
    let [mut x0, mut y0, mut x1, mut y1] = [1e30_f32, 1e30, -1e30, -1e30];
    for [x, y] in vertices {
        x0 = x0.min(x);
        x1 = x1.max(x);
        y0 = y0.min(y);
        y1 = y1.max(y);
    }
    x0 = x0.max(clip[0] as f32);
    y0 = y0.max(clip[1] as f32);
    x1 = x1.min(clip[2] as f32);
    y1 = y1.min(clip[3] as f32);
    if x1 > x0 && y1 > y0 {
        ((x1 - x0) * (y1 - y0)) as u64
    } else {
        0
    }
}
