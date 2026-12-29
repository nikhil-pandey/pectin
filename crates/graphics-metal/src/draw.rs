//! WindowServer draw classification from graphics/metal/device.m at 3d268fa.
//! The numeric codes are shared with the built-in renderer and compositor headers.
#![forbid(unsafe_code)]

#[repr(u8)]
#[derive(Default, PartialEq)]
pub(crate) enum Vertex {
    #[default]
    Unknown = 0,
    Quartz = 1,
    QuartzGeneric = 2,
    SkyLightTexture = 3,
    SkyLightColor = 4,
    Descriptor = 5,
    Skip = 6,
}

#[repr(u8)]
#[derive(Default)]
pub(crate) enum Fragment {
    #[default]
    Skip = 0,
    Color = 1,
    Texture = 2,
    Alpha = 3,
    Shadow = 5,
    Generic = 6,
    Quartz = 7,
    Glass = 8,
    VariableBlur = 9,
    Blur = 10,
    GlassTexture = 11,
}

#[repr(u8)]
#[derive(Default, PartialEq)]
pub(crate) enum Operation {
    #[default]
    None = 0,
    Image = 1,
    Mua = 2,
    M1a = 3,
    Vcm = 4,
    Pnc = 5,
    Bds = 6,
    Bvc = 7,
    Lerp = 8,
    Add = 9,
}

#[repr(u8)]
#[derive(Default, PartialEq)]
pub(crate) enum Texture {
    #[default]
    None = 0,
    Curve = 1,
    Matrix3Bias = 2,
    Mix = 4,
    Highlight = 5,
    Gain = 6,
    Rim = 7,
    Premultiply = 8,
    SourceAlpha = 9,
    Matrix3 = 11,
    Fill = 12,
    Matrix4 = 13,
}

#[repr(u8)]
#[derive(Default, PartialEq, Clone, Copy)]
pub(crate) enum Blend {
    #[default]
    None = 0,
    Vcm = 1,
    Sdf = 2,
    Dodge = 3,
    Darken = 4,
    Add = 5,
    PlusDarker = 6,
}

#[repr(u8)]
#[derive(Default)]
pub(crate) enum Blur {
    #[default]
    Downsample4 = 0,
    Narrow3 = 1,
    Downsample6 = 2,
    Downsample8 = 3,
    Blur2 = 4,
    Blur4 = 5,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Classification {
    pub vertex: Vertex,
    pub fragment: Fragment,
    pub matrix: bool,
    pub operation: Operation,
    pub inputs: [u8; 2],
    pub glass_tint: u8,
    pub plus_darker: bool,
    pub texture: Texture,
    pub blend: Blend,
    pub float_out: bool,
    pub unbounded: bool,
    pub ignore_color: bool,
    pub blur_taps: bool,
    pub blur: Blur,
}

// graphics/compositor/image_inputs.h: the specialized name selects the same
// RV_IN_* code as the generic shader's image function number.
const SOURCE: u8 = 1;
const ALPHA: u8 = 10;
const WHITE: u8 = 18;
const RECT_FIELD: u8 = 23;

fn input_code(name: &[u8]) -> Option<u8> {
    // A modifier such as M1 or Ccl starts with an uppercase letter.
    if name.get(3).is_some_and(|c| !c.is_ascii_uppercase()) {
        return None;
    }
    Some(match name.get(..3)? {
        b"src" => SOURCE,
        b"xrg" => 2,
        b"sar" => 3,
        b"sxr" => 4,
        b"ara" => 5,
        b"arx" => 6,
        b"red" => 7,
        b"grn" => 8,
        b"blu" => 9,
        b"alp" => ALPHA,
        b"inv" => 11,
        b"sa1" => 12,
        b"sr1" => 13,
        b"srg" => 14,
        b"dfr" => 15,
        b"dfa" => 16,
        b"blk" => 17,
        b"wht" => WHITE,
        b"clr" => 19,
        b"sqr" => 20,
        b"cir" => 21,
        b"rrg" => 22,
        b"ref" => RECT_FIELD,
        b"rsd" => 24,
        b"dst" => 25,
        _ => return None,
    })
}

struct Stages<'a> {
    operation: Option<&'a [u8]>,
    blend: Blend,
    generic: bool,
}

// The stage sequence ends at the first underscore. Only the leading token
// may be a texture operation. Exactly one output must terminate the sequence.
fn stages(name: &[u8]) -> Option<Stages<'_>> {
    let mut remaining = name.split(|&c| c == b'_').next()?;
    let mut first = true;
    let mut operation = None;
    let mut blend = Blend::None;
    while let Some((&start, tail)) = remaining.split_first() {
        let end = tail
            .iter()
            .position(u8::is_ascii_uppercase)
            .unwrap_or(tail.len());
        let (suffix, rest) = tail.split_at(end);
        match start {
            b'T' if first && suffix.len() == 3 => operation = Some(suffix),
            b'A' | b'S' if matches!(suffix, [b'0'..=b'9']) => {}
            b'L' if matches!(suffix, [b'a'..=b'z', b'a'..=b'z']) => {}
            b'B' if blend == Blend::None => {
                // graphics/compositor/fragment_blend.h, including the SDF input requirement.
                blend = match suffix {
                    b"vcm" => Blend::Vcm,
                    b"dfu" if !first => Blend::Sdf,
                    b"cdg" => Blend::Dodge,
                    b"drk" => Blend::Darken,
                    b"adc" => Blend::Add,
                    b"pld" => Blend::PlusDarker,
                    _ => return None,
                };
            }
            b'X' if !suffix.is_empty() && rest.is_empty() => {
                return Some(Stages {
                    operation,
                    blend,
                    generic: suffix.starts_with(b"g"),
                });
            }
            _ => return None,
        }
        first = false;
        remaining = rest;
    }
    None
}

pub(crate) fn generic_fragment(name: &[u8]) -> bool {
    stages(name).is_some_and(|s| s.generic)
}

// The output flags also apply to unrecognized names. Stop at the first X
// followed by lowercase flags, even if its flags do not contain u.
fn unbounded(name: &[u8]) -> bool {
    let prefix = name.split(|&byte| byte == b'_').next().unwrap_or_default();
    prefix
        .split(|&byte| byte == b'X')
        .skip(1)
        .find(|flags| flags.first().is_some_and(u8::is_ascii_lowercase))
        .is_some_and(|flags| {
            flags
                .iter()
                .take_while(|c| c.is_ascii_lowercase())
                .any(|&c| c == b'u')
        })
}

fn contains(name: &[u8], part: &[u8]) -> bool {
    name.windows(part.len()).any(|word| word == part)
}

fn blur_kind(name: &[u8]) -> Option<Blur> {
    Some(match name {
        b"downsample_4_frag_lph" => Blur::Downsample4,
        b"single_pass_blur_3_lph" => Blur::Narrow3,
        b"downsample_6_frag_lph" => Blur::Downsample6,
        b"downsample_8_frag_lph" => Blur::Downsample8,
        b"downsample_blur_2_frag_lph" => Blur::Blur2,
        b"downsample_blur_4_frag_lph" => Blur::Blur4,
        _ => return None,
    })
}

fn skylight_fragment(name: &[u8], color: bool) -> Fragment {
    const SKIPPED: &[&[u8]] = &[
        b"Shadow",
        b"Blur",
        b"Ripple",
        b"YCbCr",
        b"Debug",
        b"Lanczos",
        b"Lighting",
    ];
    if name == b"SimpleColorFragment" {
        Fragment::Color
    } else if name == b"AlphaTextureFragment" {
        Fragment::Shadow
    } else if name.starts_with(b"InPlace") || SKIPPED.iter().any(|part| contains(name, part)) {
        Fragment::Skip
    } else if contains(name, b"Texture")
        || contains(name, b"Composite")
        || contains(name, b"Grayscale")
    {
        Fragment::Texture
    } else if color {
        Fragment::Color
    } else {
        Fragment::Skip
    }
}

impl Classification {
    fn vertex(&mut self, name: &[u8], fragment: &[u8], descriptor: bool, glass: bool) -> Vertex {
        const SKY_LIGHT: &[&[u8]] = &[b"Simple", b"Uber", b"Blur", b"StyledDebug"];
        if name.starts_with(b"Vfx") || name.starts_with(b"fixed_vert_") {
            self.matrix = name.starts_with(b"VfxU");
            return if descriptor {
                Vertex::Quartz
            } else {
                Vertex::QuartzGeneric
            };
        }
        if name == b"SimpleColorVertex" {
            return if descriptor {
                Vertex::SkyLightColor
            } else {
                Vertex::Unknown
            };
        }
        if name.ends_with(b"Vertex") && SKY_LIGHT.iter().any(|prefix| name.starts_with(prefix)) {
            return if descriptor {
                Vertex::SkyLightTexture
            } else {
                Vertex::Unknown
            };
        }
        if descriptor {
            if name == b"variable_blur_vert_lph" && fragment == b"variable_blur_frag_lph" {
                self.matrix = true;
                return Vertex::Quartz;
            }
            if matches!(
                name,
                b"downsample_blur_vert_lph" | b"downsample_blur_vert_lpf"
            ) && let Some(kind) = blur_kind(fragment)
            {
                self.matrix = true;
                self.blur_taps = true;
                self.blur = kind;
                return Vertex::Quartz;
            }
            if glass
                && fragment.starts_with(b"glass_background")
                && matches!(name, b"sdf_filter_vert_lph" | b"variable_blur_vert_lph")
            {
                self.matrix = name == b"variable_blur_vert_lph";
                self.glass_tint = if self.matrix { 3 } else { 2 };
                return Vertex::Quartz;
            }
        }
        if contains(name, b"_vert") || name.starts_with(b"read_surf") {
            Vertex::Skip
        } else if descriptor {
            Vertex::Descriptor
        } else {
            Vertex::Unknown
        }
    }

    fn set_blend(&mut self, blend: Blend) {
        self.plus_darker = blend == Blend::PlusDarker;
        if !self.plus_darker {
            self.blend = blend;
        }
    }

    fn texture_stage(
        &mut self,
        name: &[u8],
        op: &[u8],
        blend: Blend,
        vcm_as_image: bool,
    ) -> Fragment {
        // Texture function and vertex color handling survive even a rejected input list.
        self.ignore_color = matches!(op, b"img" | b"c4p" | b"c33");
        let operation = match op {
            b"img" | b"cim" => Operation::Image,
            b"vcm" if vcm_as_image => Operation::Image,
            b"vcm" => Operation::Vcm,
            b"mua" => Operation::Mua,
            b"m1a" => Operation::M1a,
            b"lrp" => Operation::Lerp,
            b"add" => Operation::Add,
            b"pnc" => Operation::Pnc,
            b"bds" => Operation::Bds,
            b"bvc" => Operation::Bvc,
            _ => {
                self.texture = match op {
                    b"mpc" => Texture::Mix,
                    b"crv" => Texture::Curve,
                    b"c4p" => Texture::Matrix4,
                    b"c3s" => Texture::Matrix3Bias,
                    b"c33" => Texture::Matrix3,
                    b"sdr" => Texture::Gain,
                    b"dkf" => Texture::Highlight,
                    b"dff" => Texture::Fill,
                    b"rim" => Texture::Rim,
                    b"cma" => Texture::Premultiply,
                    b"spl" => Texture::SourceAlpha,
                    _ => return Fragment::Skip,
                };
                Operation::Image
            }
        };

        let mut inputs = [0; 2];
        let mut count = 0;
        for token in name.split(|&c| c == b'_').skip(1) {
            let Some(input) = token.strip_prefix(b"I") else {
                continue;
            };
            let Some(slot) = inputs.get_mut(count) else {
                return Fragment::Skip;
            };
            let Some(code) = input_code(input) else {
                return Fragment::Skip;
            };
            *slot = code;
            count += 1;
        }
        if count == 0 && self.texture == Texture::Premultiply {
            inputs[0] = WHITE;
            count = 1;
        }
        if count == 0 || (count != 2 && !matches!(operation, Operation::Image | Operation::Vcm)) {
            return Fragment::Skip;
        }
        self.operation = operation;
        self.inputs = inputs;
        self.set_blend(blend);
        self.float_out = contains(name, b"Xhfcu");
        if blend == Blend::None
            && self.operation == Operation::Image
            && self.texture == Texture::None
        {
            match inputs {
                [SOURCE, 0] => return Fragment::Texture,
                [ALPHA, 0] => return Fragment::Alpha,
                _ => {}
            }
        }
        Fragment::Quartz
    }

    fn quartz_fragment(
        &mut self,
        name: &[u8],
        glass: bool,
        bvcm: bool,
        vcm_as_image: bool,
    ) -> Fragment {
        if self.blur_taps {
            return Fragment::Blur;
        }
        if name == b"variable_blur_frag_lph" {
            return Fragment::VariableBlur;
        }
        if name.starts_with(b"glass_") && glass && contains(name, b"background") {
            return match self.glass_tint {
                3 => Fragment::GlassTexture,
                2 => Fragment::Glass,
                _ => {
                    self.glass_tint = 1;
                    Fragment::Color
                }
            };
        }
        if name.starts_with(b"fixed_frag_") {
            return Fragment::Generic;
        }
        let Some(stages) = stages(name) else {
            return Fragment::Skip;
        };
        if let Some(op) = stages.operation {
            return self.texture_stage(name, op, stages.blend, vcm_as_image);
        }
        if stages.generic {
            return Fragment::Generic;
        }
        if !bvcm && stages.blend == Blend::Vcm {
            return Fragment::Skip;
        }
        self.set_blend(stages.blend);
        if matches!(stages.blend, Blend::None | Blend::Vcm) {
            Fragment::Color
        } else {
            self.operation = Operation::Image;
            self.inputs[0] = WHITE;
            Fragment::Quartz
        }
    }
}

pub(crate) fn classify(
    vertex: &[u8],
    fragment: &[u8],
    descriptor: bool,
    glass: bool,
    bvcm: bool,
    vcm_as_image: bool,
) -> Classification {
    let mut result = Classification::default();
    result.vertex = result.vertex(vertex, fragment, descriptor, glass);
    result.fragment = match result.vertex {
        Vertex::Unknown | Vertex::Skip => Fragment::Skip,
        Vertex::Quartz | Vertex::QuartzGeneric => {
            result.quartz_fragment(fragment, glass, bvcm, vcm_as_image)
        }
        _ => skylight_fragment(fragment, result.vertex == Vertex::SkyLightColor),
    };
    result.unbounded = unbounded(fragment);
    result
}

// Copied from the pipeline. Inputs keep the native integer widths so unknown
// codes need not be converted to Rust enum variants.
#[repr(C)]
pub(crate) struct Shader {
    pub vertex: i32,
    pub fragment: i32,
    pub texture: i32,
    pub input: i32,
}

#[repr(C)]
pub(crate) struct Route {
    pub try_air: bool,
    pub legacy: bool,
    pub skip: bool,
}

impl Shader {
    // AIR gets first refusal, including when there is no built-in implementation.
    // A missing pipeline arrives as the zero shader with no AIR.
    pub(crate) fn route(&self, primitive: usize, forced: bool, air: bool, mask: u8) -> Route {
        Route {
            try_air: air && !forced && primitive <= 4,
            legacy: forced || self.vertex == Vertex::Unknown as i32,
            skip: self.vertex == Vertex::Skip as i32
                || self.fragment == Fragment::Skip as i32
                || mask & 15 == 0
                || primitive > 4,
        }
    }

    pub(crate) fn air(
        &self,
        mode: i32,
        prepared: bool,
        required: bool,
        same_pass: bool,
        draws: u32,
    ) -> Air {
        if mode == 2 {
            return Air::Use;
        }
        if mode != 1 || !prepared {
            return Air::Decline;
        }
        if required {
            return Air::Use;
        }
        // A solid fill or procedural rim can join a short pass on the same target.
        // The native caller still checks that compilation has completed.
        let fill = self.fragment == Fragment::Color as i32;
        let rim = self.fragment == Fragment::Quartz as i32
            && self.texture == Texture::Rim as i32
            && self.input == i32::from(RECT_FIELD);
        if same_pass && draws < 16 && self.vertex == Vertex::Quartz as i32 && (fill || rim) {
            Air::Join
        } else {
            Air::Decline
        }
    }
}

#[repr(u8)]
pub(crate) enum Air {
    Decline,
    Use,
    Join,
}
