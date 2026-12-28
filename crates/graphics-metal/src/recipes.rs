//! Fixed pipeline layouts and shading model from Cam396's graphics work.
//! Adapted from graphics/metal/shaders/recipes.hpp at fa7c578.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use crate::nir::{Builder, Def, Output, Shader, Stage};
use core::ffi::CStr;

impl<'a> Builder<'a> {
    fn multiply(self, offset: u32, vector: Def<'a>) -> Def<'a> {
        let columns: [_; 4] = std::array::from_fn(|i| self.constant(offset + i as u32 * 16, 4));
        let mut sum = self.fmul(columns[0], self.channel(vector, 0));
        for (i, column) in columns.into_iter().enumerate().skip(1) {
            let term = self.fmul(column, self.channel(vector, i as u32));
            sum = self.fadd(sum, term);
        }
        sum
    }

    fn unit(self, value: Def<'a>) -> Def<'a> {
        self.fmin(self.fmax(value, self.float(0.0)), self.float(1.0))
    }

    fn srgb(self, rgba: Def<'a>) -> Def<'a> {
        let convert = |k| {
            let value = self.unit(self.channel(rgba, k));
            let toe = self.fmul_imm(value, 12.92);
            let positive = self.fmax(value, self.float(1e-6));
            let gamma = self.fpow(positive, self.float(1.0 / 2.4));
            let high = self.fsub(self.fmul_imm(gamma, 1.055), self.float(0.055));
            self.bcsel(self.flt(value, self.float(0.0031308)), toe, high)
        };
        self.vec4(
            convert(0),
            convert(1),
            convert(2),
            self.unit(self.channel(rgba, 3)),
        )
    }
}

// Both layouts export position, an auxiliary vector and color. Meshes pack
// world Z into the normal and world XY alongside the UV.
pub(crate) fn vertex(mesh: bool) -> Shader {
    let name = if mesh { c"p3d_vs" } else { c"p2d_vs" };
    Shader::build(Stage::Vertex, name, mesh.into(), 0, 0, |b| {
        let width = if mesh { 3 } else { 2 };
        let position = b.input(c"position", 0, width);
        let aux = b.input(if mesh { c"normal" } else { c"uv" }, 1, width);
        let color = b.input(c"color", 2, 4);
        let texture = mesh.then(|| b.input(c"uv", 3, 2));
        let clip = b.output(c"gl_Position", Output::Position);
        let first = b.output(c"aux", Output::Varying0);
        let tint = b.output(c"color", Output::Varying1);
        let last = mesh.then(|| b.output(c"uv_and_xy", Output::Varying2));
        let p = b.load(position);
        let a = b.load(aux);
        let rgba = b.load(color);
        let uv = texture.map(|v| b.load(v));
        let extend = |v, w| {
            b.vec4(
                b.channel(v, 0),
                b.channel(v, 1),
                if mesh { b.channel(v, 2) } else { b.float(0.0) },
                b.float(w),
            )
        };
        let mut point = extend(p, 1.0);
        let mut secondary = extend(a, 0.0);
        let packed = uv.map(|uv| {
            let ndc = b.multiply(0, point);
            let normal = b.multiply(64, secondary);
            let world = b.multiply(64, point);
            point = ndc;
            secondary = b.vec4(
                b.channel(normal, 0),
                b.channel(normal, 1),
                b.channel(normal, 2),
                b.channel(world, 2),
            );
            b.vec4(
                b.channel(uv, 0),
                b.channel(uv, 1),
                b.channel(world, 0),
                b.channel(world, 1),
            )
        });
        b.store(clip, point);
        b.store(first, secondary);
        b.store(tint, rgba);
        if let Some((output, value)) = last.zip(packed) {
            b.store(output, value);
        }
    })
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Operation {
    Fill,
    Saxpy,
}

impl Operation {
    pub(crate) fn name(self) -> &'static CStr {
        match self {
            Self::Saxpy => c"cs_saxpy_f32",
            Self::Fill => c"cs_fill_u32",
        }
    }
}

// A work item writes one word. The second constant supplies either its value
// or the scalar multiplier for X. Guard the final partial workgroup.
pub(crate) fn compute(operation: Operation) -> Shader {
    let saxpy = operation == Operation::Saxpy;
    Shader::build(
        Stage::Compute,
        operation.name(),
        1,
        if saxpy { 3 } else { 1 },
        64,
        |b| {
            let index = b.channel(b.gid(), 0);
            let count = b.constant(0, 1);
            let value = b.constant(4, 1);
            b.write_if(b.ult(index, count), || {
                let offset = b.ishl_imm(index, 2);
                let word = if saxpy {
                    let x = b.buffer(1, offset);
                    let y = b.buffer(2, offset);
                    b.fadd(b.fmul(value, x), y)
                } else {
                    value
                };
                (word, offset)
            });
        },
    )
}

#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Surface {
    Solid,
    Bgra,
    Half,
    Xr,
    Mask,
    Sampler,
}

// Pitches are in pixels apart from the optional alpha plane's byte pitch.
struct Image<'a> {
    builder: Builder<'a>,
    width: Def<'a>,
    height: Def<'a>,
    pitch: Def<'a>,
    right: Def<'a>,
    bottom: Def<'a>,
}

impl<'a> Image<'a> {
    fn new(b: Builder<'a>, base: u32, xr: bool) -> (Self, Option<(Def<'a>, Def<'a>)>) {
        let width = b.constant(base, 1);
        let height = b.constant(base + 4, 1);
        let pitch = b.constant(base + 8, 1);
        let alpha = xr.then(|| (b.constant(12, 1), b.constant(16, 1)));
        let right = b.iadd_imm(width, -1);
        let bottom = b.iadd_imm(height, -1);
        (
            Self {
                builder: b,
                width,
                height,
                pitch,
                right,
                bottom,
            },
            alpha,
        )
    }

    fn byte(&self, buffer: u32, offset: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let pixel = b.buffer(buffer, b.iand_imm(offset, !3));
        let bits = b.ishl_imm(b.iand_imm(offset, 3), 3);
        let sample = b.iand_imm(b.ushr(pixel, bits), 255);
        b.fmul_imm(b.u2f32(sample), 1.0 / 255.0)
    }

    fn clamp(&self, coord: Def<'a>, limit: Def<'a>) -> Def<'a> {
        let b = self.builder;
        b.imax(b.int(0), b.imin(coord, limit))
    }

    fn fetch(&self, surface: Surface, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let cx = self.clamp(x, self.right);
        let cy = self.clamp(y, self.bottom);
        let pixel = b.iadd(b.imul(cy, self.pitch), cx);
        if surface == Surface::Mask {
            return self.byte(0, pixel);
        }
        if surface == Surface::Half {
            let lo = b.ishl_imm(pixel, 3);
            let hi = b.iadd_imm(lo, 4);
            let rg = b.unpack_half_2x16(b.buffer(0, lo));
            let ba = b.unpack_half_2x16(b.buffer(0, hi));
            return b.vec4(
                b.channel(rg, 0),
                b.channel(rg, 1),
                b.channel(ba, 0),
                b.channel(ba, 1),
            );
        }
        let word = b.buffer(0, b.ishl_imm(pixel, 2));
        let factor = b.float(1.0 / 255.0);
        let [blue, green, red, alpha] = [0, 1, 2, 3].map(|i| {
            let shifted = if i == 0 {
                word
            } else {
                b.ushr_imm(word, i * 8)
            };
            let field = if i == 3 {
                shifted
            } else {
                b.iand_imm(shifted, 255)
            };
            b.fmul(b.u2f32(field), factor)
        });
        b.vec4(red, green, blue, alpha)
    }

    fn linear(&self, format: Surface, uv: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let centered = |axis, size| {
            let pos = b.fmul(b.channel(uv, axis), b.u2f32(size));
            b.fsub(pos, b.float(0.5))
        };
        let x = centered(0, self.width);
        let y = centered(1, self.height);
        let left = b.ffloor(x);
        let top = b.ffloor(y);
        let dx = b.fsub(x, left);
        let dy = b.fsub(y, top);
        let i = b.f2i32(left);
        let j = b.f2i32(top);
        let next = b.iadd_imm(i, 1);
        let below = b.iadd_imm(j, 1);
        let tl = self.fetch(format, i, j);
        let tr = self.fetch(format, next, j);
        let bl = self.fetch(format, i, below);
        let br = self.fetch(format, next, below);
        b.flrp(b.flrp(tl, tr, dx), b.flrp(bl, br, dx), dy)
    }

    fn xr(&self, uv: Def<'a>, flags: Def<'a>, alpha_pitch: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let coordinate = |axis, size| b.f2i32(b.fmul(b.channel(uv, axis), b.u2f32(size)));
        let x = self.clamp(coordinate(0, self.width), self.right);
        let y = self.clamp(coordinate(1, self.height), self.bottom);
        let index = b.iadd(b.imul(y, self.pitch), x);
        let packed = b.buffer(0, b.ishl_imm(index, 2));
        let [blue, green, red] = [0, 1, 2].map(|k| {
            let shifted = if k == 0 {
                packed
            } else {
                b.ushr_imm(packed, k * 10)
            };
            let sample = b.u2f32(b.iand_imm(shifted, 1023));
            let linear = b.fsub(sample, b.float(384.0));
            b.unit(b.fmul_imm(linear, 1.0 / 510.0))
        });
        let coverage = self.byte(1, b.iadd(b.imul(y, alpha_pitch), x));
        let has_alpha = b.ine_imm(b.iand_imm(flags, 1), 0);
        let alpha = b.bcsel(has_alpha, coverage, b.float(1.0));
        let clear = b.feq(alpha, b.float(0.0));
        b.bcsel(clear, b.zero(), b.vec4(red, green, blue, alpha))
    }
}

pub(crate) fn composite(format: Surface) -> Shader {
    let solid = format == Surface::Solid;
    let memory = !solid && format != Surface::Sampler;
    let xr = format == Surface::Xr;
    let buffers = if xr { 2 } else { memory.into() };
    Shader::build(
        Stage::Fragment,
        c"composite",
        memory.into(),
        buffers,
        0,
        |b| {
            let coords = (!solid).then(|| b.input(c"uv", 0, 4));
            let color = b.input(c"color", 1, 4);
            let target = b.output(c"pixel", Output::Pixel);
            let uv = coords.map(|v| b.load(v));
            let mut rgba = b.load(color);
            if let Some(uv) = uv {
                let texel = if format == Surface::Sampler {
                    b.sample(uv)
                } else {
                    let (image, alpha) = Image::new(b, 0, xr);
                    if let Some((flags, pitch)) = alpha {
                        image.xr(uv, flags, pitch)
                    } else {
                        let value = image.linear(format, uv);
                        match format {
                            Surface::Half => b.srgb(value),
                            Surface::Mask => b.vec4(value, value, value, value),
                            _ => value,
                        }
                    }
                };
                rgba = b.fmul(texel, rgba);
            }
            b.store(target, rgba);
        },
    )
}

// Blinn-Phong shading. Two matrices precede the light (ambient in W), camera
// (specular strength in W) and texture geometry in the mesh constant buffer.
pub(crate) fn shade(source: Surface) -> Shader {
    Shader::build(
        Stage::Fragment,
        c"shade",
        1,
        (source == Surface::Bgra).into(),
        0,
        |b| {
            let aux = b.input(c"normal_and_z", 0, 4);
            let color = b.input(c"color", 1, 4);
            let coords = b.input(c"uv_and_xy", 2, 4);
            let pixel = b.output(c"pixel", Output::Pixel);
            let normal = b.load(aux);
            let mut albedo = b.load(color);
            let uv = b.load(coords);
            let xyz = |v| b.vec3(b.channel(v, 0), b.channel(v, 1), b.channel(v, 2));
            let normalize = |v| {
                let length2 = b.fmax(b.fdot3(v, v), b.float(1e-6));
                b.fmul(v, b.frsq(length2))
            };
            let direction = normalize(xyz(normal));
            let light = b.constant(128, 4);
            let camera = b.constant(144, 4);
            let sun = xyz(light);
            let ambient = b.channel(light, 3);
            let intensity = b.channel(camera, 3);
            let cosine = |v| b.fmax(b.fdot3(direction, v), b.float(0.0));
            let diffuse = cosine(sun);
            let point = b.vec3(b.channel(uv, 2), b.channel(uv, 3), b.channel(normal, 3));
            let eye = normalize(b.fsub(xyz(camera), point));
            let mut shine = cosine(normalize(b.fadd(sun, eye)));
            for _ in 0..5 {
                shine = b.fmul(shine, shine);
            }
            let specular = b.fmul(shine, intensity);
            if source == Surface::Bgra {
                let (image, _) = Image::new(b, 160, false);
                albedo = b.fmul(albedo, image.linear(source, uv));
            } else if source == Surface::Sampler {
                albedo = b.fmul(albedo, b.sample(uv));
            }
            let lighting = b.fadd(ambient, b.fmul_imm(diffuse, 0.85));
            let [red, green, blue] = [0, 1, 2].map(|i| {
                let base = b.fmul(b.channel(albedo, i), lighting);
                b.fsat(b.fadd(base, specular))
            });
            let out = b.vec4(red, green, blue, b.channel(albedo, 3));
            b.store(pixel, out);
        },
    )
}
