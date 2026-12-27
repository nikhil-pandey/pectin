//! Seamless cube samples and gathers. Address modes do not apply to cubes.
#![forbid(unsafe_code)]

use super::{Builder, Def, Level, Sample};

impl<'a> Builder<'a> {
    // Apple GPUs break major-axis ties X, then Y, then Z (tests/mfcs/tex_capture.m).
    // Face coordinates use the OpenGL / D3D face table with t down.
    fn project(self, x: Def<'a>, y: Def<'a>, z: Def<'a>) -> (Def<'a>, Def<'a>, Def<'a>) {
        let b = self;
        let ax = b.fabs(x);
        let ay = b.fabs(y);
        let az = b.fabs(z);
        let xm = b.iand(b.fge(ax, ay), b.fge(ax, az));
        let ym = b.iand(b.inot(xm), b.fge(ay, az));
        let px = b.fge_imm(x, 0.0);
        let py = b.fge_imm(y, 0.0);
        let pz = b.fge_imm(z, 0.0);
        let x_face = b.bcsel(px, b.imm_int(0), b.imm_int(1));
        let y_face = b.bcsel(py, b.imm_int(2), b.imm_int(3));
        let z_face = b.bcsel(pz, b.imm_int(4), b.imm_int(5));
        let face = b.bcsel(xm, x_face, b.bcsel(ym, y_face, z_face));
        let sc = b.bcsel(
            xm,
            b.bcsel(px, b.fneg(z), z),
            b.bcsel(ym, x, b.bcsel(pz, x, b.fneg(x))),
        );
        let tc = b.bcsel(
            xm,
            b.fneg(y),
            b.bcsel(ym, b.bcsel(py, z, b.fneg(z)), b.fneg(y)),
        );
        let major = b.bcsel(xm, ax, b.bcsel(ym, ay, az));
        let major = b.fmax(major, b.imm_float(1e-30));
        let normalize = |c| b.fmul_imm(b.fadd_imm(b.fdiv(c, major), 1.0), 0.5);
        (face, normalize(sc), normalize(tc))
    }

    // Invert the face table for a tap beyond an edge and project onto the
    // adjacent face. A corner of a Y or Z face crosses its x edge onto X.
    fn adjacent(
        self,
        face: Def<'a>,
        x: Def<'a>,
        y: Def<'a>,
        size: Def<'a>,
    ) -> (Def<'a>, Def<'a>, Def<'a>) {
        let b = self;
        let centered = |i| {
            let twice = b.fmul_imm(b.fadd_imm(b.i2f32(i), 0.5), 2.0);
            b.fadd_imm(b.fdiv(twice, size), -1.0)
        };
        let sc = centered(x);
        let tc = centered(y);
        let one = b.imm_float(1.0);
        let minus_one = b.imm_float(-1.0);
        let nsc = b.fneg(sc);
        let ntc = b.fneg(tc);
        let is = |i| b.ieq_imm(face, i);
        let dx = b.bcsel(
            is(0),
            one,
            b.bcsel(is(1), minus_one, b.bcsel(is(5), nsc, sc)),
        );
        let dy = b.bcsel(is(2), one, b.bcsel(is(3), minus_one, ntc));
        let dz = b.bcsel(
            is(0),
            nsc,
            b.bcsel(
                is(1),
                sc,
                b.bcsel(
                    is(2),
                    tc,
                    b.bcsel(is(3), ntc, b.bcsel(is(4), one, minus_one)),
                ),
            ),
        );
        b.project(dx, dy, dz)
    }

    // Gathers and linear filtering use eight fractional bits for texel positions.
    fn snap(self, v: Def<'a>) -> Def<'a> {
        self.fmul_imm(
            self.fround_even(self.fmul_imm(self.fadd_imm(v, -0.5), 256.0)),
            1.0 / 256.0,
        )
    }
}

impl<'a> Sample<'a> {
    pub(super) fn cube_face(&self) -> (Def<'a>, Def<'a>, Def<'a>) {
        let b = self.builder;
        b.project(
            b.channel(self.coord, 0),
            b.channel(self.coord, 1),
            b.channel(self.coord, 2),
        )
    }

    fn cube_fetch(&self, level: Level<'a>, face: Def<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let base = b.offset(level.base, Some(face), level.height, level.pitch);
        self.compare(b.fetch(x, y, level.width, level.pitch, base))
    }

    // A corner tap for float and depth formats uses the X face.
    fn edge_tap(&self, level: Level<'a>, face: Def<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let b = self.builder;
        let n = level.width;
        let last = b.iadd_imm(n, u64::MAX);
        let zero = b.imm_int(0);
        let in_x = b.iand(b.ige_imm(x, 0), b.ilt(x, n));
        let in_y = b.iand(b.ige_imm(y, 0), b.ilt(y, n));
        let clamp = |i| b.imin(b.imax(i, zero), last);
        let cx = clamp(x);
        let cy = clamp(y);
        let corner = b.iand(b.inot(in_x), b.inot(in_y));
        let own = b.ior(b.iand(in_x, in_y), b.iand(corner, b.ult_imm(face, 2)));
        let ry = b.bcsel(corner, cy, y);
        let size = b.u2f32(n);
        let (other, s, t) = b.adjacent(face, x, ry, size);
        let x2 = clamp(b.floor_int(b.fmul(s, size)));
        let y2 = clamp(b.floor_int(b.fmul(t, size)));
        b.bcsel(
            own,
            self.cube_fetch(level, face, cx, cy),
            self.cube_fetch(level, other, x2, y2),
        )
    }

    // 8-bit normalized textures average all three faces at a corner.
    fn cube_tap(&self, level: Level<'a>, face: Def<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let b = self.builder;
        if !b.format().average_cube_corners() {
            return self.edge_tap(level, face, x, y);
        }
        let n = level.width;
        let last = b.iadd_imm(n, u64::MAX);
        let zero = b.imm_int(0);
        let in_x = b.iand(b.ige_imm(x, 0), b.ilt(x, n));
        let in_y = b.iand(b.ige_imm(y, 0), b.ilt(y, n));
        let corner = b.iand(b.inot(in_x), b.inot(in_y));
        let cx = b.imin(b.imax(x, zero), last);
        let cy = b.imin(b.imax(y, zero), last);
        let edge = self.edge_tap(level, face, x, y);
        let own = self.cube_fetch(level, face, cx, cy);
        let along_x = self.edge_tap(level, face, x, cy);
        let along_y = self.edge_tap(level, face, cx, y);
        let sum = b.fadd(own, b.fadd(along_x, along_y));
        b.bcsel(corner, b.fmul_imm(sum, 1.0 / 3.0), edge)
    }

    fn cube_level(
        &self,
        lod: Option<Def<'a>>,
        first: impl FnOnce() -> Option<Def<'a>>,
    ) -> Level<'a> {
        let b = self.builder;
        let mip = b.mip(lod);
        let n = b.channel(mip, 0);
        let pitch = b.channel(mip, 2);
        let base = b.offset(b.channel(mip, 3), first(), n, pitch);
        Level {
            width: n,
            height: n,
            pitch,
            base,
        }
    }

    pub(super) fn cube(&self, linear: bool, lod: Option<Def<'a>>) -> Def<'a> {
        let b = self.builder;
        let first = self.layer();
        let level = self.cube_level(lod, || first);
        let (face, s, t) = self.cube_face();
        let size = b.u2f32(level.width);
        let zero = b.imm_int(0);
        let last = b.iadd_imm(level.width, u64::MAX);
        let u = b.fmul(s, size);
        let v = b.fmul(t, size);
        if !linear {
            let nearest = |i| b.imin(b.imax(b.floor_int(i), zero), last);
            return self.cube_fetch(level, face, nearest(u), nearest(v));
        }
        b.bilinear(b.snap(u), b.snap(v), false, |x, y| {
            self.cube_tap(level, face, x, y)
        })
    }

    pub(super) fn gather_cube(&self) -> Def<'a> {
        let b = self.builder;
        let level = self.cube_level(None, || self.layer());
        let (face, s, t) = self.cube_face();
        let size = b.u2f32(level.width);
        self.gather_taps(b.snap(b.fmul(s, size)), b.snap(b.fmul(t, size)), |x, y| {
            self.cube_tap(level, face, x, y)
        })
    }
}
