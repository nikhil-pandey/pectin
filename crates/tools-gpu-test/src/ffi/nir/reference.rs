//! Independent NIR programs for the offline launcher from gpu_test.c at 4d922388.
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
}

impl Vertex {
    pub(super) fn emit(&self, b: Builder<'_>) {
        if self.components == [3, 4] {
            let pos = b.variable(Slot::Position, 3, c"pos");
            let col = b.variable(Slot::Attribute, 4, c"col");
            let position = b.variable(Slot::Clip, 4, c"position");
            let varying = b.variable(Slot::VaryingOut, 4, c"v_col");
            let p = b.read(pos);
            b.write(
                position,
                b.vec4(
                    b.channel(p, 0),
                    b.channel(p, 1),
                    b.channel(p, 2),
                    b.float(1.),
                ),
            );
            b.write(varying, b.read(col));
        } else {
            let pos = b.variable(Slot::Position, 2, c"pos");
            let uv = b.variable(Slot::Attribute, 2, c"uv");
            let position = b.variable(Slot::Clip, 4, c"position");
            let varying = b.variable(Slot::VaryingOut, 2, c"v_uv");
            let p = b.read(pos);
            b.write(
                position,
                b.vec4(b.channel(p, 0), b.channel(p, 1), b.float(0.), b.float(1.)),
            );
            b.write(varying, b.read(uv));
        }
    }
}

impl Shader {
    pub(super) fn vertex(self) -> Vertex {
        if matches!(self, Self::Depth | Self::Color) {
            Vertex {
                name: c"vs_3d",
                components: [3, 4],
            }
        } else {
            Vertex {
                name: c"quad_vs",
                components: [2, 2],
            }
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

    pub(super) fn fragment(self, b: Builder<'_>, _: &Vertex) {
        let color = || b.variable(Slot::Color, 4, c"color");
        let uv = || b.variable(Slot::VaryingIn, 2, c"v_uv");
        match self {
            Self::Quad => {
                let input = uv();
                b.write(color(), b.sample(b.read(input)));
            }
            Self::Flat => b.write(color(), b.color(1., 0., 1., 1.)),
            Self::Uv => {
                let input = uv();
                let out = color();
                let v = b.read(input);
                b.write(
                    out,
                    b.vec4(b.channel(v, 0), b.channel(v, 1), b.float(0.), b.float(1.)),
                );
            }
            Self::Texc => b.write(color(), b.sample(b.vec2(0.5, 0.5))),
            Self::Color => {
                let input = b.variable(Slot::VaryingIn, 4, c"v_col");
                b.write(color(), b.read(input));
            }
            Self::Depth => {}
            Self::SampleDepth => {
                let input = uv();
                let out = color();
                let d = b.channel(b.sample(b.read(input)), 0);
                b.write(out, b.vec4(d, d, d, b.float(1.)));
            }
        }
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
        b.workgroup([64, 1, 1]);
        if matches!(self, Self::VecAdd) {
            let off = b.byte_offset(b.gid());
            let a = b.load(0, off);
            let rhs = b.load(1, off);
            let scale = b.uniform(1);
            b.store(2, off, b.fadd(b.fmul(a, scale), rhs));
            return;
        }
        let shared = b.shared(64);
        let gid = b.gid();
        let lid = b.lid();
        let value = b.load(0, b.byte_offset(gid));
        let base = b.base(shared);
        b.store_shared(base, b.subtract(63, lid), value);
        b.barrier();
        let current = b.load_shared(base, lid);
        let neighbour = b.load_shared(base, b.mask(b.increment(lid), 63));
        let sum = b.iadd(current, neighbour);
        b.store(1, b.byte_offset(gid), sum);
    }
}
