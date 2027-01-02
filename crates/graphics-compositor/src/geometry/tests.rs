//! Vertex expansion, read footprints, blur crops and coverage from geometry_parity.c at 8d8e538c.
//! The independent formulas come from the mfws.c references at 0ba96e3 and 2da7fdf.
#![allow(
    unsafe_code,
    reason = "project native geometry fields and capture the V3D coverage call"
)]

use crate::descriptor::ClientDraw;
use crate::display::Target;
use crate::geometry::{Crop, Rect};
use crate::geometry_ffi::Transform;
use crate::inputs::Inputs;
use core::ffi::c_void;
use core::ptr::{from_mut, from_ref, null, null_mut};
use std::vec;
use std::vec::Vec;

const CLIP: Rect = Rect {
    x0: 1,
    y0: 3,
    x1: 257,
    y1: 450,
};
const CAPACITY: usize = 513 * 3;
type Vertex = [f32; 10];

// GCC's unoptimized ARM64 fixture rounds the product separately. Clang
// contracts on ARM64 even in debug builds. Intel always rounds separately.
const GCC_DEBUG: bool = cfg!(all(
    target_arch = "aarch64",
    target_os = "linux",
    debug_assertions
));

fn reference_transform(x: f32, scale: f32, offset: f32) -> f32 {
    if cfg!(all(target_arch = "aarch64", target_feature = "neon")) && !GCC_DEBUG {
        x.mul_add(scale, offset)
    } else {
        x * scale + offset
    }
}

#[derive(Default, Debug, PartialEq)]
struct Coverage {
    touched: Vec<Rect>,
    full: Vec<Rect>,
    whole: bool,
}

struct Job {
    address: *mut c_void,
    result: Coverage,
}

// This is the size probe from geometry_parity.c. The renderer's typed
// V3D operation fixes the format to RGBA16F before it reaches the allocator.
pub(crate) fn blur_uif_bytes(width: u32, height: u32) -> u32 {
    width * height * 8
}

/// # Safety
/// Supply the fixture job exclusively with the two disjoint initialized
/// rectangle prefixes. A null full list means whole-draw coverage.
pub(crate) unsafe fn cover_job(
    job: *mut c_void,
    touch: *const c_void,
    nt: u32,
    full: *const c_void,
    nf: u32,
) {
    // SAFETY: The caller lends the fixture job for this synchronous capture.
    let target = unsafe { &mut *job.cast::<Job>() };
    assert_eq!(target.address, job);
    assert!(nt <= 512 && nf <= 256);
    target.result.whole = full.is_null();
    // SAFETY: Touch always names either the clip or the initialized scratch array.
    let touched = unsafe { core::slice::from_raw_parts(touch.cast::<Rect>(), nt as usize) };
    target.result.touched.extend_from_slice(touched);
    if nf != 0 {
        assert!(!full.is_null());
        // SAFETY: The nonempty full list lends this initialized prefix.
        let covered = unsafe { core::slice::from_raw_parts(full.cast::<Rect>(), nf as usize) };
        target.result.full.extend_from_slice(covered);
    }
}

struct Case<'a> {
    vertices: &'a [Vertex],
    valid: Option<&'a [u8]>,
    strip: bool,
    width: u32,
    height: u32,
    offsets: [f32; 16],
}

impl Case<'_> {
    fn valid(&self, i: usize) -> bool {
        self.valid.is_none_or(|bytes| bytes[i] != 0)
    }
    fn triangles(&self) -> usize {
        if self.strip {
            self.vertices.len().saturating_sub(2)
        } else {
            self.vertices.len() / 3
        }
    }
    fn start(&self, index: usize) -> usize {
        if self.strip { index } else { 3 * index }
    }

    fn reference_vertices(&self, output: &mut [Vertex]) -> (usize, Rect) {
        let sx = 2.0 / self.width as f32;
        let sy = 2.0 / self.height as f32;
        let mut n = 0;
        for t in 0..self.triangles() {
            let start = self.start(t);
            if !(start..start + 3).all(|i| self.valid(i)) {
                continue;
            }
            for v in &self.vertices[start..start + 3] {
                output[n] = *v;
                output[n][0] = reference_transform(v[0], sx, -1.);
                output[n][1] = reference_transform(-v[1], sy, 1.);
                n += 1;
            }
        }
        if n == 0 {
            return (0, CLIP);
        }
        let mut low = [1e30_f32; 2];
        let mut high = [-1e30_f32; 2];
        for (i, v) in self.vertices.iter().enumerate() {
            if !self.valid(i) {
                continue;
            }
            for axis in 0..2 {
                if v[axis] < low[axis] {
                    low[axis] = v[axis];
                }
                if v[axis] > high[axis] {
                    high[axis] = v[axis];
                }
            }
        }
        let clip = Rect {
            x0: CLIP.x0.max((low[0] - 1.) as i32),
            y0: CLIP.y0.max((low[1] - 1.) as i32),
            x1: CLIP.x1.min((high[0] + 2.) as i32),
            y1: CLIP.y1.min((high[1] + 2.) as i32),
        };
        if clip.x0 >= clip.x1 || clip.y0 >= clip.y1 {
            (0, CLIP)
        } else {
            (n, clip)
        }
    }

    fn extrema(&self, selected_only: bool) -> Option<[f32; 4]> {
        let mut x0 = f32::INFINITY;
        let mut y0 = f32::INFINITY;
        let mut x1 = f32::NEG_INFINITY;
        let mut y1 = f32::NEG_INFINITY;
        for (i, v) in self.vertices.iter().enumerate() {
            if selected_only && !self.valid(i) {
                continue;
            }
            let (u, v) = (v[2], v[3]);
            if !u.is_finite() || !v.is_finite() {
                return None;
            }
            x0 = x0.min(u);
            x1 = x1.max(u);
            y0 = y0.min(v);
            y1 = y1.max(v);
        }
        Some([x0, y0, x1, y1])
    }

    fn radius(&self) -> (f32, f32) {
        let mut dx = 0_f32;
        let mut dy = 0_f32;
        for i in 0..4 {
            dx = dx.max(self.offsets[2 * i].abs());
            dy = dy.max(self.offsets[2 * i + 1].abs());
        }
        (dx, dy)
    }

    fn reference_read(&self, blur: bool) -> Option<Rect> {
        if self.vertices.is_empty() {
            return None;
        }
        let [x0, y0, x1, y1] = self.extrema(false)?;
        let (dx, dy) = if blur { self.radius() } else { (0., 0.) };
        let (w, h) = (self.width as f32, self.height as f32);
        Some(Rect {
            x0: (((x0 - dx) * w).floor() - 1.).clamp(0., w - 1.) as i32,
            y0: (((y0 - dy) * h).floor() - 1.).clamp(0., h - 1.) as i32,
            x1: (((x1 + dx) * w).ceil() + 1.).clamp(1., w) as i32,
            y1: (((y1 + dy) * h).ceil() + 1.).clamp(1., h) as i32,
        })
    }

    fn reference_crop(&self) -> Option<[u32; 5]> {
        let [x0, y0, x1, y1] = self.extrema(true)?;
        let (dx, dy) = self.radius();
        let (w, h) = (self.width as f32, self.height as f32);
        let x = reference_transform(x0 - dx, w, -1.).clamp(0., w - 1.) as u32 & !7;
        let y = reference_transform(y0 - dy, h, -1.).clamp(0., h - 1.) as u32;
        let end_x = reference_transform(x1 + dx, w, 1.).ceil().clamp(1., w) as u32;
        let end_y = reference_transform(y1 + dy, h, 1.).ceil().clamp(1., h) as u32;
        if end_x <= x || end_y <= y {
            return None;
        }
        let width = end_x - x;
        let height = end_y - y;
        let bytes = width * height * 8;
        (width <= 80 && height <= 80 && bytes != 0).then_some([x, y, width, height, bytes])
    }

    fn reference_cover(&self, opaque: bool) -> Coverage {
        let whole = || Coverage {
            touched: vec![CLIP],
            full: Vec::new(),
            whole: true,
        };
        if self.triangles() > 512 {
            return whole();
        }
        let mut out = Coverage::default();
        let mut previous = None;
        for t in 0..self.triangles() {
            let start = self.start(t);
            if !(start..start + 3).all(|i| self.valid(i)) {
                previous = None;
                continue;
            }
            let triangle = &self.vertices[start..start + 3];
            let mut b = [
                triangle[0][0],
                triangle[0][1],
                triangle[0][0],
                triangle[0][1],
            ];
            for v in triangle {
                if !(v[0].abs() < 1e6 && v[1].abs() < 1e6) {
                    return whole();
                }
                b[0] = b[0].min(v[0]);
                b[1] = b[1].min(v[1]);
                b[2] = b[2].max(v[0]);
                b[3] = b[3].max(v[1]);
            }
            let bounds = |margin: f32, list: &mut Vec<Rect>| {
                let r = Rect {
                    x0: CLIP.x0.max((b[0] - 0.5 - margin).ceil() as i32),
                    y0: CLIP.y0.max((b[1] - 0.5 - margin).ceil() as i32),
                    x1: CLIP.x1.min((b[2] - 0.5 + margin).floor() as i32 + 1),
                    y1: CLIP.y1.min((b[3] - 0.5 + margin).floor() as i32 + 1),
                };
                if r.x0 < r.x1 && r.y0 < r.y1 {
                    list.push(r);
                }
            };
            bounds(0.0625, &mut out.touched);
            if !opaque {
                continue;
            }
            // A missing corner and its opposite in the next triangle cover
            // the whole box. Record corners as a bit set, preserving signed zero in b.
            let mut corners = 0_u32;
            for v in triangle {
                if (v[0] == b[0] || v[0] == b[2]) && (v[1] == b[1] || v[1] == b[3]) {
                    let corner = u32::from(v[0] == b[2]) + 2 * u32::from(v[1] == b[3]);
                    corners |= 1 << corner;
                }
            }
            if corners.count_ones() != 3 || b[0] >= b[2] || b[1] >= b[3] {
                previous = None;
                continue;
            }
            let missing = (!corners).trailing_zeros();
            let words = b.map(f32::to_bits);
            if previous == Some((3 - missing, words)) && out.full.len() < 256 {
                bounds(-0.0625, &mut out.full);
                previous = None;
            } else {
                previous = Some((missing, words));
            }
        }
        out
    }

    fn compare(&self, expected: &mut [Vertex], output: &mut [Vertex]) {
        let mut draw = ClientDraw {
            count: self.vertices.len() as u32,
            strip: self.strip as i32,
            verts: self.vertices.as_ptr().cast(),
            vok: self.valid.map_or(null(), |v| v.as_ptr()),
            blur_taps: 4,
            blur_sym: 2,
            blur_off: self.offsets,
            ..ClientDraw::default()
        };
        draw.dst.width = 64;
        draw.dst.height = 64;
        let source = &mut draw.textures[0];
        source.reference.handle = 2;
        source.width = self.width;
        source.height = self.height;
        source.pitch = 2112;
        source.fmt = 6;
        source.clean = 1;
        source.linear = 1;
        source.normalized = 1;
        let viewport = Target {
            width: self.width,
            height: self.height,
            ..Target::default()
        };
        let raw = from_ref(&draw).cast();
        let mut touched = [Rect::default(); 512];
        let mut full = [Rect::default(); 256];
        // SAFETY: The complete descriptor, vertex words and optional validity
        // bytes remain live throughout every projection and coverage check.
        let fields = unsafe { Inputs::project(raw) };
        let transform = if GCC_DEBUG {
            Transform::Separate
        } else {
            Transform::Metal
        };
        let triangles = self.triangles();
        let expected = &mut expected[..triangles * 3];
        let output = &mut output[..triangles * 3];
        let sentinel = [f32::from_bits(0xa5a5_a5a5); 10];
        output.fill(sentinel);
        expected.fill(sentinel);
        let (count, clip) = self.reference_vertices(expected);
        let mut actual = CLIP;
        // SAFETY: Scratch arrays are exclusive and each original vertex
        // consists of ten initialized floats matching the checked Vertex layout.
        let coverage = unsafe { ClientDraw::coverage(raw, &mut touched, &mut full) };
        // SAFETY: The disjoint output reserves three vertices per triangle.
        let written = unsafe {
            coverage.emit(
                &fields,
                &viewport,
                transform,
                output.as_mut_ptr().cast(),
                &mut actual,
            )
        };
        assert_eq!((written as usize, actual), (count, clip));
        for (got, want) in output.iter().zip(expected.iter()) {
            assert_eq!(got.map(f32::to_bits), want.map(f32::to_bits));
        }
        for mode in [false, true] {
            // SAFETY: Every vertex, including rejected slots, supplies initialized UVs.
            let area = unsafe { fields.area(mode) };
            assert_eq!(
                area.as_ref().map(|(_, rect)| *rect),
                self.reference_read(mode)
            );
            if let Some((raster, _)) = area {
                assert_eq!(fields.textures[0], from_ref(&draw.textures[0]));
                assert_eq!(raster.handle, 2);
            }
            let mut job = Job {
                address: null_mut(),
                result: Coverage::default(),
            };
            job.address = (&raw mut job).cast();
            let address = from_mut(&mut job).cast();
            // SAFETY: Both scratch arrays are writable and no preceding
            // measurement retains a borrow. The fixture owns the job.
            let coverage = unsafe { ClientDraw::coverage(raw, &mut touched, &mut full) };
            // SAFETY: The synchronous probe consumes only the initialized prefixes.
            unsafe { coverage.record(address, triangles as u32, mode, CLIP) };
            assert_eq!(job.result, self.reference_cover(mode));
        }
        // SAFETY: The first texture and all four tap pairs are initialized.
        let source = unsafe { ClientDraw::blur_source(raw) };
        let mut crop = Crop::default();
        let accepted = source.eligible(|word| {
            assert_eq!(word, c"blurtmu");
            false
        })
            // SAFETY: Only an eligible descriptor reaches these valid positions.
            && unsafe {fields.crop(&mut crop,transform)};
        assert_eq!(
            accepted.then_some([crop.x, crop.y, crop.width, crop.height, crop.bytes]),
            self.reference_crop()
        );
    }
}

#[test]
fn compositor_geometry() {
    let mut vertices: Vec<Vertex> = (0..CAPACITY)
        .map(|i| {
            let corner = [0, 1, 2, 2, 1, 3][i % 6];
            let right = corner & 1 != 0;
            let bottom = corner & 2 != 0;
            [
                if right { 240.5625 } else { 1.4375 },
                if bottom { 467. } else { 17.5 },
                if right { 0.25 } else { 0.1 },
                if bottom { 0.375 } else { -0.1 },
                0.,
                0.,
                i as f32,
                0.,
                0.,
                0.,
            ]
        })
        .collect();
    let mut expected = vec![[0.; 10]; CAPACITY * 3];
    let mut output = expected.clone();
    let mut compare = |vertices: &[Vertex], valid: Option<&[u8]>, strip, width, height, offsets| {
        Case {
            vertices,
            valid,
            strip,
            width,
            height,
            offsets,
        }
        .compare(&mut expected, &mut output);
    };
    for strip in [false, true] {
        for count in 0..=CAPACITY {
            compare(&vertices[..count], None, strip, 257, 123, [0.; 16]);
        }
        for mask in 0..64 {
            let valid: [u8; 6] = core::array::from_fn(|i| (mask >> i) & 1);
            compare(&vertices[..6], Some(&valid), strip, 257, 123, [0.; 16]);
        }
    }
    for value in [
        f32::NAN,
        f32::INFINITY,
        f32::NEG_INFINITY,
        -1e6,
        1e6,
        -0.,
        0.,
        0.4375,
        0.5625,
        1.,
        2.,
        0.3,
    ] {
        let saved = vertices[0];
        vertices[0][0] = value;
        vertices[0][2] = value;
        compare(&vertices[..6], None, false, 257, 123, [0.; 16]);
        vertices[0] = saved;
    }
    for width in 1..=8192 {
        let height = 8193 - width;
        let mut offsets = [0.; 16];
        offsets[0] = 0.75 / width as f32;
        offsets[3] = -0.25 / height as f32;
        for (j, v) in vertices[..6].iter_mut().enumerate() {
            v[2] = (width % 129 + j as u32 * 11) as f32 / width as f32;
            v[3] = (width % 63 + j as u32 * 7) as f32 / height as f32;
        }
        compare(&vertices[..6], None, false, width, height, offsets);
    }
}
