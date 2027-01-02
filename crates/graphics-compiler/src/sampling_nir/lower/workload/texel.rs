//! Compare linked fetches, stores and queries and the direct imageblock store.
use super::super::{Lower, Ops, visit};
use super::{
    Alu, Builder, Def, Fixture, OfflineDevice, Ptr, Shape, pectin_texture_fixture_source,
    pectin_texture_fixture_tex, shapes,
};
use crate::{
    nir_ffi::Pass,
    texture::format::{
        self, Format,
        reference::{Memory, texel_type},
    },
};
use core::{cell::Cell, ffi::CStr, mem::MaybeUninit, ptr};

// SAFETY: The native fixture retains all builder, shader and cursor storage.
// Its instruction handles are valid until removal or shader destruction.
unsafe extern "C" {
    pub(super) fn pectin_texture_fixture_insert(nir: Ptr, tex: Ptr, count: u32) -> Ptr;
    fn pectin_texture_fixture_store(
        nir: Ptr,
        dim: u32,
        array: bool,
        ty: u32,
        index: Def<'_>,
        coord: Def<'_>,
        sample: Def<'_>,
        value: Def<'_>,
        lod: Def<'_>,
    ) -> Ptr;
    pub(super) fn pectin_texture_fixture_begin(nir: Ptr, pass: &mut MaybeUninit<Pass<'_>>);
    pub(super) fn pectin_texture_fixture_before(nir: Ptr, instr: Ptr);
    fn pectin_texture_fixture_replace(instr: Ptr, result: Option<Def<'_>>);
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Operation {
    ReadTexel,
    ReadSample,
    WriteTexel,
    WriteAt,
    Size,
    Levels,
}
use Operation::*;

#[derive(Clone, Copy)]
struct Probe {
    op: Operation,
    shape: Shape,
    format: Option<&'static Format>,
    variant: usize,
}

struct Inputs<'a> {
    instr: Ptr,
    coord: Option<Def<'a>>,
    value: Option<Def<'a>>,
    lod: Option<Def<'a>>,
}

const SLOT: u32 = 3;

impl Probe {
    fn insert<'a>(self, b: Alu<'a>, lod: Def<'a>) -> Inputs<'a> {
        let Shape {
            dimension,
            axes,
            array,
        } = self.shape;
        let ty = texel_type(self.format);
        if self.op == WriteTexel {
            let coord = b.undef(4);
            let value = b.undef(4);
            let index = b.imm_int(SLOT as i32);
            let sample = b.imm_int(0);
            // SAFETY: All five 32-bit operands belong to this shader. The
            // native helper selects Mesa's matching four-channel format.
            let instr = unsafe {
                pectin_texture_fixture_store(
                    b.nir, dimension, array, ty, index, coord, sample, value, lod,
                )
            };
            return Inputs {
                instr,
                coord: Some(coord),
                value: Some(value),
                lod: Some(lod),
            };
        }
        let components = axes + u32::from(array);
        let (op, result) = match self.op {
            ReadTexel => (4, 4),
            ReadSample => (5, 4),
            Size => (8, components),
            Levels => (11, 1),
            _ => unreachable!(),
        };
        let read = matches!(self.op, ReadTexel | ReadSample);
        let ms = self.op == ReadSample;
        let lod = (self.op != Levels && self.variant != 5).then_some(lod);
        let capacity = u32::from(read) + u32::from(lod.is_some());
        // SAFETY: The dimension, opcode and operand tags are checked in
        // mfcs_sample.h and compiler_abi.c. Fill exactly capacity sources
        // from this shader before linking the instruction and its use.
        unsafe {
            let tex = pectin_texture_fixture_tex(
                b.nir,
                op,
                if ms { 8 } else { dimension },
                array,
                false,
                SLOT,
                SLOT,
                if read { ty } else { 34 },
                if read { components } else { 0 },
                0,
                capacity,
            );
            let coord = read.then(|| b.undef(components));
            if let Some(coord) = coord {
                pectin_texture_fixture_source(tex, 0, coord);
            }
            if let Some(lod) = lod {
                pectin_texture_fixture_source(tex, if ms { 9 } else { 5 }, lod);
            }
            let instr = pectin_texture_fixture_insert(b.nir, tex, result);
            Inputs {
                instr,
                coord,
                value: None,
                lod,
            }
        }
    }

    fn reference<'a>(self, memory: Memory<'a>, inputs: &Inputs<'a>) -> Option<Def<'a>> {
        let Shape {
            dimension, array, ..
        } = self.shape;
        match self.op {
            Size => Some(memory.size(dimension, array, inputs.lod)),
            Levels => Some(memory.levels()),
            ReadTexel | ReadSample => Some(memory.read(
                dimension,
                array,
                inputs.coord.unwrap(),
                inputs.lod,
                self.op == ReadSample,
            )),
            WriteTexel => {
                let format = memory.b.format();
                assert_eq!(
                    crate::texture::format::reference::integer(format),
                    matches!(texel_type(self.format), 34 | 36)
                );
                memory.write(
                    dimension,
                    array,
                    inputs.coord.unwrap(),
                    inputs.lod.unwrap(),
                    inputs.value.unwrap(),
                );
                None
            }
            WriteAt => unreachable!(),
        }
    }

    fn build(self, actual: bool) -> (Vec<u8>, u32) {
        let render = self.variant >= 2 && !matches!(self.op, WriteTexel | WriteAt);
        let fixture = Fixture::new(c"texel", render);
        let mut keys = [0; 16];
        let mut swizzles = [0; 16];
        keys[SLOT as usize] = self.format.map_or(0, |f| f.key);
        swizzles[SLOT as usize] = [0, 0x05020304, 0x03030001, 0x01020100][self.variant % 4];
        let mut error = [0; 256];
        let mask = Cell::new(0);
        let mip_used = (render && self.variant != 4).then_some(&mask);
        let parameter_base = if render { 16 } else { 0 };
        let ctx = Lower {
            formats: Some(&keys),
            swizzles: Some(&swizzles),
            samplers: None,
            render,
            unbound_zero: false,
            units: ptr::null_mut(),
            fetches: None,
            count: None,
            wide: None,
            forbidden: 0,
            capacity: 0,
            memory_base: 80,
            parameter_base,
            mip_used,
            mip_base: 16,
            image: [0; 2],
            local: [0; 3],
            flush: Cell::new(false),
            error: error.as_mut_ptr(),
            size: error.len(),
            failed: Cell::new(false),
        };
        let b = Builder {
            alu: fixture.alu(),
            memory_base: 80,
            format: self.format,
            slot: SLOT,
            parameter_base,
            swizzle: swizzles[SLOT as usize],
            mip_slot_base: 16,
            render,
            mip_used,
        };
        let lod = match self.variant {
            0 => b.imm_int(0),
            2 => b.imm_int(3),
            _ => b.undef(1),
        };
        if self.op == WriteAt {
            // The imageblock flush already has the SSBO index and byte address.
            let index = b.imm_int(32 + SLOT as i32);
            let address = b.undef(1);
            let value = b.undef(4);
            if actual {
                b.write_at(index, address, value);
            } else {
                Memory {
                    b,
                    mip_base: 16,
                    mip_used,
                }
                .write_at(index, address, value);
            }
        } else {
            let inputs = self.insert(b.alu, lod);
            let mut pass = MaybeUninit::uninit();
            // SAFETY: The pass borrows the fixture's private stationary cursor
            // and texture operations. Visit only linked instructions. The
            // reference replaces exactly the one we just inserted.
            let changed = unsafe {
                pectin_texture_fixture_begin(b.nir, &mut pass);
                let pass = pass.assume_init();
                let alu = pass.alu;
                let ops = &*pass.context.cast::<Ops>();
                pass.run(|instr| {
                    if actual {
                        return visit(&ctx, alu, instr, ops);
                    }
                    if instr != inputs.instr {
                        return false;
                    }
                    pectin_texture_fixture_before(alu.nir, instr);
                    let memory = Memory {
                        b: Builder { alu, ..b },
                        mip_base: 16,
                        mip_used,
                    };
                    let result = self.reference(memory, &inputs);
                    pectin_texture_fixture_replace(instr, result);
                    true
                })
            };
            if !changed || ctx.failed.get() {
                let error = CStr::from_bytes_until_nul(&error)
                    .unwrap()
                    .to_string_lossy();
                eprintln!(
                    "texel lowering failed op={} variant={} {error}",
                    self.op as u32, self.variant
                );
                std::process::exit(1);
            }
        }
        (
            fixture.serialize(Some(c"memory texture lowering")),
            mask.get(),
        )
    }

    fn compare(self) -> usize {
        let (old, old_mask) = self.build(false);
        let (new, new_mask) = self.build(true);
        if old_mask != new_mask || old != new {
            eprintln!(
                "texel mismatch op={} format={} dim={} array={} variant={} bytes={}/{} mips={old_mask:x}/{new_mask:x}",
                self.op as u32,
                self.format.map_or(0, |f| f.metal),
                self.shape.dimension,
                self.shape.array as u8,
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
    let shapes = shapes(2);
    let flat = shapes[2];
    let mut cases = 0;
    let mut bytes = 0;
    let mut compare = |op, shape, format, variant| {
        bytes += Probe {
            op,
            shape,
            format,
            variant,
        }
        .compare();
        cases += 1;
    };
    for variant in 0..6 {
        compare(Levels, flat, None, variant);
        for shape in shapes {
            compare(Size, shape, None, variant);
        }
    }
    let mut formats = 0;
    for key in 1..=u8::MAX {
        let Some(format) = format::from_key(key).filter(|f| !f.tmu_only()) else {
            continue;
        };
        formats += 1;
        compare(WriteAt, flat, Some(format), 0);
        for variant in 0..6 {
            compare(ReadSample, flat, Some(format), variant);
            for shape in shapes {
                // AIR represents a cube face fetch as a 2D array fetch.
                if shape.dimension != 3 {
                    compare(ReadTexel, shape, Some(format), variant);
                }
                if variant < 4 {
                    compare(WriteTexel, shape, Some(format), variant);
                }
            }
        }
    }
    drop(device);
    println!("texel NIR matched {cases} shaders over {formats} formats ({bytes} bytes)");
    i32::from(formats == 0)
}
