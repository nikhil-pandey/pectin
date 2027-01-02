//! Synthetic, pre-optimization memory texture shaders on one offline device.
//! Mesa owns the shader, its linked instructions and the pass cursor.
use super::{Alu, Builder, Def, Ptr};
use core::ffi::{CStr, c_char, c_void};
use pectin_graphics_v3d::compiler::OfflineDevice;

mod flush;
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

// Receive the two pointers of pectin_nir_alu without manufacturing an
// unbounded shader lifetime. Borrow the table only through Fixture::alu.
#[repr(C)]
struct Fixture {
    nir: Ptr,
    ops: *const c_void,
}

// SAFETY: compiler_abi.c supplies the private builder with the exact layout
// checked in mfcs_sample.h. The serializer in mfv3d_shader_abi.c returns a
// malloc buffer or null on failure.
unsafe extern "C" {
    fn pectin_fixture_device() -> Ptr;
    fn pectin_texture_fixture_create(name: *const c_char, fragment: bool) -> Fixture;
    fn pectin_texture_fixture_shader(nir: Ptr, label: *const c_char) -> Ptr;
    fn pectin_texture_fixture_destroy(nir: Ptr);
    fn pectin_texture_fixture_undef<'a>(nir: Ptr, count: u32) -> Def<'a>;
    fn pectin_texture_fixture_tex(
        nir: Ptr,
        opcode: u32,
        dimension: u32,
        array: bool,
        shadow: bool,
        slot: u32,
        sampler: u32,
        ty: u32,
        coords: u32,
        component: u32,
        capacity: u32,
    ) -> Ptr;
    fn pectin_texture_fixture_source(tex: Ptr, source: u32, value: Def<'_>);
    fn pectin_nir_serialize(shader: Ptr, size: &mut usize) -> Ptr;
    fn free(allocation: Ptr);
}

impl Fixture {
    fn new(name: &CStr, fragment: bool) -> Self {
        // SAFETY: The process owns the active offline device. Mesa copies
        // the shader name and allocates the stationary builder and cursor.
        unsafe { pectin_texture_fixture_create(name.as_ptr(), fragment) }
    }

    fn alu(&self) -> Alu<'_> {
        Alu {
            nir: self.nir,
            // SAFETY: The native ALU table is immutable for the shader's lifetime.
            ops: unsafe { &*self.ops.cast() },
        }
    }

    fn serialize(self, label: Option<&CStr>) -> Vec<u8> {
        let mut len = 0;
        // SAFETY: No pass is active. The shader is live until drop and the
        // diagnostic label remains valid through validation.
        let bytes = unsafe {
            let shader = pectin_texture_fixture_shader(
                self.nir,
                label.map_or(core::ptr::null(), CStr::as_ptr),
            );
            pectin_nir_serialize(shader, &mut len)
        };
        assert!(!bytes.is_null() && len != 0 && len <= isize::MAX as usize);
        // SAFETY: Copy the initialized blob before releasing its allocation.
        unsafe {
            let data = core::slice::from_raw_parts(bytes.cast(), len).to_vec();
            free(bytes);
            data
        }
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        // SAFETY: The fixture owns this builder and its shader exclusively.
        unsafe { pectin_texture_fixture_destroy(self.nir) }
    }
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
        b"sampling_nir" => sample::run(device),
        b"texel_nir" => texel::run(device),
        b"tmu_nir" => tmu::run(device),
        _ => 1,
    }
}
