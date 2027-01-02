//! Reference addressing, filtering, 2D gathers and 3D interpolation.
use super::{Def, Key, Sample};
use crate::sampling_nir::Pred;

#[derive(Clone, Copy)]
struct Plane<'a> {
    width: Def<'a>,
    height: Def<'a>,
    pitch: Def<'a>,
    base: Def<'a>,
}

impl<'a> Sample<'a> {
    fn address(self, mut i: Def<'a>, n: Def<'a>, mode: u8) -> (Def<'a>, Pred<'a>) {
        let b = self.memory.b;
        let last = b.iadd_imm(n, u64::MAX);
        let mut inside = b.imm_bool(true);
        match mode {
            2 => {
                let r = b.irem(i, n);
                return (b.bcsel(b.ilt_imm(r, 0), b.iadd(r, n), r), inside);
            }
            3 => {
                let doubled = b.ishl_imm(n, 1);
                let r = b.irem(i, doubled);
                let r = b.bcsel(b.ilt_imm(r, 0), b.iadd(r, doubled), r);
                return (
                    b.bcsel(b.ige(r, n), b.isub(b.iadd_imm(doubled, u64::MAX), r), r),
                    inside,
                );
            }
            1 => i = b.bcsel(b.ilt_imm(i, 0), b.isub(b.imm_int(-1), i), i),
            4 | 5 => inside = b.iand(b.ige_imm(i, 0), b.ilt(i, n)),
            _ => (),
        }
        (b.imin(b.imax(i, b.imm_int(0)), last), inside)
    }

    fn border(self, key: Key) -> Def<'a> {
        let b = self.memory.b;
        let f = b.format();
        let border = key.addr_s == 5 || key.addr_t == 5;
        let white = border && key.border == 2;
        let black = border && key.border == 1;
        if f.integer != 0 {
            let rgb = i32::from(white);
            b.imm_ivec4(rgb, rgb, rgb, i32::from(white || black || f.alpha == 0))
        } else if white {
            b.imm_vec4(1., 1., 1., 1.)
        } else {
            b.imm_vec4(0., 0., 0., if black || f.alpha == 0 { 1. } else { 0. })
        }
    }

    fn texel(self, plane: Plane<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let b = self.memory.b;
        // Apple GPUs clamp subsampled formats to the edge even under the
        // zero or border mode (r2/host/g422_oracle).
        let mode = |addr| {
            if b.format().subsampled != 0 && matches!(addr, 4 | 5) {
                0
            } else {
                addr
            }
        };
        let (x, inside_x) = self.address(x, plane.width, mode(self.key.addr_s));
        let (y, inside_y) = self.address(y, plane.height, mode(self.key.addr_t));
        let v = self
            .memory
            .fetch(x, y, plane.width, plane.pitch, plane.base);
        self.compare(b.bcsel(b.iand(inside_x, inside_y), v, self.border(self.key)))
    }

    fn coords(self, width: Def<'a>, height: Def<'a>) -> [Def<'a>; 2] {
        let b = self.memory.b;
        let one_d = self.dimension == 0;
        let mut u = b.channel(self.coord, 0);
        let mut v = if one_d {
            b.imm_float(0.5)
        } else {
            b.channel(self.coord, 1)
        };
        if self.key.normalized != 0 {
            u = b.fmul(u, b.u2f32(width));
            if !one_d {
                v = b.fmul(v, b.u2f32(height));
            }
        }
        if let Some(offset) = self.offset {
            u = b.fadd(u, b.i2f32(b.channel(offset, 0)));
            if !one_d {
                v = b.fadd(v, b.i2f32(b.channel(offset, 1)));
            }
        }
        [u, v]
    }

    // Keep the float-to-int conversion defined at huge or NaN positions.
    fn limit(self, value: Def<'a>) -> Def<'a> {
        let b = self.memory.b;
        b.fmin(b.fmax(value, b.imm_float(-1e7)), b.imm_float(1e7))
    }

    pub(super) fn plane(
        self,
        linear: bool,
        lod: Option<Def<'a>>,
        layer: Option<Def<'a>>,
    ) -> Def<'a> {
        let b = self.memory.b;
        let one_d = self.dimension == 0;
        let mp = self.memory.mip(lod);
        let width = b.channel(mp, 0);
        let height = if one_d {
            b.imm_int(1)
        } else {
            b.channel(mp, 1)
        };
        let pitch = b.channel(mp, 2);
        let base = self
            .memory
            .layer_offset(b.channel(mp, 3), layer, b.channel(mp, 1), pitch);
        let plane = Plane {
            width,
            height,
            pitch,
            base,
        };
        let [u, v] = self.coords(width, height).map(|value| self.limit(value));
        if !linear {
            return self.texel(plane, b.f2i32(b.ffloor(u)), b.f2i32(b.ffloor(v)));
        }
        let u = b.fadd_imm(u, -0.5);
        let v = b.fadd_imm(v, -0.5);
        let fu = b.ffloor(u);
        let fv = b.ffloor(v);
        let au = b.fsub(u, fu);
        let av = b.fsub(v, fv);
        let x0 = b.f2i32(fu);
        let y0 = b.f2i32(fv);
        let x1 = b.iadd_imm(x0, 1);
        let y1 = b.iadd_imm(y0, 1);
        if one_d {
            let t0 = self.texel(plane, x0, b.imm_int(0));
            let t1 = self.texel(plane, x1, b.imm_int(0));
            return b.flrp(t0, t1, au);
        }
        let t00 = self.texel(plane, x0, y0);
        let t10 = self.texel(plane, x1, y0);
        let t01 = self.texel(plane, x0, y1);
        let t11 = self.texel(plane, x1, y1);
        b.flrp(b.flrp(t00, t10, au), b.flrp(t01, t11, au), av)
    }

    pub(super) fn gather_plane(self) -> Def<'a> {
        let b = self.memory.b;
        let mp = self.memory.mip(None);
        let width = b.channel(mp, 0);
        let height = b.channel(mp, 1);
        let pitch = b.channel(mp, 2);
        let base = self
            .memory
            .layer_offset(b.channel(mp, 3), self.layer(), height, pitch);
        let plane = Plane {
            width,
            height,
            pitch,
            base,
        };
        let [u, v] = self
            .coords(width, height)
            .map(|value| self.limit(b.fadd_imm(value, -0.5)));
        self.gather(u, v, |x, y| self.texel(plane, x, y))
    }

    pub(super) fn volume(self, linear: bool, lod: Option<Def<'a>>) -> Def<'a> {
        let b = self.memory.b;
        let depth = self.memory.layers(true, lod);
        let mode = self.key.addr_r;
        let mut border_key = self.key;
        if mode == 5 {
            border_key.addr_s = 5;
        }
        let mut r = b.channel(self.coord, 2);
        if self.key.normalized != 0 {
            r = b.fmul(r, b.u2f32(depth));
        }
        if let Some(offset) = self.offset {
            r = b.fadd(r, b.i2f32(b.channel(offset, 2)));
        }
        let r = self.limit(r);
        if !linear {
            let (z, inside) = self.address(b.f2i32(b.ffloor(r)), depth, mode);
            return b.bcsel(
                inside,
                self.plane(false, lod, Some(z)),
                self.compare(self.border(border_key)),
            );
        }
        let r = b.fadd_imm(r, -0.5);
        let floor = b.ffloor(r);
        let weight = b.fsub(r, floor);
        let z = b.f2i32(floor);
        let (z0, in0) = self.address(z, depth, mode);
        let (z1, in1) = self.address(b.iadd_imm(z, 1), depth, mode);
        let border = self.compare(self.border(border_key));
        let low = b.bcsel(in0, self.plane(true, lod, Some(z0)), border);
        let high = b.bcsel(in1, self.plane(true, lod, Some(z1)), border);
        b.flrp(low, high, weight)
    }
}
