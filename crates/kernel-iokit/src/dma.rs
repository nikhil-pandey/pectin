// SPDX-License-Identifier: MIT
//! DMA lifetimes from platform/bcm2712/dma.hpp at 50c65be9.
#![forbid(unsafe_code)]

use crate::storage::{Buffers, CONTIGUOUS, MAX_BYTES, WRITE_COMBINE};

#[cfg(test)]
mod tests;

// DMA capacity uses 4 KiB units even on a 16 KiB host.
const MASK: usize = 4095;

#[repr(C)]
pub struct Uncached<D> {
    pub descriptor: Option<D>,
    pub physical: u64,
    pub address: usize,
    pub size: usize,
}

impl<D: Copy> Uncached<D> {
    const EMPTY: Self = Self {
        descriptor: None,
        physical: 0,
        address: 0,
        size: 0,
    };

    pub fn release(&mut self, buffers: &mut impl Buffers<Descriptor = D>) {
        if let Some(buffer) = self.descriptor {
            buffers.finish(buffer);
        }
        *self = Self::EMPTY;
    }

    pub fn allocate(
        &mut self,
        buffers: &mut impl Buffers<Descriptor = D>,
        bytes: usize,
        alignment: usize,
    ) -> bool {
        self.release(buffers);
        if !(1..=MAX_BYTES).contains(&bytes) {
            return false;
        }
        let capacity = (bytes + MASK) & !MASK;
        let Some(buffer) = buffers.prepared(CONTIGUOUS | WRITE_COMBINE, capacity, alignment) else {
            return false;
        };
        let (physical, length) = buffers.segment(buffer, 0, 0);
        if physical != 0 && length >= capacity as u64 {
            let address = buffers.mapping(buffer);
            if address != 0 {
                buffers.zero(address, capacity);
                *self = Self {
                    descriptor: Some(buffer),
                    physical,
                    address,
                    size: capacity,
                };
                buffers.barrier();
                return true;
            }
        }
        buffers.finish(buffer);
        false
    }
}

// NVMe host memory is device-only after allocation. Discard the CPU mapping
// once its initial contents have been cleaned and invalidated.
#[repr(C)]
pub struct Device<D> {
    pub descriptor: Option<D>,
    pub physical: u64,
    pub size: usize,
}

impl<D: Copy> Device<D> {
    pub fn release(&mut self, buffers: &mut impl Buffers<Descriptor = D>) {
        if let Some(buffer) = self.descriptor {
            buffers.finish(buffer);
        }
        *self = Self {
            descriptor: None,
            physical: 0,
            size: 0,
        };
    }

    pub fn allocate(
        &mut self,
        buffers: &mut impl Buffers<Descriptor = D>,
        bytes: usize,
        alignment: usize,
        clean_and_invalidate: impl FnOnce(usize, usize),
    ) -> bool {
        self.release(buffers);
        if bytes == 0 || bytes & MASK != 0 {
            return false;
        }
        let Some(buffer) = buffers.prepared(CONTIGUOUS, bytes, alignment) else {
            return false;
        };
        self.descriptor = Some(buffer);
        let (physical, length) = buffers.segment(buffer, 0, 0);
        // This path requests the CPU mapping even for a short segment.
        let address = buffers.mapping(buffer);
        if physical == 0 || length < bytes as u64 || address == 0 {
            self.release(buffers);
            return false;
        }
        buffers.zero(address, bytes);
        clean_and_invalidate(address, bytes);
        buffers.barrier();
        self.physical = physical;
        self.size = bytes;
        true
    }
}
