//! Freestanding packet fields and Apple GPU image fingerprints from
//! tests/graphics/test_{packets,bc67,pvrtc}.c at b555f487.
use super::{c_void, null_mut, offset_of, report};

#[derive(Clone, Copy)]
#[repr(C)]
struct Viewport {
    opcode: u32,
    coarse_y: i32,
    fine_y: f32,
    coarse_x: i32,
    fine_x: f32,
}

#[derive(Default)]
#[repr(C)]
struct Sampler {
    border_color_word_3: u32,
    border_color_word_2: u32,
    border_color_word_1: u32,
    border_color_word_0: u32,
    maximum_anisotropy: u32,
    border_color_mode: u32,
    wrap_i_border: bool,
    wrap_r: u32,
    wrap_t: u32,
    wrap_s: u32,
    fixed_bias: f32,
    max_level_of_detail: f32,
    min_level_of_detail: f32,
    srgb_disable: bool,
    depth_compare_function: u32,
    anisotropy_enable: bool,
    mip_filter_nearest: bool,
    min_filter_nearest: bool,
    mag_filter_nearest: bool,
}

// The shader decoder owns everything before kind, including unused endpoints.
#[repr(C)]
struct Block {
    state: [u32; 32],
    kind: u32,
}

#[derive(Clone, Copy)]
#[repr(C)]
struct Image {
    columns: u32,
    rows: u32,
    pitch: u32,
    wide: u32,
}

const _: () = {
    assert!(size_of::<Viewport>() == 20 && align_of::<Viewport>() == 4);
    assert!(offset_of!(Viewport, coarse_y) == 4 && offset_of!(Viewport, fine_y) == 8);
    assert!(offset_of!(Viewport, coarse_x) == 12 && offset_of!(Viewport, fine_x) == 16);
    assert!(size_of::<Sampler>() == 64 && align_of::<Sampler>() == 4);
    assert!(offset_of!(Sampler, fixed_bias) == 40);
    assert!(offset_of!(Sampler, max_level_of_detail) == 44);
    assert!(offset_of!(Sampler, min_level_of_detail) == 48);
    assert!(size_of::<Block>() == 132 && align_of::<Block>() == 4);
    assert!(offset_of!(Block, kind) == 128);
    assert!(size_of::<Image>() == 16 && align_of::<Image>() == 4);
    assert!(offset_of!(Image, rows) == 4 && offset_of!(Image, pitch) == 8);
    assert!(offset_of!(Image, wide) == 12);
};

// SAFETY: fixed.c binds immutable pointers to the actual inline packers and
// Metal-compatible CPU decoders. Both sides check sizes and field positions.
unsafe extern "C" {
    safe static pectin_test_viewport_header: Viewport;
    safe static pectin_test_viewport_pack:
        unsafe extern "C" fn(*mut c_void, &mut [u8; 9], &Viewport);
    safe static pectin_test_sampler_pack:
        unsafe extern "C" fn(*mut c_void, &mut [u8; 24], &Sampler);
    safe static pectin_test_fui: extern "C" fn(f32) -> u32;
    safe static pectin_test_ufixed: unsafe extern "C" fn(f32, u32, u32, u32) -> u64;
    safe static pectin_test_uint: unsafe extern "C" fn(u64, u32, u32) -> u64;
    safe static pectin_test_sint: unsafe extern "C" fn(i64, u32, u32) -> u64;
    safe static pectin_test_bc6_open: unsafe extern "C" fn(&[u32; 4], u32, &mut Block);
    safe static pectin_test_bc7_open: unsafe extern "C" fn(&[u32; 4], &mut Block);
    safe static pectin_test_bc_texel:
        unsafe extern "C" fn(&[u32; 4], &Block, u32, u32, &mut [u32; 2]);
    safe static pectin_test_pvrtc_texel: unsafe extern "C" fn(&[u32; 512], Image, u32, u32) -> u32;
}

fn packets() {
    assert_eq!(pectin_test_fui(-0.0), 0x8000_0000);
    // SAFETY: The 12-bit field uses eight fractional bits and a finite input.
    assert_eq!(unsafe { pectin_test_ufixed(-0.5, 0, 11, 8) }, 0);
    for first in 0..64 {
        let mut expected = 0_u64;
        for last in first..64 {
            expected |= 1_u64 << last;
            // SAFETY: Both inclusive endpoints lie in 0..64 in increasing order.
            unsafe {
                assert_eq!(pectin_test_uint(u64::MAX, first, last), expected);
                assert_eq!(pectin_test_sint(-1, first, last), expected);
            }
        }
    }

    let offset = Viewport {
        coarse_x: -1,
        fine_x: 1.5,
        coarse_y: 2,
        fine_y: 1.0 / 512.0,
        ..pectin_test_viewport_header
    };
    let mut bytes = [0; 9];
    // SAFETY: No relocation context is needed. The packet occupies nine bytes.
    unsafe { pectin_test_viewport_pack(null_mut(), &mut bytes, &offset) };
    assert_eq!(bytes, [108, 0x80, 1, 0xc0, 0xff, 1, 0, 0x80, 0]);

    let sampler = Sampler {
        min_level_of_detail: 1.25,
        max_level_of_detail: 2.5,
        fixed_bias: -1.0 / 512.0,
        border_color_word_3: 0xffaa_bbcc,
        ..Sampler::default()
    };
    let mut bytes = [0; 24];
    // SAFETY: The complete sampler record has no relocations and fits the array.
    unsafe { pectin_test_sampler_pack(null_mut(), &mut bytes, &sampler) };
    let mut expected = [0; 24];
    expected[..6].copy_from_slice(&[0, 0x40, 1, 0x28, 0xff, 0xff]);
    expected[20..].copy_from_slice(&[0xcc, 0xbb, 0xaa, 0xff]);
    assert_eq!(bytes, expected);
    report(c"PASS Metal packet fields, viewport and sampler bytes");
}

fn words(seed: &mut u32, output: &mut [u32]) {
    for word in output {
        *seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        *word = *seed ^ (*seed >> 15);
    }
}

fn blocks() {
    for (format, name, expected) in [
        (0, "BC7", 0x82a1_c1bd),
        (1, "BC6H unsigned", 0xd854_ebc3),
        (2, "BC6H signed", 0xe661_4f81),
    ] {
        let mut seed = 7 + format;
        let mut hash = 2_166_136_261_u32;
        for _ in 0..4096 {
            let mut input = [0; 4];
            words(&mut seed, &mut input);
            let mut block = Block {
                state: [0; 32],
                kind: 0,
            };
            // SAFETY: Four words hold a complete compressed block. BC6H gets
            // a signedness flag of zero or one. Both decoders set kind.
            unsafe {
                if format == 0 {
                    pectin_test_bc7_open(&input, &mut block);
                } else {
                    pectin_test_bc6_open(&input, format - 1, &mut block);
                }
            }
            if block.kind == 3 {
                continue;
            }
            for texel in 0..16 {
                let mut value = [0; 2];
                // SAFETY: A non-reserved block, its original input and an
                // in-range texel produce at most two words. BC7 writes one.
                unsafe { pectin_test_bc_texel(&input, &block, texel, format, &mut value) };
                for word in value {
                    hash = (hash ^ word).wrapping_mul(16_777_619);
                }
            }
        }
        assert_eq!(hash, expected, "{name} {hash:#010x}");
    }
    report(c"PASS BC6H and BC7 blocks decode as on Apple's GPU");
}

fn pvrtc() {
    for (wide, width, expected) in [(0, 4, 0x03c9_3f3b), (1, 8, 0x8d90_6d45)] {
        let mut seed = 7 + wide;
        let mut hash = 2_166_136_261_u32;
        let mut input = [0; 512];
        for side in [1_u32, 2, 4, 8, 16, 32, 64] {
            words(&mut seed, &mut input);
            let columns = side.div_ceil(width);
            let image = Image {
                columns,
                rows: side.div_ceil(4),
                pitch: columns * 2,
                wide,
            };
            for y in 0..side {
                for x in 0..side {
                    // SAFETY: The square power-of-two image needs at most
                    // 16 by 16 two-word blocks. Both coordinates lie inside it.
                    let value = unsafe { pectin_test_pvrtc_texel(&input, image, x, y) };
                    hash = (hash ^ value).wrapping_mul(16_777_619);
                }
            }
        }
        assert_eq!(hash, expected, "PVRTC {} bits {hash:#010x}", 4 >> wide);
    }
    report(c"PASS PVRTC images decode as on Apple's GPU");
}

pub(super) fn run() {
    packets();
    blocks();
    pvrtc();
}
