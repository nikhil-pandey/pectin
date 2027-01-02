//! Packed and two-plane video layers. The 10-bit case deliberately keeps
//! random low padding bits and a separate 128-byte chroma stride.
use super::entry_ffi;
use super::frame::compare_region;
use super::offline::{Gpu, Image};
use super::picture::Texture;
use super::reference::pack;
use super::sampling::Sampler;
use super::v3d;
use crate::color::display;
use crate::drawing_ffi::{ClientDraw, Source};
use crate::stage;
use std::{println, vec, vec::Vec};

// SAFETY: The single-threaded fixture uses the same platform PRNG and seed
// sequence as the original workload. No pointers cross this interface.
unsafe extern "C" {
    fn srand(seed: u32);
    fn rand() -> i32;
}

const BT709: [f64; 2] = [0.2126, 0.0722];
const BT601: [f64; 2] = [0.299, 0.114];
const PACKED: i32 = 12;
const Y_FIRST: i32 = 13;
const PLANAR: i32 = 14;
const X420: i32 = 15;

#[derive(Clone, Copy)]
struct Case {
    label: &'static str,
    rect: [usize; 4],
    source: usize,
    format: i32,
    coefficients: [f64; 2],
    full: bool,
    raw: bool,
    linear: bool,
    staged: bool,
}

const FIRST: Case = Case {
    label: "w8 ycc 2vuy 709 2x lin",
    rect: [0, 0, 64, 32],
    source: 0,
    format: PACKED,
    coefficients: BT709,
    full: false,
    raw: false,
    linear: true,
    staged: false,
};
const PACKED_CASES: [Case; 4] = [
    FIRST,
    Case {
        label: "w8 ycc yuvs 601 1:1 nn",
        rect: [64, 0, 96, 16],
        source: 1,
        format: Y_FIRST,
        coefficients: BT601,
        linear: false,
        ..FIRST
    },
    Case {
        label: "w8 ycc yuvf full 2x",
        rect: [0, 32, 64, 64],
        source: 1,
        format: Y_FIRST,
        coefficients: BT601,
        full: true,
        ..FIRST
    },
    Case {
        label: "w8 gbgr422 raw 2x",
        rect: [64, 32, 128, 64],
        source: 1,
        format: Y_FIRST,
        coefficients: BT601,
        raw: true,
        ..FIRST
    },
];
const TWO_PLANE: Case = Case {
    label: "w9 420v 709 2x lin",
    format: PLANAR,
    ..FIRST
};
const PLANAR_CASES: [Case; 4] = [
    TWO_PLANE,
    Case {
        label: "w9 420f 601 1:1 nn",
        rect: [64, 0, 96, 16],
        coefficients: BT601,
        full: true,
        linear: false,
        ..TWO_PLANE
    },
    Case {
        label: "w9 422v 601 2x lin",
        rect: [0, 32, 64, 64],
        source: 1,
        coefficients: BT601,
        ..TWO_PLANE
    },
    Case {
        label: "w9 444v 709 2x staged",
        rect: [64, 32, 128, 64],
        source: 2,
        staged: true,
        ..TWO_PLANE
    },
];
const TEN_BIT: Case = Case {
    label: "x420 709 10-bit",
    format: X420,
    rect: [96, 0, 128, 16],
    ..TWO_PLANE
};

struct Target {
    image: Image,
    expected: Vec<u32>,
}

impl Target {
    fn new(image: Image, sources: &[Image], background: u32, seed: u32) -> Self {
        let expected = vec![background; 128 * 64];
        // SAFETY: All of these images are fresh and their CPU mappings are
        // unshared. Each source descriptor covers its full allocation.
        unsafe {
            v3d::window::mapping(image.buffer)
                .cast::<u32>()
                .copy_from_nonoverlapping(expected.as_ptr(), expected.len());
            srand(seed);
            for src in sources {
                let data = v3d::window::mapping(src.buffer).cast::<u8>();
                for index in 0..src.surface.len as usize {
                    data.add(index).write(rand() as u8);
                }
            }
        }
        Self { image, expected }
    }

    fn render(&mut self, gpu: &Gpu, sources: &[Image], case: Case) -> i32 {
        let src = &sources[case.source];
        let mut texture = src.surface.clone();
        texture.fmt = case.format;
        texture.normalized = case.linear.into();
        texture.linear = case.linear.into();
        let [kr, kb] = case.coefficients;
        texture.matrix = display::ycc(case.raw, kr, kb, case.full);
        // SAFETY: These images remain mapped as immutable inputs through the
        // last submission. Only the planar fixtures use the second plane.
        let base = unsafe { v3d::window::mapping(src.buffer).cast::<u8>() };
        let mut reference = Texture {
            base,
            width: 32,
            height: 16,
            pitch: 64,
            format: case.format,
            linear: texture.linear,
            matrix: texture.matrix.as_ptr(),
            ..Texture::default()
        };
        if matches!(case.format, PLANAR | X420) {
            let [cw, ch] = [[16, 8], [16, 16], [32, 16]][case.source];
            texture.bpp = if case.format == X420 { 2 } else { 1 };
            texture.alpha_offset = 2048;
            texture.alpha_pitch = 128;
            texture.chroma_width = cw;
            texture.chroma_height = ch;
            // SAFETY: The second plane occupies at most 16 rows at offset
            // 2048 in each 8192-byte allocation.
            reference.alpha = unsafe { base.add(2048) };
            reference.alpha_pitch = 128;
            reference.chroma_width = cw as i32;
            reference.chroma_height = ch as i32;
            if case.staged {
                texture.reference.handle = 0;
                texture.va = 0;
                texture.len = 64 * 16;
                texture.cpu = base;
                texture.alpha_cpu = reference.alpha;
                texture.alpha_offset = 0;
            }
        }
        let draw = self.picture(texture.clone(), false);
        let vertices = quad(case.rect, case.linear);
        let queued = gpu.queue_strip(draw, &vertices);
        if case.format != X420 && std::env::var_os("FLUSH_EACH").is_some() {
            entry_ffi::flush_shared();
        }
        if case.format == X420 && queued == 0 {
            return 0;
        }
        // SAFETY: The source is initialized, both pitches cover every
        // referenced sample and texture retains its matrix through sampling.
        let sampler = unsafe { Sampler::new(&reference) };
        let [x0, y0, x1, y1] = case.rect;
        for y in y0..y1 {
            for x in x0..x1 {
                let u = ((x - x0) as f32 + 0.5) * 32. / (x1 - x0) as f32;
                let v = ((y - y0) as f32 + 0.5) * 16. / (y1 - y0) as f32;
                let [r, g, b, _] = sampler.sample(u, v);
                self.expected[y * 128 + x] = pack([r, g, b, 1.], 0);
            }
        }
        if case.format == X420 {
            // The chroma pairs must start on a word boundary.
            texture.alpha_offset += 2;
            if gpu.queue_strip(self.picture(texture, false), &vertices) != 0 {
                return 0;
            }
        }
        queued
    }

    fn picture(&self, texture: Source, blur: bool) -> ClientDraw {
        let mut draw = ClientDraw {
            dst: self.image.surface.clone(),
            op: if blur { stage::BLUR } else { stage::IMG },
            inputs: if blur {
                [
                    stage::TEX,
                    if texture.fmt == PACKED {
                        0
                    } else {
                        stage::WHITE
                    },
                ]
            } else {
                [stage::XRG, stage::WHITE]
            },
            textures: [texture, Source::default()],
            clip_x1: 128,
            clip_y1: 64,
            ..ClientDraw::default()
        };
        if blur {
            draw.blur_taps = 1;
            draw.blur_w[0] = 1.;
        }
        draw
    }

    fn declined(&self, gpu: &Gpu, src: &Image, offset: Option<u32>, blur: bool) -> bool {
        let mut texture = src.surface.clone();
        texture.linear = 1;
        texture.normalized = 1;
        texture.matrix = display::ycc(false, BT601[0], BT601[1], false);
        if let Some(offset) = offset {
            texture.fmt = PLANAR;
            texture.alpha_offset = offset;
            texture.alpha_pitch = 128;
            texture.chroma_width = 16;
            texture.chroma_height = 8;
        } else {
            texture.fmt = PACKED;
        }
        gpu.queue_strip(self.picture(texture, blur), &quad([0, 0, 8, 8], true)) == 0
    }
}

fn quad([x0, y0, x1, y1]: [usize; 4], normalized: bool) -> [[f32; 10]; 4] {
    let (u, v) = if normalized { (1., 1.) } else { (32., 16.) };
    [
        (x0, y0, 0., 0.),
        (x1, y0, u, 0.),
        (x0, y1, 0., v),
        (x1, y1, u, v),
    ]
    .map(|(x, y, u, v)| [x as f32, y as f32, u, v, u, v, 1., 1., 1., 1.])
}

pub(super) struct Video {
    packed: Target,
    planar: Target,
    pub(super) failed: bool,
}

impl Gpu {
    pub(super) fn video(&self) -> Result<Video, i32> {
        let target = self.image(c"y8_dst", 128, 64, 128 * 4, 4, 128 * 64 * 4);
        let packed = [
            self.image(c"y8_2vuy", 32, 16, 64, 2, 64 * 16),
            self.image(c"y8_yuvs", 32, 16, 64, 2, 64 * 16),
        ];
        let (Some(target), [Some(a), Some(b)]) = (target, packed) else {
            println!("FAIL BO allocation (wave 8)");
            return Err(2);
        };
        let inputs = [a, b];
        let mut packed = Target::new(target, &inputs, 0xff102030, 49);
        let count: i32 = PACKED_CASES
            .into_iter()
            .map(|case| packed.render(self, &inputs, case))
            .sum();
        let refused = packed.declined(self, &inputs[0], None, true);
        let status = if refused { "declined" } else { "ACCEPTED" };
        println!(
            "w8 ycc: {count} of 4 Y'CbCr draws queued, raw-texel blur of a Y'CbCr source {status}"
        );
        let mut failed = count != 4 || !refused;
        entry_ffi::end_encoding();

        let target = self.image(c"y9_dst", 128, 64, 128 * 4, 4, 128 * 64 * 4);
        let planar =
            [c"y9_420", c"y9_422", c"y9_444"].map(|name| self.image(name, 32, 16, 64, 1, 8192));
        let (Some(target), [Some(a), Some(b), Some(c)]) = (target, planar) else {
            println!("FAIL BO allocation (wave 9)");
            return Err(2);
        };
        let inputs = [a, b, c];
        let mut planar = Target::new(target, &inputs, 0xff302010, 4902);
        let count: i32 = PLANAR_CASES
            .into_iter()
            .map(|case| planar.render(self, &inputs, case))
            .sum();
        if planar.render(self, &inputs, TEN_BIT) == 0 {
            return Err(1);
        }
        let declined = [(2049, false), (8192 - 128 * 4, false), (2048, true)]
            .into_iter()
            .filter(|&(offset, blur)| planar.declined(self, &inputs[0], Some(offset), blur))
            .count();
        println!(
            "w9 ycc 2-plane: {count} of 4 draws queued, {declined} of 3 bad draws (odd chroma offset, chroma past the BO, blur) declined"
        );
        failed |= count != 4 || declined != 3;
        entry_ffi::end_encoding();
        Ok(Video {
            packed,
            planar,
            failed,
        })
    }
}

impl Video {
    pub(super) fn compare(&self) -> bool {
        let mut failed = false;
        for (target, cases) in [
            (&self.packed, PACKED_CASES.as_slice()),
            (&self.planar, core::slice::from_ref(&TEN_BIT)),
            (&self.planar, PLANAR_CASES.as_slice()),
        ] {
            // SAFETY: The main frame has retired all submissions before reading
            // these two initialized and independently allocated targets.
            let actual = unsafe {
                core::slice::from_raw_parts(
                    v3d::window::mapping(target.image.buffer).cast::<u32>(),
                    128 * 64,
                )
            };
            for case in cases {
                failed |= compare_region(case.label, actual, &target.expected, 128, case.rect, 2);
            }
        }
        failed
    }
}
