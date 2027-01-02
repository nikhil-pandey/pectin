//! Draw parameter workload from draw_locked in mfws.c at 20fd91c.
//! Build expected bytes by the original UBO offsets independently of Params.
use super::{ClientDraw, Raster, Stages};
use crate::params::Params;
use crate::params_ffi;
use core::mem::{MaybeUninit, offset_of};

const PITCH: [u32; 2] = [17, 0x8000_0000];
const ALPHA_OFFSET: [u32; 2] = [0xffff_fff0, 43];
const ALPHA_PITCH: [u32; 2] = [3, 512];

#[repr(C, align(4))]
struct Aligned<T>(T);

const _: () = {
    assert!(align_of::<Aligned<[u8; 4096]>>() == align_of::<Params>());
    assert!(size_of::<Aligned<[u8; 4096]>>() == 4 * size_of::<Params>());
    assert!(offset_of!(ClientDraw, copy_edge) - offset_of!(ClientDraw, blend_state) == 720);
};

fn pattern<const N: usize>(seed: usize) -> [u8; N] {
    core::array::from_fn(|i| (seed + i * 37 + i / 31) as u8)
}

struct Expected([u8; 4096]);

impl Expected {
    fn words(&mut self, offset: usize, words: &[u32]) {
        for (word, out) in words.iter().zip(self.0[offset..].as_chunks_mut::<4>().0) {
            out.copy_from_slice(&word.to_ne_bytes());
        }
    }

    fn texture(&mut self, draw: &ClientDraw, stages: &Stages, slot: usize, matrix: &[u8; 48]) {
        let source = &draw.textures[slot];
        let format = stages.formats[slot];
        let border = u32::from(stages.op == 15 && slot == 0);
        let w = source.width - border;
        let h = source.height - border;
        let (fw, fh) = (w as f32, h as f32);
        let (sx, sy) = if source.normalized == 0 {
            (1.0, 1.0)
        } else {
            (fw, fh)
        };
        self.words(
            slot * 32,
            &[
                sx.to_bits(),
                sy.to_bits(),
                fw.to_bits(),
                fh.to_bits(),
                w,
                h,
                PITCH[slot],
            ],
        );
        self.words(576 + 4 * slot, &[ALPHA_OFFSET[slot]]);
        self.words(584 + 4 * slot, &[ALPHA_PITCH[slot]]);
        if source.next_mix > 0.0 {
            self.words(772 + 4 * slot, &[source.next_mix.to_bits()]);
            self.words(
                992 + 16 * slot,
                &[
                    source.next_width,
                    source.next_height,
                    source.next_pitch,
                    source.next_offset,
                ],
            );
        }
        if (12..=15).contains(&format) {
            let start = 864 + 48 * slot;
            self.0[start..start + 48].copy_from_slice(matrix);
        }
        if matches!(format, 14 | 15) {
            let cw = source.chroma_width;
            let ch = source.chroma_height;
            self.words(
                960 + 16 * slot,
                &[
                    (cw as f32 / source.width as f32).to_bits(),
                    (ch as f32 / source.height as f32).to_bits(),
                    ((cw - 1) as f32).to_bits(),
                    ((ch - 1) as f32).to_bits(),
                ],
            );
            let last = (source.width - 1) * if format == 15 { 2 } else { 1 };
            self.words(28 + 32 * slot, &[(last & !3).wrapping_sub(4)]);
        }
    }

    fn draw(&mut self, op: i32, variant: usize, draw: &ClientDraw, fields: &[u8; 720]) {
        let bytes = |start: usize, count: usize| &fields[start - 572..start - 572 + count];
        for (i, &byte) in fields[..6].iter().enumerate() {
            self.words(64 + i * 4, &[u32::from(byte)]);
        }
        self.words(88, &[(variant >> 4) as u32]);
        if matches!(op, 8 | 9) {
            self.0[96..184].copy_from_slice(bytes(808, 88));
            self.words(184, &[u32::from(variant & 64 != 0)]);
        }
        if variant & 16 != 0 {
            self.0[192..280].copy_from_slice(bytes(900, 88));
            self.words(280, &[u32::from(variant & 128 != 0)]);
        }
        self.0[288..336].copy_from_slice(bytes(756, 48));
        self.0[336..444].copy_from_slice(bytes(580, 108));
        self.words(444, &[u32::from(variant & 16 != 0)]);
        if op == 20 {
            self.0[800..856].copy_from_slice(bytes(692, 56));
            self.words(856, &[u32::from(variant & 32 != 0)]);
            self.words(568, &[4]);
        }
        if matches!(op, 14 | 21 | 22) {
            self.0[464..564].copy_from_slice(bytes(988, 100));
            let taps = draw.blur_taps as u32;
            let n = match op {
                14 => taps,
                21 if draw.copy_edge == 1 => 4,
                21 => 16,
                _ => {
                    self.words(564, &[u32::from(draw.copy_edge != 0)]);
                    match taps {
                        1..=8 => 2 * taps,
                        102.. if taps.is_multiple_of(2) => (taps - 100) / 2,
                        102.. => taps - 100,
                        _ => 0,
                    }
                }
            };
            self.words(568, &[n]);
            if op == 22 && taps >= 102 {
                self.words(572, &[(1.0 / (n * n) as f32).to_bits()]);
            }
        }
        if op == 15 {
            self.0[592..652].copy_from_slice(bytes(1100, 60));
        }
        if draw.texfn == 8 {
            self.0[656..736].copy_from_slice(bytes(1160, 80));
        } else if (16..=18).contains(&op) {
            self.0[656..772].copy_from_slice(bytes(1160, 116));
        }
        if matches!(op, 19 | 22 | 23) {
            self.0[784..800].copy_from_slice(bytes(1276, 16));
        }
    }

    fn compare(&self, actual: &[u8; 4096], op: i32, format: i32, variant: usize) {
        if self.0 != *actual {
            let i = self.0.iter().zip(actual).position(|(a, b)| a != b).unwrap();
            panic!(
                "op {op} format {format} variant {variant} byte {i}: {:02x} != {:02x}",
                self.0[i], actual[i]
            );
        }
    }
}

fn check(op: i32, format: i32, variant: usize) {
    const DIMENSIONS: [u32; 8] = [1, 2, 3, 4, 5, 7, 19, 8192];
    const MIX: [f32; 6] = [0.0, 1.0, -0.0, 0.25, -0.5, f32::NAN];
    let used = variant & 3;
    let programs = used & (variant >> 2);
    let bytes = 1024 * (1 + programs.count_ones());
    let key = (((programs as u64 & 1) * 31) << 47) | ((programs as u64 >> 1) << 52);
    let stages = Stages {
        op,
        inputs: [0; 2],
        count: if used & 2 != 0 { 2 } else { used as i32 },
        used: [used & 1 != 0, used & 2 != 0],
        formats: [format, 15 - format],
    };
    let raster = Raster {
        shader_blend: if variant & 16 != 0 { 5 } else { 0 },
        mask: (variant >> 4) as u32,
        ..Raster::default()
    };
    // SAFETY: Every field of the draw is an integer, float or raw pointer.
    let mut draw: ClientDraw = unsafe { core::mem::zeroed() };
    let fields = pattern::<720>(variant);
    // SAFETY: The checked byte range runs from blend_state through copy_rc
    // inclusive. It covers only integers, floats and padding, with no pointers.
    unsafe {
        let dst = core::ptr::from_mut(&mut draw)
            .cast::<u8>()
            .add(offset_of!(ClientDraw, blend_state));
        fields.as_ptr().copy_to_nonoverlapping(dst, fields.len());
    }
    draw.glass_ok = (variant & 16) as i32;
    draw.glass_cm_ok = (variant & 32) as i32;
    draw.vcm_ok = (variant & 64) as i32;
    draw.bvcm_ok = (variant & 128) as i32;
    draw.texfn = (variant % 9) as i32;
    draw.copy_edge = (variant % 5) as i32;
    draw.blur_taps = (variant % 75) as i32;
    if draw.blur_taps > 9 {
        draw.blur_taps += 91;
    }

    // A fourth block guards the end even when both programs are selected.
    let mut actual = Aligned([0xa5 ^ variant as u8; 4096]);
    let mut expected = Expected(actual.0);
    expected.0[..1024].fill(0);
    let payload = [0, 1].map(|slot| Aligned(pattern::<672>(variant + 41 * slot)));
    let mut next_block = 1024;
    for slot in 0..2 {
        if !stages.used[slot] {
            continue;
        }
        let texture = &mut draw.textures[slot];
        let index = (variant >> 4) + slot;
        texture.width = DIMENSIONS[index % 8];
        texture.height = DIMENSIONS[(index + 3) % 8];
        texture.normalized = (variant & (128 >> slot)) as i32;
        texture.next_mix = MIX[(variant + slot) % 6];
        texture.next_width = 32 + slot as u32;
        texture.next_height = 17 + slot as u32;
        texture.next_pitch = 0x8000_0100 + slot as u32;
        texture.next_offset = 0xffff_0010 + slot as u32;
        texture.chroma_width = texture.width.div_ceil(2);
        texture.chroma_height = texture.height.div_ceil(2);
        let matrix = pattern::<48>(variant + 23 * slot);
        for (coefficient, &word) in texture.matrix.iter_mut().zip(matrix.as_chunks::<4>().0) {
            *coefficient = f32::from_ne_bytes(word);
        }
        if programs & (1 << slot) != 0 {
            texture.parameters = payload[slot].0.as_ptr().cast();
            expected.0[next_block..next_block + 672].copy_from_slice(&payload[slot].0);
            next_block += 1024;
        }
        expected.texture(&draw, &stages, slot, &matrix);
    }
    expected.draw(op, variant, &draw, &fields);

    // SAFETY: The entire descriptor and selected payloads are initialized
    // and stable through the write. The disjoint aligned allocation reserves
    // exactly one stride per selected program after the base stride.
    unsafe {
        let input = ClientDraw::parameters(
            core::ptr::from_ref(&draw).cast(),
            &stages,
            &raster,
            PITCH,
            ALPHA_OFFSET,
            ALPHA_PITCH,
            key,
        );
        params_ffi::write(actual.0.as_mut_ptr().cast(), bytes, &input);
    }
    expected.compare(&actual.0, op, format, variant);
    if op == 14 {
        let x = variant as u32;
        expected.words(
            448,
            &[
                (x as f32).to_bits(),
                0,
                (1.0 / (3 + x) as f32).to_bits(),
                (1.0_f32 / 17.0).to_bits(),
            ],
        );
        // SAFETY: The previous write initialized the aligned first stride.
        unsafe { (*actual.0.as_mut_ptr().cast::<Params>()).crop(x, 0, 3 + x, 17) };
        expected.compare(&actual.0, op, format, variant);
    }
}

#[test]
fn parameter_blocks_and_blur_crop() {
    for op in 0..24 {
        for format in 0..16 {
            for variant in 0..256 {
                check(op, format, variant);
            }
        }
    }
}

#[test]
fn partly_written_client_and_program() {
    let mut storage = MaybeUninit::<ClientDraw>::uninit();
    let draw = storage.as_mut_ptr();
    let mut payload = [MaybeUninit::<f32>::uninit(); 168];
    payload[0].write(42.0);
    let stages = Stages {
        op: 0,
        inputs: [0; 2],
        count: 2,
        used: [false, true],
        formats: [0; 2],
    };
    let raster = Raster {
        mask: 15,
        ..Raster::default()
    };
    let pair = [0, 64];
    let mut out = Aligned([MaybeUninit::new(0xcdu8); 2048]);
    // SAFETY: Initialize only the selected scalars, one full surface
    // descriptor and the specific array elements checked below. Other
    // elements pass through the projection and copies as MaybeUninit.
    unsafe {
        (*draw).glass_ok = 0;
        (*draw).texfn = 0;
        (*draw).tf[0] = 3.5;
        (*draw).st[1][11] = -4.0;
        (*draw).blend_state[2] = 0xfe;
        (*draw).textures[1] = core::mem::zeroed();
        (*draw).textures[1].width = 7;
        (*draw).textures[1].height = 11;
        (*draw).textures[1].parameters = payload.as_ptr().cast();
        let input =
            ClientDraw::parameters(draw.cast(), &stages, &raster, pair, pair, pair, 1 << 52);
        params_ffi::write(out.0.as_mut_ptr().cast(), 2048, &input);
    }
    // SAFETY: Only inspect aligned words initialized by the draw, zeroed
    // inactive width, and the first sentinel after the 672-byte program.
    unsafe {
        let read = |offset| out.0.as_ptr().add(offset).cast::<u32>().read();
        assert_eq!(read(288), 3.5f32.to_bits());
        assert_eq!(read(428), (-4.0f32).to_bits());
        assert_eq!(read(72), 0xfe);
        assert_eq!(read(8), 0);
        assert_eq!(read(40), 7.0f32.to_bits());
        assert_eq!(read(1024), 42.0f32.to_bits());
        assert_eq!(out.0[1024 + 672].assume_init(), 0xcd);
    }
}
