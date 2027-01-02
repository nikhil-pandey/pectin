//! Diagnostic shader programs from tools/graphics/gpu_test/gpu_test.c at 4d922388.
#![forbid(unsafe_code)]

use super::{Builder, Slot};
use core::ffi::CStr;

pub(crate) const GROUP_SIZE: u32 = 64;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum Shader {
    Quad,
    Flat,
    Uv,
    Texc,
    Color,
    Depth,
    SampleDepth,
}

pub(super) struct Vertex {
    pub name: &'static CStr,
    pub components: [u8; 2],
    attribute: &'static CStr,
    varying: &'static CStr,
}

impl Vertex {
    pub(super) fn emit(&self, b: Builder<'_>) {
        let [position, width] = self.components;
        let pos = b.variable(Slot::Position, position, c"pos");
        let input = b.variable(Slot::Attribute, width, self.attribute);
        let out_pos = b.variable(Slot::Clip, 4, c"position");
        let out = b.variable(Slot::VaryingOut, width, self.varying);
        let p = b.read(pos);
        let x = b.channel(p, 0);
        let y = b.channel(p, 1);
        let z = if position == 3 {
            b.channel(p, 2)
        } else {
            b.float(0.0)
        };
        b.write(out_pos, b.vec4(x, y, z, b.float(1.0)));
        b.write(out, b.read(input));
    }
}

impl Shader {
    pub(super) fn vertex(self) -> Vertex {
        match self {
            Self::Color | Self::Depth => Vertex {
                name: c"vs_3d",
                components: [3, 4],
                attribute: c"col",
                varying: c"v_col",
            },
            _ => Vertex {
                name: c"quad_vs",
                components: [2, 2],
                attribute: c"uv",
                varying: c"v_uv",
            },
        }
    }

    pub(super) fn name(self) -> &'static CStr {
        match self {
            Self::Quad => c"quad_fs",
            Self::Flat => c"flat_fs",
            Self::Uv => c"uv_fs",
            Self::Texc => c"texc_fs",
            Self::Color => c"fs_3d",
            Self::Depth => c"fs_depth_only",
            Self::SampleDepth => c"fs_sample_depth",
        }
    }

    pub(super) fn fragment(self, b: Builder<'_>, vertex: &Vertex) {
        let input = match self {
            Self::Depth => return,
            Self::Flat | Self::Texc => None,
            _ => Some(b.variable(Slot::VaryingIn, vertex.components[1], vertex.varying)),
        };
        let out = b.variable(Slot::Color, 4, c"color");
        let read = || b.read(input.expect("fragment varying"));
        let color = match self {
            Self::Quad => b.sample(read()),
            Self::Flat => b.color(1.0, 0.0, 1.0, 1.0),
            Self::Uv => {
                let uv = read();
                b.vec4(
                    b.channel(uv, 0),
                    b.channel(uv, 1),
                    b.float(0.0),
                    b.float(1.0),
                )
            }
            Self::Texc => b.sample(b.vec2(0.5, 0.5)),
            Self::Color => read(),
            Self::Depth => unreachable!(),
            Self::SampleDepth => {
                let d = b.channel(b.sample(read()), 0);
                b.vec4(d, d, d, b.float(1.0))
            }
        };
        b.write(out, color);
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Kernel {
    VecAdd,
    Shared,
}

impl Kernel {
    pub(super) fn name(self) -> &'static CStr {
        match self {
            Self::VecAdd => c"cs_vecadd",
            Self::Shared => c"cs_shared",
        }
    }

    pub(super) fn emit(self, b: Builder<'_>) {
        b.workgroup([GROUP_SIZE, 1, 1]);
        match self {
            Self::VecAdd => {
                let offset = b.byte_offset(b.gid());
                let a = b.load(0, offset);
                let rhs = b.load(1, offset);
                let k = b.uniform(1);
                let result = b.fadd(b.fmul(a, k), rhs);
                b.store(2, offset, result);
            }
            Self::Shared => {
                let tile = b.shared(GROUP_SIZE);
                let gid = b.gid();
                let lid = b.lid();
                let val = b.load(0, b.byte_offset(gid));
                let base = b.base(tile);
                let rev = b.subtract(GROUP_SIZE - 1, lid);
                b.store_shared(base, rev, val);
                b.barrier();
                let first = b.load_shared(base, lid);
                let next = b.mask(b.increment(lid), GROUP_SIZE - 1);
                let second = b.load_shared(base, next);
                let value = b.iadd(first, second);
                b.store(1, b.byte_offset(gid), value);
            }
        }
    }
}
