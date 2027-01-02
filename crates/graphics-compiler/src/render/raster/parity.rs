//! The zeroed mf_draw fields touched by rp_draw at e0a1237. The native
//! Mesa fixture verifies all byte offsets in this record against mfv3d.h.
use super::*;

#[derive(Debug, PartialEq)]
#[repr(C, align(8))]
struct Draw([u8; 1360]);

impl Draw {
    fn float(&mut self, at: usize, value: f32) {
        self.0[at..at + 4].copy_from_slice(&value.to_ne_bytes());
    }
    fn scissor(&mut self, bounds: [u32; 4]) {
        for (word, value) in self.0[984..1000]
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .zip(bounds)
        {
            *word = value.to_ne_bytes();
        }
    }
    fn face(&mut self, at: usize, face: Stencil) {
        self.0[at..at + 7].copy_from_slice(&[
            face.func,
            face.fail_op,
            face.depth_fail_op,
            face.pass_op,
            face.compare_mask,
            face.write_mask,
            face.reference,
        ]);
    }
}

fn reference_face(f: MetalStencil, reference: u32) -> Stencil {
    let op = |value| {
        if value == 0 {
            1
        } else if value == 1 {
            0
        } else {
            value
        }
    };
    Stencil {
        func: f.compare,
        fail_op: op(f.fail),
        depth_fail_op: op(f.depth_fail),
        pass_op: op(f.pass),
        compare_mask: f.read_mask,
        write_mask: f.write_mask,
        reference: reference as u8,
    }
}

pub(crate) fn stencil() {
    for i in 0..=255_u8 {
        let face = MetalStencil {
            compare: i & 7,
            fail: i,
            depth_fail: i ^ 1,
            pass: 255 - i,
            read_mask: i.wrapping_add(1),
            write_mask: i.wrapping_add(2),
        };
        let reference = 0x12345600 + u32::from(i);
        assert_eq!(
            stencil_faces(face, face, reference, reference).front,
            reference_face(face, reference)
        );
    }
}

struct State {
    viewport: [f64; 6],
    enabled: bool,
    scissor: [u32; 4],
    has_zs: bool,
    depth: bool,
    stencil: bool,
    compare: u8,
    write: bool,
    clamp: bool,
    bounds: bool,
    bias: f32,
    slope: f32,
    stencil_enabled: bool,
    front: MetalStencil,
    back: MetalStencil,
    front_ref: u32,
    back_ref: u32,
    cull: u8,
    winding: u8,
    last: bool,
    fill: u8,
    indexed: bool,
    index_type: u8,
}

impl State {
    fn reference(&self, d: &mut Draw) -> bool {
        d.float(964, self.viewport[0] as f32);
        d.float(968, self.viewport[1] as f32);
        d.float(972, self.viewport[2] as f32);
        d.float(976, self.viewport[3] as f32);
        d.float(1040, self.viewport[4] as f32);
        d.float(1044, self.viewport[5] as f32);
        if self.enabled {
            let [x, y, w, h] = self.scissor;
            if w == 0 || h == 0 {
                return false;
            }
            d.0[980] = 1;
            d.scissor([x, y, x.wrapping_add(w), y.wrapping_add(h)]);
        }
        d.0[1064] = match self.cull {
            1 => 1,
            2 => 2,
            _ => 0,
        };
        d.0[1065] = u8::from(self.winding == 1);
        if self.has_zs {
            let depth = self.depth && (self.compare != 7 || self.write);
            d.0[1008] = u8::from(depth);
            d.0[1009] = u8::from(depth && self.write);
            d.0[1010] = self.compare;
            d.0[1011] = u8::from(self.clamp);
            d.0[1012] = u8::from(self.bias != 0. || self.slope != 0.);
            d.float(1020, self.bias);
            d.float(1016, self.slope);
            d.float(1024, -2.);
            d.0[1028] = u8::from(self.depth && self.bounds);
            d.float(1032, 0.25);
            d.float(1036, 0.875);
            if self.stencil && self.stencil_enabled {
                d.0[1048] = 1;
                d.face(1050, reference_face(self.front, self.front_ref));
                d.face(1057, reference_face(self.back, self.back_ref));
                d.0[1049] = u8::from(d.0[1050..1057] != d.0[1057..1064]);
            }
        }
        d.0[1106] = u8::from(!self.last);
        d.0[1076] = u8::from(self.fill != 0);
        d.0[1077] = u8::from(self.fill == 2);
        if self.indexed {
            d.0[1104] = u8::from(self.index_type == 1);
        }
        true
    }

    fn draw(&self, d: &mut Draw) -> bool {
        // The old viewport helper reads only initialized scissor fields.
        let width = if self.enabled { self.scissor[2] } else { 0 };
        let height = if width != 0 { self.scissor[3] } else { 0 };
        let scissor = if height != 0 {
            self.scissor
        } else {
            [0, 0, width, height]
        };
        let v = viewport(self.viewport, self.enabled, scissor);
        for (at, coordinate) in [964, 968, 972, 976, 1040, 1044].into_iter().zip(v.viewport) {
            d.float(at, coordinate);
        }
        d.0[980] = u8::from(v.has_scissor);
        d.scissor(v.scissor);
        if v.empty {
            return false;
        }
        if self.has_zs {
            let state = depth_stencil(
                self.depth,
                self.stencil,
                self.compare,
                self.depth && self.write,
                self.depth && self.bounds,
                self.stencil && self.stencil_enabled,
                [self.bias, self.slope],
            );
            d.0[1008..1013].copy_from_slice(&[
                state.depth_enable.into(),
                state.depth_write.into(),
                self.compare,
                self.clamp.into(),
                state.depth_bias_enable.into(),
            ]);
            d.float(1016, self.slope);
            d.float(1020, self.bias);
            d.float(1024, -2.);
            d.0[1028] = state.depth_bounds_enable.into();
            d.float(1032, 0.25);
            d.float(1036, 0.875);
            d.0[1048] = state.stencil_enable.into();
            if state.stencil_enable {
                let faces = stencil_faces(self.front, self.back, self.front_ref, self.back_ref);
                d.face(1050, faces.front);
                d.face(1057, faces.back);
                d.0[1049] = faces.two_sided.into();
            }
        }
        let r = raster(
            self.cull,
            self.winding,
            self.last,
            self.fill,
            if self.indexed { self.index_type } else { 0 },
        );
        d.0[1064] = r.cull_mode;
        d.0[1065] = r.front_ccw.into();
        d.0[1106] = r.provoking_first.into();
        d.0[1076] = r.wireframe.into();
        d.0[1077] = r.wirepoints.into();
        d.0[1104] = r.index_type;
        true
    }
}

pub(crate) fn states() {
    let biases = [0., -0., 0.25, -1., f32::INFINITY, f32::NAN];
    let front = MetalStencil {
        compare: 7,
        fail: 1,
        depth_fail: 0,
        pass: 2,
        read_mask: 0x7f,
        write_mask: 0xfe,
    };
    for flags in 0..256 {
        for i in 0..=255_u8 {
            let scissor = match i % 5 {
                1 => [2, 3, 0, 11],
                2 => [2, 3, 7, 0],
                4 => [u32::MAX, u32::MAX - 5, 7, 11],
                _ => [2, 3, 7, 11],
            };
            let s = State {
                viewport: [-0., -1. / 7., 16777217., 4096.25, 1. / 3., 1.],
                enabled: i % 5 != 0,
                scissor,
                has_zs: flags & 1 != 0,
                depth: flags & 2 != 0,
                stencil: flags & 4 != 0,
                write: flags & 8 != 0,
                bounds: flags & 16 != 0,
                stencil_enabled: flags & 32 != 0,
                last: flags & 64 != 0,
                indexed: flags & 128 != 0,
                compare: i % 8,
                clamp: i & 8 != 0,
                bias: biases[usize::from(i % 6)],
                slope: biases[usize::from(i / 6 % 6)],
                front,
                back: MetalStencil {
                    write_mask: front.write_mask ^ (i & 1),
                    ..front
                },
                front_ref: 0x1234,
                back_ref: if i & 2 != 0 { 0x1235 } else { 0xfe34 },
                cull: i % 4,
                winding: i / 4 % 3,
                fill: i / 12 % 4,
                index_type: i % 3,
            };
            let mut expected = Draw([0; 1360]);
            let mut actual = Draw([0; 1360]);
            assert_eq!(s.draw(&mut actual), s.reference(&mut expected));
            assert_eq!(actual, expected);
        }
    }
}
