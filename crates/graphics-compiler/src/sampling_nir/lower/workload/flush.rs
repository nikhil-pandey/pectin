//! Assemble deferred imageblock stores and compare complete lowering on
//! a private clone, including cleanup and partial failures.
use super::{Def, Fixture, OfflineDevice, Ptr, pectin_texture_fixture_shader};
use crate::coarsen_ffi::passes::workload::Config;
use crate::texture::format;
use core::ptr;

// SAFETY: compiler_abi.c checks the format array sizes and lends the same
// Mesa builder, shader and tagged subpass intrinsic used by the compiler.
unsafe extern "C" {
    fn pectin_fixture_clone(source: Ptr) -> Fixture;
    fn pectin_fixture_slices(formats: &mut [u32; 16]) -> &'static [u32; 17];
    fn pectin_fixture_imageblock_setup<'a>(builder: Ptr, shared: u32, physical: u32) -> Def<'a>;
    fn pectin_fixture_imageblock_store(
        builder: Ptr,
        slot: Def<'_>,
        dst: Def<'_>,
        member: Def<'_>,
        origin: Def<'_>,
        lod: Def<'_>,
        format: u32,
        coherent: bool,
    );
}

#[derive(Clone, Copy, PartialEq)]
enum Source {
    Constants,
    Offsets,
    DynamicWidth,
    DynamicHeight,
    DynamicAll,
}
use Source::*;

#[derive(Clone, Copy)]
struct Region {
    width: u32,
    height: u32,
    stride: u32,
    physical: u32,
    coherent: bool,
    source: Source,
}

struct Probe<'a> {
    region: Region,
    slice: u32,
    key: u8,
    count: u32,
    slot: u32,
    named: &'a [u32; 17],
}

impl Probe<'_> {
    fn shader(&self) -> Fixture {
        let region = self.region;
        let fixture = Fixture::new(c"imageblock", false);
        let b = fixture.alu();
        // SAFETY: Configure the new compute shader before any instructions.
        let wg = unsafe { pectin_fixture_imageblock_setup(b.nir, 4096, region.physical) };
        let x = b.channel(wg, 0);
        let y = b.channel(wg, 1);
        let dynamic = region.source == DynamicAll;
        let offsets = i32::from(region.source == Offsets);
        let w = if dynamic || region.source == DynamicWidth {
            x
        } else {
            b.imm_int(region.width as i32)
        };
        let h = if dynamic || region.source == DynamicHeight {
            y
        } else {
            b.imm_int(region.height as i32)
        };
        let dst = b.vec4(x, y, w, h);
        let origin = if dynamic {
            b.vec4(y, x, x, y)
        } else {
            b.imm_ivec4(offsets, offsets * 2, 0, 0)
        };
        let member = if dynamic { x } else { b.imm_int(offsets * 4) };
        let lod = if dynamic { y } else { b.imm_int(offsets) };
        for index in 0..self.count {
            let (slot, format) = if index == self.count / 2 {
                (self.slot, self.slice)
            } else {
                (3, self.named[9])
            };
            let slot = b.imm_int(slot as i32);
            // SAFETY: The linked store borrows five 32-bit operands in this
            // shader. The deliberately unsupported format is a real Mesa tag.
            unsafe {
                pectin_fixture_imageblock_store(
                    b.nir,
                    slot,
                    dst,
                    member,
                    origin,
                    lod,
                    format,
                    region.coherent,
                )
            };
        }
        fixture
    }

    fn compare(&self) -> usize {
        let r = self.region;
        let original = self.shader();
        // SAFETY: Clone the complete shader before either lowering pass.
        let port = unsafe { pectin_fixture_clone(original.nir) };
        let config = Config {
            key: self.key,
            physical: r.physical,
            width: r.stride,
            named: self.named,
        };
        // SAFETY: These are distinct complete compute shaders, each with
        // only the synthetic image stores and private job storage.
        let (before, after) = unsafe {
            let a = pectin_texture_fixture_shader(original.nir, ptr::null());
            let b = pectin_texture_fixture_shader(port.nir, ptr::null());
            (config.lower(a, false), config.lower(b, true))
        };
        let a = original.serialize(None);
        let b = port.serialize(None);
        if before != after || a != b {
            eprintln!(
                "imageblock flush mismatch slice={} key={} count={} slot={} size={}x{} stride={} physical={} coherent={} source={} status={}/{} errors='{}'/'{}' bytes={}/{}",
                self.slice,
                self.key,
                self.count,
                self.slot,
                r.width,
                r.height,
                r.stride,
                r.physical,
                r.coherent as u8,
                r.source as u8,
                before.ok as u8,
                after.ok as u8,
                before.error,
                after.error,
                a.len(),
                b.len()
            );
            std::process::exit(1);
        }
        a.len()
    }
}

pub(super) fn run(device: OfflineDevice) -> i32 {
    let regions = [
        (4, 4, 4, 16, true, Constants),
        (3, 3, 8, 16, true, Offsets),
        (1, 7, 0, 16, true, Constants),
        (4, 8, 4, 16, true, Offsets),
        (7, 4, 7, 16, false, Constants),
        (0, 2, 4, 1, true, Constants),
        (8, 0, 8, 16, true, Constants),
        (0, 3, 3, 8, true, DynamicWidth),
        (5, 0, 5, 8, true, DynamicHeight),
        (0, 0, 7, 8, false, DynamicAll),
        (u32::MAX, u32::MAX, 8, 16, true, Constants),
    ]
    .map(
        |(width, height, stride, physical, coherent, source)| Region {
            width,
            height,
            stride,
            physical,
            coherent,
            source,
        },
    );
    let mut slices = [0; 16];
    // SAFETY: The adapter fills all sixteen producer tags and returns the
    // immutable array of seventeen independently named Mesa formats.
    let named = unsafe { pectin_fixture_slices(&mut slices) };
    let mut cases = 0;
    let mut bytes = 0;
    let mut compare = |region, slice, key, count, slot| {
        bytes += Probe {
            region,
            slice,
            key,
            count,
            slot,
            named,
        }
        .compare();
        cases += 1;
    };
    let mut formats = 0;
    for key in 1..=u8::MAX {
        if format::from_key(key).is_none_or(|f| f.tmu_only()) {
            continue;
        }
        formats += 1;
        for slice in slices {
            for region in regions {
                compare(region, slice, key, 1, 3);
            }
        }
    }
    // Preserve earlier replacements when a batch fails midway.
    let key = format::lookup(115).unwrap().key;
    let valid = named[11];
    let invalid = named[16];
    compare(regions[0], valid, key, 0, 3);
    compare(regions[3], valid, key, 17, 3);
    compare(regions[3], invalid, key, 3, 3);
    compare(regions[3], valid, key, 3, 4);
    compare(regions[3], invalid, key, 3, 16);
    drop(device);
    println!("Imageblock flushes matched {cases} shaders over {formats} formats ({bytes} bytes)");
    i32::from(formats == 0)
}
