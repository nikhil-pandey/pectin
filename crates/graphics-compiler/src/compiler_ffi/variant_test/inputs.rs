//! Workgroup, placement, shared-memory and texture inputs for variant comparison.
use super::{Counts, Ptr, VariantKey, format};
use crate::sampling_nir::Def;
use crate::sampling_nir::fixture::workgroup::{Scenario, pectin_fixture_load_ubo};
use crate::sampling_nir::fixture::{
    Fixture, pectin_fixture_imageblock_store, pectin_fixture_local_index,
    pectin_texture_fixture_source, pectin_texture_fixture_tex,
};

// SAFETY: These are inline Mesa operations from compiler_abi.c. The
// adapter checks operand tags and parameter layout against the headers.
unsafe extern "C" {
    fn pectin_variant_store(b: Ptr, value: Def<'_>, index: Def<'_>, address: Def<'_>, mask: u32);
    fn pectin_variant_read<'a>(
        b: Ptr,
        count: u32,
        bits: u32,
        address: Def<'a>,
        base: u32,
        alignment: u32,
        offset: u32,
    ) -> Def<'a>;
    fn pectin_variant_write(
        b: Ptr,
        value: Def<'_>,
        address: Def<'_>,
        base: u32,
        alignment: u32,
        offset: u32,
        mask: u32,
    );
    fn pectin_variant_coord<'a>(b: Ptr, x: i32, y: i32) -> Def<'a>;
    fn pectin_variant_insert<'a>(b: Ptr, tex: Ptr, count: u32) -> Def<'a>;
}

const LOCAL: [u32; 3] = [64, 1, 1];

fn shader() -> Fixture {
    Fixture::compute(c"tg", 1024, LOCAL[0])
}

impl Counts {
    pub(super) fn groups(&mut self) {
        let groups = [
            [1, 1, 1],
            [8, 4, 1],
            [8, 8, 4],
            [11, 3, 5],
            [17, 8, 4],
            [32, 16, 1],
            [32, 32, 1],
            [1025, 1, 1],
        ];
        for (i, local) in groups.into_iter().enumerate() {
            for scenario in Scenario::ALL {
                for flags in 0..8 {
                    let mut key = VariantKey::fixture(local);
                    key.coarsened = u8::from(i >= 4);
                    key.bounded = (flags & 1) as u8;
                    if flags & 2 != 0 {
                        key.whole[0] += 1;
                        key.whole[1] *= 2;
                    }
                    if flags & 4 != 0 {
                        key.width = 16;
                        key.height = 8;
                        key.formats[0] = format::lookup(70).unwrap().key;
                    }
                    let fixture = scenario.shader(flags);
                    self.check(
                        fixture.shader(None),
                        &mut key,
                        scenario as u32,
                        flags & 4 != 0,
                    );
                }
            }
        }
    }

    pub(super) fn placement(&mut self) {
        for width in [1, 2, 3, 4, 5, 8, 16] {
            for offset in -68..136 {
                let fixture = shader();
                let b = fixture.alu();
                // SAFETY: The offset intentionally straddles parameter
                // boundaries. Keep the load live with a matching SSBO store.
                unsafe {
                    let v = pectin_fixture_load_ubo(
                        b.nir,
                        width,
                        b.imm_int(31),
                        b.imm_int(4384 + offset),
                        1,
                    );
                    pectin_variant_store(b.nir, v, b.imm_int(1), b.imm_int(0), (1 << width) - 1);
                }
                let template = fixture.shader(Some(c"before placement"));
                self.check(template, &mut VariantKey::fixture(LOCAL), width, true);
                self.offsets += 1;
            }
        }
    }

    pub(super) fn packing(&mut self) {
        for count in 1..=4 {
            for bits in [16, 32] {
                for alignment in [2, 4, 8, 16] {
                    for offset in (0..alignment).step_by(2) {
                        for base in [0, 2] {
                            for mask in 1..(1 << count) {
                                let fixture = shader();
                                let b = fixture.nir;
                                // SAFETY: All operands are in the same shader.
                                // The offset is less than its power-of-two
                                // alignment and mask selects live components.
                                unsafe {
                                    let p = pectin_fixture_local_index(b);
                                    let v = pectin_variant_read(
                                        b, count, bits, p, base, alignment, offset,
                                    );
                                    pectin_variant_write(b, v, p, base, alignment, offset, mask);
                                }
                                let template = fixture.shader(Some(c"before packing"));
                                self.check(template, &mut VariantKey::fixture(LOCAL), count, false);
                                self.packed += 1;
                            }
                        }
                    }
                }
            }
        }
    }

    pub(super) fn textures(&mut self) {
        let before = self.shaders;
        let mut key = VariantKey::fixture(LOCAL);
        key.formats[3] = format::lookup(70).unwrap().key;
        for raster in 0..2 {
            let fixture = shader();
            let b = fixture.alu();
            // SAFETY: This 2D float32 texel fetch has two source slots
            // for integer coordinates and LOD. Save all four components.
            unsafe {
                let tex = pectin_texture_fixture_tex(b.nir, 4, 1, false, false, 3, 3, 160, 2, 0, 2);
                pectin_texture_fixture_source(tex, 0, pectin_variant_coord(b.nir, 0, 0));
                pectin_texture_fixture_source(tex, 5, b.imm_int(0));
                let value = pectin_variant_insert(b.nir, tex, 4);
                pectin_variant_write(b.nir, value, b.imm_int(0), 0, 16, 0, 15);
            }
            key.raster_reads = raster << 3;
            self.check(fixture.shader(None), &mut key, raster, false);
        }
        let fixture = shader();
        let b = fixture.alu();
        key.raster_reads = 0;
        key.width = 8;
        key.height = 8;
        let zero = b.imm_int(0);
        // SAFETY: Supply the original coherent R16G16_FLOAT subpass store.
        // This imageblock format is intentionally supported.
        unsafe {
            pectin_fixture_imageblock_store(
                b.nir,
                b.imm_int(3),
                b.imm_ivec4(0, 0, 8, 8),
                zero,
                b.imm_ivec4(0, 0, 0, 0),
                zero,
                54,
                true,
            );
        }
        self.check(
            fixture.shader(None),
            &mut key,
            Scenario::Imageblock as u32,
            false,
        );
        assert_eq!(self.shaders, before + 3);
    }
}
