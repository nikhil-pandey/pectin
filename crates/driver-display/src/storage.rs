// SPDX-License-Identifier: MIT
//! Contiguous scanout storage from drivers/display/scanout_storage.hpp at e5c011b2.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

const MAX_BYTES: usize = 36 * 1024 * 1024;
const PAGE_MASK: usize = 16384 - 1;
const IN_OUT: u32 = 3;
const CONTIGUOUS: u32 = 0x10;
const WRITE_COMBINE: u32 = 0x400;

pub trait Buffers {
    type Descriptor: Copy;

    fn allocate(
        &mut self,
        flags: u32,
        capacity: usize,
        alignment: usize,
    ) -> Option<Self::Descriptor>;
    fn prepare(&mut self, descriptor: Self::Descriptor, direction: u32) -> i32;
    fn segment(&mut self, descriptor: Self::Descriptor, offset: u64, options: u32) -> (u64, u64);
    fn mapping(&mut self, descriptor: Self::Descriptor) -> usize;
    fn zero(&mut self, pixels: usize, bytes: usize);
    fn barrier(&mut self);
    fn complete(&mut self, descriptor: Self::Descriptor, direction: u32);
    fn release(&mut self, descriptor: Self::Descriptor);
}

// The descriptor owns the CPU mapping. A mode change may blank the same
// buffer while it is still being scanned, but must stop scanout before release.
#[repr(C)]
pub struct Storage<D> {
    pub descriptor: Option<D>,
    pub physical: u64,
    pub pixels: usize,
    pub size: usize,
}

impl<D: Copy> Storage<D> {
    const EMPTY: Self = Self {
        descriptor: None,
        physical: 0,
        pixels: 0,
        size: 0,
    };

    pub fn allocate(
        &mut self,
        buffers: &mut impl Buffers<Descriptor = D>,
        bytes: usize,
        alignment: usize,
    ) -> bool {
        if self.descriptor.is_some()
            || !(1..=MAX_BYTES).contains(&bytes)
            || !alignment.is_power_of_two()
        {
            return false;
        }
        let capacity = (bytes + PAGE_MASK) & !PAGE_MASK;
        let flags = IN_OUT | CONTIGUOUS | WRITE_COMBINE;
        let Some(buffer) = buffers.allocate(flags, capacity, alignment) else {
            return false;
        };
        if buffers.prepare(buffer, IN_OUT) != 0 {
            buffers.release(buffer);
            return false;
        }

        // Every prepared descriptor needs complete(), including on failure.
        self.descriptor = Some(buffer);
        let (address, length) = buffers.segment(buffer, 0, 0);
        if address == 0 || length < capacity as u64 || address & (alignment - 1) as u64 != 0 {
            self.release(buffers);
            return false;
        }
        let pixels = buffers.mapping(buffer);
        if pixels == 0 {
            self.release(buffers);
            return false;
        }
        buffers.zero(pixels, capacity);
        buffers.barrier();
        self.physical = address;
        self.pixels = pixels;
        self.size = capacity;
        true
    }

    pub fn release(&mut self, buffers: &mut impl Buffers<Descriptor = D>) {
        if let Some(buffer) = self.descriptor {
            buffers.complete(buffer, IN_OUT);
            buffers.release(buffer);
            *self = Self::EMPTY;
        }
    }

    fn valid(&self) -> bool {
        self.descriptor.is_some() && self.physical != 0 && self.pixels != 0 && self.size != 0
    }

    pub fn fits(&self, bytes: usize) -> bool {
        self.valid() && bytes != 0 && bytes <= self.size
    }

    pub fn clear(&self, buffers: &mut impl Buffers<Descriptor = D>, bytes: usize) {
        if self.fits(bytes) {
            buffers.zero(self.pixels, bytes);
            buffers.barrier();
        }
    }
}
