//! Synthetic, pre-optimization memory texture shaders on one offline device.
//! Mesa owns the shader, its linked instructions and the pass cursor.
use super::{Alu, Builder, Def, Ptr};
use crate::sampling_nir::fixture::{
    Fixture, pectin_fixture_device, pectin_texture_fixture_shader, pectin_texture_fixture_source,
    pectin_texture_fixture_tex,
};
use core::ffi::{CStr, c_char};
use pectin_graphics_v3d::compiler::OfflineDevice;

mod flush;
mod hoist;
mod sample;
mod texel;
mod tmu;

#[derive(Clone, Copy)]
struct Shape {
    dimension: u32,
    axes: u32,
    array: bool,
}

fn shapes(cube_axes: u32) -> [Shape; 7] {
    [
        (0, 1, false),
        (0, 1, true),
        (1, 2, false),
        (1, 2, true),
        (2, 3, false),
        (3, cube_axes, false),
        (3, cube_axes, true),
    ]
    .map(|(dimension, axes, array)| Shape {
        dimension,
        axes,
        array,
    })
}

// SAFETY: The builder lends a live shader for the typed undef instruction.
unsafe extern "C" {
    fn pectin_texture_fixture_undef<'a>(nir: Ptr, count: u32) -> Def<'a>;
}

impl<'a> Alu<'a> {
    fn undef(self, count: u32) -> Def<'a> {
        // The five-lane TMU probe checks the compiler rejection.
        assert!((1..=5).contains(&count));
        // SAFETY: Emit a 32-bit scalar or vector into this live shader.
        unsafe { pectin_texture_fixture_undef(self.nir, count) }
    }
}

impl<'a> Builder<'a> {
    pub(crate) fn reference_load(self, address: Def<'a>, words: u32) -> Def<'a> {
        assert!(matches!(words, 1 | 2 | 4));
        let (load, base) = if self.render {
            (self.ops.load_ubo, self.memory_base)
        } else {
            (self.ops.load_ssbo, 32)
        };
        let index = self.imm_int((base + self.slot) as i32);
        // SAFETY: Both operands belong to this shader. Use the original
        // tex_mem_load alignment for each supported word count.
        unsafe { load(self.nir, words, index, address, words * 4) }.expect("memory texture load")
    }
}

// SAFETY: Sole process entry point in the offline texture workload.
#[unsafe(export_name = "main")]
unsafe extern "C" fn run(argc: i32, argv: *const *const c_char) -> i32 {
    if argc < 1 {
        return 1;
    }
    // SAFETY: The process lends a terminated executable name for argv[0].
    let path = unsafe { CStr::from_ptr(*argv) }.to_bytes();
    let name = path.rsplit(|&c| c == b'/').next().unwrap();
    // SAFETY: This standalone process exclusively owns the global device.
    let Some(device) = (unsafe { OfflineDevice::open(pectin_fixture_device()) }) else {
        return 1;
    };
    match name {
        b"imageblock_flush_nir" => flush::run(device),
        b"imageblock_hoist_nir" => hoist::run(device),
        b"sampling_nir" => sample::run(device),
        b"texel_nir" => texel::run(device),
        b"tmu_nir" => tmu::run(device),
        _ => 1,
    }
}
