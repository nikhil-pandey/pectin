//! Compare raw-memory samples, gathers and LOD queries before optimization.
use super::{Builder, Fixture, OfflineDevice, Shape, Texture, shapes};
use crate::texture::format::{
    self,
    reference::{
        Memory,
        sample::{self, Sample},
    },
};
use core::cell::Cell;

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
        // Only emitted instructions enter the serialized shader. The
        // fullest descriptor uses all six slots, including both gradients.
        let mut tex = Texture {
            opcode: op,
            dimension,
            array,
            shadow,
            slot: 0,
            sampler: 0,
            result: 0,
            coordinates: coords,
            component,
        }
        .create(b.alu, 6);
        let mut source = |tag, width| {
            let def = b.undef(width);
            tex.source(tag, def);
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
            unsafe { b.sample(tex.raw(), key, coord) }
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
