//! Pipeline selection and descriptor admission from graphics/metal/device.m at 3b4a9627.
#![forbid(unsafe_code)]

use crate::capabilities::MAX_VIEWS;

// PECTIN_WS_AIR selects the initial level. A diagnostic file may promote
// the default level, but a leading zero stays disabled. Only level two
// consults the separate wsairall switch before checking wsair.
pub(crate) fn air_request(environment: i32, opt_in: bool) -> i32 {
    if environment == 1 && opt_in {
        2
    } else {
        environment
    }
}

#[repr(C)]
pub(crate) struct AirMode {
    pub level: i32,
    pub changed: bool,
    pub cancel: bool,
}

pub(crate) fn air_mode(requested: i32, limited: bool, disabled: bool, previous: i32) -> AirMode {
    let level = if disabled {
        0
    } else if limited {
        1
    } else {
        requested
    };
    AirMode {
        level,
        changed: level != previous,
        cancel: level < previous,
    }
}

pub(crate) fn require_archive(window_server: bool, options: usize) -> bool {
    // MTLPipelineOptionFailOnBinaryArchiveMiss. WindowServer always proceeds.
    !window_server && options & (1 << 2) != 0
}

#[repr(u8)]
pub(crate) enum Compute {
    Air,
    TryQuartzCore,
    Builtin,
    RequireBuiltin,
}

pub(crate) fn compute(window_server: bool, function: bool, builtin: bool) -> Compute {
    // Foreign functions (including Core Image in WindowServer) always use
    // their own AIR. Only WindowServer accepts arbitrary built-in names.
    if function && !builtin {
        Compute::Air
    } else if !window_server {
        Compute::RequireBuiltin
    } else if function {
        Compute::TryQuartzCore
    } else {
        Compute::Builtin
    }
}

#[repr(u8)]
pub(crate) enum Render {
    Builtin,
    Air,
    RefuseMesh,
}

pub(crate) fn render(
    window_server: bool,
    mesh: bool,
    vertex_air: bool,
    fragment_air: bool,
) -> Render {
    if window_server {
        Render::Builtin
    } else if mesh {
        Render::RefuseMesh
    } else if vertex_air || fragment_air {
        Render::Air
    } else {
        Render::Builtin
    }
}

#[repr(C)]
pub(crate) struct Requirements {
    pub patch: usize,
    pub views: usize,
    pub primary: bool,
    pub primary_air: bool,
    pub fragment: bool,
    pub fragment_air: bool,
    pub dynamic_libraries: bool,
    pub linked: bool,
}

#[repr(u8)]
pub(crate) enum Refusal {
    None,
    MissingAir,
    Triangle,
    Quad,
    OtherPatch,
    Amplification,
    Libraries,
    Linked,
}

impl Requirements {
    // Check the kernel or vertex stage first. Fragment-less pipelines are
    // legal. Descriptor errors take precedence over an earlier link error.
    pub(crate) fn check(self) -> Refusal {
        if !self.primary || !self.primary_air || (self.fragment && !self.fragment_air) {
            Refusal::MissingAir
        } else if self.patch != 0 {
            match self.patch {
                1 => Refusal::Triangle,
                2 => Refusal::Quad,
                _ => Refusal::OtherPatch,
            }
        } else if self.views > MAX_VIEWS {
            Refusal::Amplification
        } else if self.dynamic_libraries {
            Refusal::Libraries
        } else if !self.linked {
            Refusal::Linked
        } else {
            Refusal::None
        }
    }
}

#[repr(u8)]
pub(crate) enum Link {
    Accept,
    MissingAir,
    Full,
}

// Public and private lists share a single stage-local array. Check the
// function before the remaining capacity, even for the first excess entry.
pub(crate) fn link(named: bool, length: usize, used: u32, capacity: u32) -> Link {
    if !named || length == 0 {
        Link::MissingAir
    } else if used >= capacity {
        Link::Full
    } else {
        Link::Accept
    }
}

#[repr(C)]
pub(crate) struct OpenGl {
    pub coverage: f32,
    pub mask: u8,
    pub logic: u8,
}

pub(crate) fn open_gl(logic: Option<usize>, mask: usize, coverage: f32, invert: bool) -> OpenGl {
    OpenGl {
        coverage: if invert { 1.0 - coverage } else { coverage },
        mask: (mask & 15) as u8,
        // The compiler reserves zero for a disabled logic operation.
        logic: logic.map_or(0, |op| 1 + (op & 15) as u8),
    }
}

pub(crate) fn vertex_stride(stride: usize) -> u32 {
    // Only MTLBufferLayoutStrideDynamic maps to the compiler sentinel.
    if stride == usize::MAX {
        u32::MAX
    } else {
        stride.min((u32::MAX - 1) as usize) as u32
    }
}

pub(crate) fn vertex_format(format: usize, builtin_buffer: Option<usize>) -> u8 {
    // Built-in pipelines ignore invalid attributes. For AIR, keep a
    // nonzero invalid format so the compiler can diagnose it.
    match builtin_buffer {
        Some(buffer) if buffer >= 16 || format > 255 => 0,
        _ => format.min(255) as u8,
    }
}

#[repr(C)]
pub(crate) struct DepthStencil {
    pub compare: u8,
    pub write: bool,
    pub stencil: bool,
    pub faces: [[u8; 6]; 2],
}

impl DepthStencil {
    // A new render encoder has no depth writes. Creating a depth-stencil
    // object without a readable descriptor enables them instead.
    pub(crate) const DRAW: Self = Self {
        compare: 7,
        write: false,
        stencil: false,
        faces: [[7, 0, 0, 0, 0xff, 0xff]; 2],
    };

    pub(crate) fn configure(mut self, descriptor: bool, faces: u8) -> Self {
        if !descriptor {
            return Self {
                write: true,
                ..Self::DRAW
            };
        }
        self.stencil = false;
        for (side, face) in self.faces.iter_mut().enumerate() {
            if faces & (1 << side) == 0 {
                *face = Self::DRAW.faces[side];
            }
            // Only the comparison and the three operations enable stencil.
            // A descriptor that changes only its read or write mask does not.
            self.stencil |= face[..4] != Self::DRAW.faces[side][..4];
        }
        self
    }
}

#[repr(C)]
pub(crate) struct Constant {
    pub mask: u64,
    pub size: u32,
    pub word: u8,
    pub copy_bytes: u8,
    pub raw_bytes: u8,
}

pub(crate) fn constant(data_type: usize, index: i32) -> Constant {
    // MTLDataType families as in graphics-air/src/metadata.rs. Each scalar
    // starts a run of four packed widths, including the three-vector.
    let size = match data_type {
        3..=6 => (data_type - 2) * 4,              // float
        16..=19 => (data_type - 15) * 2,           // half
        29..=36 => (1 + (data_type - 29) % 4) * 4, // int, uint
        37..=44 => (1 + (data_type - 37) % 4) * 2, // short, ushort
        45..=56 => 1 + (data_type - 45) % 4,       // char, uchar, bool
        81..=88 => (1 + (data_type - 81) % 4) * 8, // long, ulong
        121..=124 => (data_type - 120) * 2,        // bfloat
        _ => 0,
    } as u32;
    let indexed = (0..128).contains(&index);
    // AIR keeps the full declared size even when a value exceeds its
    // 16-byte slot. The separate indexed cache takes only the low word,
    // including a full word for unknown types, as in pectin_fc_raw.
    Constant {
        mask: if indexed { 1 << (index & 63) } else { 0 },
        size,
        word: if indexed { (index >> 6) as u8 } else { 0 },
        copy_bytes: if size <= 16 { size as u8 } else { 0 },
        raw_bytes: if (1..4).contains(&size) {
            size as u8
        } else {
            4
        },
    }
}
