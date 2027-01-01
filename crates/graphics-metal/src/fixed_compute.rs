//! Built-in fill and SAXPY dispatch from graphics/metal/renderer/compute.h at ae766158.
//! Copyright (c) 2026 cam396. The fixed pipeline retains Cam396's Project Malum
//! credit. See third_party/licenses/cam396.txt.
#![forbid(unsafe_code)]

use crate::fixed_draw::Stream;

#[repr(C)]
pub(crate) struct Dispatch {
    pub base: u32,
    pub groups: u32,
    pub offset: u16,
    pub threads: u8,
    pub single_segment: u8,
    pub saxpy: bool,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Compute {
    pub cfg: [u32; 8],
    pub inputs: u32,
}

impl Dispatch {
    pub fn plan(self, mut stream: Stream, write: impl FnOnce(&mut Stream) -> u32) -> Compute {
        let mut address = self.base.wrapping_add(u32::from(self.offset));
        if self.groups == 0 || address == 0 {
            return Compute::default();
        }
        // The dispatch completes synchronously. Borrow the unused tail or
        // start at zero without changing the render pass's allocation cursor.
        if u64::from(stream.used) + 256 > stream.size {
            stream.used = 0;
        }
        let uniforms = write(&mut stream);
        if uniforms == 0 {
            return Compute::default();
        }

        // The native header verifies these V3D 7.1 fields against Mesa.
        // One 64-lane workgroup per supergroup, four SIMD16 batches.
        const ONE: u32 = 1 << 16;
        const BATCHES: u32 = 4;
        const SCHEDULE: u32 = (1 << 26) | (15 << 20) | ((BATCHES - 1) << 12) | (1 << 8) | 64;
        if self.threads == 4 {
            address |= 1;
        }
        if self.single_segment != 0 {
            address |= 2;
        }
        Compute {
            cfg: [
                self.groups.wrapping_mul(ONE),
                ONE,
                ONE,
                SCHEDULE,
                self.groups.wrapping_mul(BATCHES),
                address,
                uniforms,
                0,
            ],
            inputs: if self.saxpy { 3 } else { 1 },
        }
    }
}
