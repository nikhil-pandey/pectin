// SPDX-License-Identifier: MIT
//! Uncached DMA failure paths from tests/drivers/platform_host_test.cpp at 50c65be9.
#![forbid(unsafe_code)]

use super::{Buffers, Uncached};

#[derive(Clone, Copy, PartialEq)]
enum Fault {
    None,
    Allocation,
    Preparation,
    Missing,
    Fragmented,
    Mapping,
}

#[repr(align(16))]
struct Mapping([u8; 8192]);

struct Mock {
    fault: Fault,
    backing: u8,
    mapped: Mapping,
    allocations: u32,
    completions: u32,
    releases: u32,
}

impl Buffers for Mock {
    type Descriptor = *const u8;

    fn allocate(
        &mut self,
        flags: u32,
        capacity: usize,
        alignment: usize,
    ) -> Option<Self::Descriptor> {
        self.allocations += 1;
        assert_eq!((flags, capacity, alignment), (0x413, 8192, 16384));
        (self.fault != Fault::Allocation).then_some(core::ptr::from_ref(&self.backing))
    }

    fn prepare(&mut self, _: Self::Descriptor, direction: u32) -> i32 {
        assert_eq!(direction, 3);
        if self.fault == Fault::Preparation {
            0xe000_02bcu32 as i32
        } else {
            0
        }
    }

    fn segment(&mut self, _: Self::Descriptor, offset: u64, options: u32) -> (u64, u64) {
        assert_eq!((offset, options), (0, 0));
        let length = if self.fault == Fault::Fragmented {
            8191
        } else {
            8192
        };
        let address = if self.fault == Fault::Missing {
            0
        } else {
            0x8000
        };
        (address, length)
    }

    fn mapping(&mut self, _: Self::Descriptor) -> usize {
        if self.fault == Fault::Mapping {
            0
        } else {
            self.mapped.0.as_ptr().addr()
        }
    }

    fn zero(&mut self, _: usize, bytes: usize) {
        self.mapped.0[..bytes].fill(0);
    }

    fn barrier(&mut self) {}

    fn complete(&mut self, _: Self::Descriptor, _: u32) {
        self.completions += 1;
    }

    fn release(&mut self, descriptor: Self::Descriptor) {
        assert_eq!(descriptor, core::ptr::from_ref(&self.backing));
        self.releases += 1;
    }
}

#[test]
fn verify_buffers() {
    let mut mock = Mock {
        fault: Fault::None,
        backing: 0,
        mapped: Mapping([0; 8192]),
        allocations: 0,
        completions: 0,
        releases: 0,
    };
    let mut region = Uncached::EMPTY;
    assert!(!region.allocate(&mut mock, 0, 4096));
    assert!(!region.allocate(&mut mock, 36 * 1024 * 1024 + 1, 4096));
    assert_eq!(mock.allocations, 0);
    for fault in [
        Fault::Allocation,
        Fault::Preparation,
        Fault::Missing,
        Fault::Fragmented,
        Fault::Mapping,
        Fault::None,
    ] {
        mock.fault = fault;
        mock.releases = 0;
        mock.completions = 0;
        assert_eq!(
            region.allocate(&mut mock, 4097, 16384),
            fault == Fault::None
        );
        if region.descriptor.is_some() && region.physical != 0 && region.address != 0 {
            assert_eq!((region.physical, region.size), (0x8000, 8192));
            assert_eq!(region.address, mock.mapped.0.as_ptr().addr());
            assert_eq!((mock.releases, mock.completions), (0, 0));
        } else {
            assert!(fault != Fault::None);
        }
        region.release(&mut mock);
        region.release(&mut mock);
        assert!(region.descriptor.is_none());
        assert_eq!((region.size, region.physical, region.address), (0, 0, 0));
        assert_eq!(mock.releases, u32::from(fault != Fault::Allocation));
        assert_eq!(
            mock.completions,
            u32::from(!matches!(fault, Fault::Allocation | Fault::Preparation))
        );
    }
}
