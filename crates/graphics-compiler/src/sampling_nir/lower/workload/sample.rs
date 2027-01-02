//! Compare raw-memory samples, gathers and LOD queries before optimization.
use super::{
    Builder, Fixture, OfflineDevice, Ptr, Shape, pectin_texture_fixture_source,
    pectin_texture_fixture_tex, shapes,
};
use crate::texture::{
    format::{
        self,
        reference::{
            Memory,
            sample::{self, Sample},
        },
    },
    tmu::{SampleInfo, SampleSources},
};
use core::cell::Cell;

// SAFETY: The Mesa adapter projects a detached texture and reads the same
// source fields as the linked production pass without retaining the builder.
unsafe extern "C" {
    pub(super) fn pectin_texture_fixture_info(tex: Ptr) -> SampleInfo;
    fn pectin_texture_fixture_sources<'a>(
        nir: Ptr,
        tex: Ptr,
        comparison: bool,
        level: bool,
        bias: bool,
    ) -> SampleSources<'a>;
}

#[derive(Clone, Copy)]
struct Probe {
    shape: Shape,
    op: u32,
    variant: u8,
}

impl Probe {
    fn build(self, actual: bool) -> (Vec<u8>, u32) {
        let Shape {
            dimension,
            axes,
            array,
        } = self.shape;
        let op = self.op;
        let i = self.variant;
        let render = i % 4 < 2;
        let shadow = i >= 16 && op != 9;
        let format = (op != 9).then(|| {
            let formats = [70, 115, 10, 53, 240, 130, 13, 80];
            let metal = if shadow {
                252
            } else {
                formats[(i % 8) as usize]
            };
            format::lookup(metal)
                .filter(|f| !f.tmu_only())
                .expect("raw-memory sample format")
        });
        let fixture = Fixture::new(c"sample", render);
        let mask = Cell::new(0);
        let mip_used = render.then_some(&mask);
        let b = Builder {
            alu: fixture.alu(),
            memory_base: 80,
            format,
            slot: 3,
            parameter_base: if render { 16 } else { 0 },
            swizzle: 0,
            mip_slot_base: 2,
            render,
            mip_used,
        };
        let coords = axes + u32::from(array && op != 9);
        let component = u32::from(i % 4);
        // SAFETY: The descriptor stays detached. Only emitted instructions
        // enter the validated and serialized shader. The most populated
        // variant uses six sources including the two explicit gradients.
        let tex = unsafe {
            pectin_texture_fixture_tex(
                b.nir, op, dimension, array, shadow, 0, 0, 0, coords, component, 6,
            )
        };
        let mut count = 0;
        let mut source = |tag, width| {
            let def = b.undef(width);
            assert!(count < 6);
            count += 1;
            // SAFETY: The descriptor has an unused source slot and this
            // definition belongs to its shader. Tags match the Mesa checks.
            unsafe { pectin_texture_fixture_source(tex, tag, def) };
            def
        };
        let coord = source(0, coords);
        let comparison = shadow.then(|| source(2, 1));
        let level = (op == 2).then(|| source(5, 1));
        let bias = (op == 1).then(|| source(4, 1));
        if op == 3 {
            source(11, axes);
            source(12, axes);
        }
        let offset = (op != 9 && dimension != 3 && !i.is_multiple_of(2)).then(|| source(3, axes));
        let minimum = (!matches!(op, 9 | 10) && i % 5 == 1).then(|| source(6, 1));
        let key = sample::key(i);
        let result = if actual {
            // SAFETY: The detached descriptor and every source are live
            // while the production decoder selects and reads the operands.
            let info = unsafe { pectin_texture_fixture_info(tex) };
            info.lower(b, key, coord, |comparison, level, bias| {
                // SAFETY: The shader and instruction are unchanged above.
                unsafe { pectin_texture_fixture_sources(b.nir, tex, comparison, level, bias) }
            })
        } else {
            Sample {
                memory: Memory {
                    b,
                    mip_base: 2,
                    mip_used,
                },
                key,
                op,
                dimension,
                array_channel: array.then_some(coords - 1),
                component,
                coord,
                comparison,
                level,
                bias,
                minimum,
                offset,
            }
            .emit()
        };
        b.mov(result);
        (fixture.serialize(Some(c"raw texture sample")), mask.get())
    }

    fn compare(self) -> usize {
        let (old, old_mask) = self.build(false);
        let (new, new_mask) = self.build(true);
        if old_mask != new_mask || old != new {
            eprintln!(
                "sampling mismatch dim={} array={} op={} variant={} bytes={}/{} mips={old_mask:x}/{new_mask:x}",
                self.shape.dimension,
                self.shape.array as u8,
                self.op,
                self.variant,
                old.len(),
                new.len()
            );
            std::process::exit(1);
        }
        old.len()
    }
}

pub(super) fn run(device: OfflineDevice) -> i32 {
    let mut count = 0;
    let mut bytes = 0;
    for shape in shapes(3) {
        for op in [0, 1, 2, 3, 10, 9] {
            if op == 10 && !matches!(shape.dimension, 1 | 3) {
                continue;
            }
            for variant in 0..24 {
                bytes += Probe { shape, op, variant }.compare();
                count += 1;
            }
        }
    }
    drop(device);
    println!("sampling NIR matched {count} shaders ({bytes} bytes)");
    0
}
