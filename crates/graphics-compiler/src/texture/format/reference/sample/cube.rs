//! Cube edge and corner handling, following the Apple GPU measurements in
//! tests/mfcs/tex_capture.m used by the original memory sampler.
use super::{Def, Sample};
use crate::texture::format::Kind;

#[derive(Clone, Copy)]
struct Cube<'a> {
    size: Def<'a>,
    pitch: Def<'a>,
    base: Def<'a>,
}

impl<'a> Sample<'a> {
    // X wins ties over Y and Z. The face's t coordinate grows downwards.
    fn face(self, x: Def<'a>, y: Def<'a>, z: Def<'a>) -> [Def<'a>; 3] {
        let b = self.memory.b;
        let [ax, ay, az] = [x, y, z].map(|v| b.fabs(v));
        let xm = b.iand(b.fge(ax, ay), b.fge(ax, az));
        let ym = b.iand(b.inot(xm), b.fge(ay, az));
        let [px, py, pz] = [x, y, z].map(|v| b.fge_imm(v, 0.));
        let face = b.bcsel(
            xm,
            b.bcsel(px, b.imm_int(0), b.imm_int(1)),
            b.bcsel(
                ym,
                b.bcsel(py, b.imm_int(2), b.imm_int(3)),
                b.bcsel(pz, b.imm_int(4), b.imm_int(5)),
            ),
        );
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
        let uv = |v| b.fmul_imm(b.fadd_imm(b.fdiv(v, major), 1.), 0.5);
        [face, uv(sc), uv(tc)]
    }

    pub(super) fn direction(self) -> [Def<'a>; 3] {
        let b = self.memory.b;
        self.face(
            b.channel(self.coord, 0),
            b.channel(self.coord, 1),
            b.channel(self.coord, 2),
        )
    }

    fn cube_fetch(self, cube: Cube<'a>, face: Def<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let base = self
            .memory
            .layer_offset(cube.base, Some(face), cube.size, cube.pitch);
        self.compare(self.memory.fetch(x, y, cube.size, cube.pitch, base))
    }

    // Project a tap beyond the edge onto the adjacent face. Float and depth
    // formats select the X face at a corner.
    fn edge(self, cube: Cube<'a>, face: Def<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let b = self.memory.b;
        let n = cube.size;
        let last = b.iadd_imm(n, u64::MAX);
        let zero = b.imm_int(0);
        let [inside_x, inside_y] = [x, y].map(|v| b.iand(b.ige_imm(v, 0), b.ilt(v, n)));
        let clamp = |v| b.imin(b.imax(v, zero), last);
        let cx = clamp(x);
        let cy = clamp(y);
        let corner = b.iand(b.inot(inside_x), b.inot(inside_y));
        let own = b.ior(
            b.iand(inside_x, inside_y),
            b.iand(corner, b.ult_imm(face, 2)),
        );
        let ry = b.bcsel(corner, cy, y);
        let scale = b.u2f32(n);
        let local = |v| {
            b.fadd_imm(
                b.fdiv(b.fmul_imm(b.fadd_imm(b.i2f32(v), 0.5), 2.), scale),
                -1.,
            )
        };
        let sc = local(x);
        let tc = local(ry);
        let one = b.imm_float(1.);
        let minus = b.imm_float(-1.);
        let nsc = b.fneg(sc);
        let ntc = b.fneg(tc);
        // Invert the face table to recover a direction for this tap.
        let dx = b.bcsel(
            b.ieq_imm(face, 0),
            one,
            b.bcsel(
                b.ieq_imm(face, 1),
                minus,
                b.bcsel(b.ieq_imm(face, 5), nsc, sc),
            ),
        );
        let dy = b.bcsel(
            b.ieq_imm(face, 2),
            one,
            b.bcsel(b.ieq_imm(face, 3), minus, ntc),
        );
        let dz = b.bcsel(
            b.ieq_imm(face, 0),
            nsc,
            b.bcsel(
                b.ieq_imm(face, 1),
                sc,
                b.bcsel(
                    b.ieq_imm(face, 2),
                    tc,
                    b.bcsel(
                        b.ieq_imm(face, 3),
                        ntc,
                        b.bcsel(b.ieq_imm(face, 4), one, minus),
                    ),
                ),
            ),
        );
        let [other, s, t] = self.face(dx, dy, dz);
        let [x2, y2] = [s, t].map(|v| clamp(b.f2i32(b.ffloor(b.fmul(v, scale)))));
        b.bcsel(
            own,
            self.cube_fetch(cube, face, cx, cy),
            self.cube_fetch(cube, other, x2, y2),
        )
    }

    fn tap(self, cube: Cube<'a>, face: Def<'a>, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        let b = self.memory.b;
        if !matches!(
            b.format().kind,
            Kind::Rgba8 | Kind::Bgra8 | Kind::R8 | Kind::Rg8 | Kind::A8
        ) {
            return self.edge(cube, face, x, y);
        }
        // Average the three corner texels for 8-bit normalized formats.
        let n = cube.size;
        let last = b.iadd_imm(n, u64::MAX);
        let zero = b.imm_int(0);
        let [inside_x, inside_y] = [x, y].map(|v| b.iand(b.ige_imm(v, 0), b.ilt(v, n)));
        let corner = b.iand(b.inot(inside_x), b.inot(inside_y));
        let [cx, cy] = [x, y].map(|v| b.imin(b.imax(v, zero), last));
        let value = self.edge(cube, face, x, y);
        let sum = b.fadd(
            self.cube_fetch(cube, face, cx, cy),
            b.fadd(self.edge(cube, face, x, cy), self.edge(cube, face, cx, y)),
        );
        b.bcsel(corner, b.fmul_imm(sum, 1. / 3.), value)
    }

    fn snap(self, value: Def<'a>) -> Def<'a> {
        let b = self.memory.b;
        b.fmul_imm(b.fround_even(b.fmul_imm(value, 256.)), 1. / 256.)
    }

    pub(super) fn cube(
        self,
        linear: bool,
        lod: Option<Def<'a>>,
        first: Option<Def<'a>>,
    ) -> Def<'a> {
        let b = self.memory.b;
        let mp = self.memory.mip(lod);
        let size = b.channel(mp, 0);
        let pitch = b.channel(mp, 2);
        let base = self
            .memory
            .layer_offset(b.channel(mp, 3), first, size, pitch);
        let cube = Cube { size, pitch, base };
        let [face, s, t] = self.direction();
        let scale = b.u2f32(size);
        let zero = b.imm_int(0);
        let last = b.iadd_imm(size, u64::MAX);
        let u = b.fmul(s, scale);
        let v = b.fmul(t, scale);
        if !linear {
            let [x, y] = [u, v].map(|v| b.imin(b.imax(b.f2i32(b.ffloor(v)), zero), last));
            return self.cube_fetch(cube, face, x, y);
        }
        let [u, v] = [u, v].map(|v| self.snap(b.fadd_imm(v, -0.5)));
        let fu = b.ffloor(u);
        let fv = b.ffloor(v);
        let au = b.fsub(u, fu);
        let av = b.fsub(v, fv);
        let x0 = b.f2i32(fu);
        let y0 = b.f2i32(fv);
        let x1 = b.iadd_imm(x0, 1);
        let y1 = b.iadd_imm(y0, 1);
        let t00 = self.tap(cube, face, x0, y0);
        let t10 = self.tap(cube, face, x1, y0);
        let t01 = self.tap(cube, face, x0, y1);
        let t11 = self.tap(cube, face, x1, y1);
        b.flrp(b.flrp(t00, t10, au), b.flrp(t01, t11, au), av)
    }

    pub(super) fn gather_cube(self) -> Def<'a> {
        let b = self.memory.b;
        let mp = self.memory.mip(None);
        let size = b.channel(mp, 0);
        let pitch = b.channel(mp, 2);
        let base = self
            .memory
            .layer_offset(b.channel(mp, 3), self.layer(), size, pitch);
        let cube = Cube { size, pitch, base };
        let [face, s, t] = self.direction();
        let scale = b.u2f32(size);
        let [u, v] = [s, t].map(|v| self.snap(b.fadd_imm(b.fmul(v, scale), -0.5)));
        self.gather(u, v, |x, y| self.tap(cube, face, x, y))
    }
}
