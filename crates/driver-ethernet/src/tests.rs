//! Transmit mapping checks from send() in tests/drivers/ethernet_host_test.cpp at 4aab686b.

use crate::ring::{Fragment, Mapping, Queued, Submission, available, gather};
use core::cell::Cell;
use core::mem::MaybeUninit;

struct Chain {
    parts: [(usize, u64); 3],
    maps: Cell<u32>,
}

impl Mapping for Chain {
    type Part = usize;

    fn next(&self, part: usize) -> Option<usize> {
        (part + 1 < self.parts.len()).then_some(part + 1)
    }

    fn length(&self, part: usize) -> usize {
        self.parts[part].0
    }

    fn address(&self, part: usize, bytes: usize) -> u64 {
        assert_eq!(self.parts[part].0, bytes);
        self.maps.set(self.maps.get() + 1);
        self.parts[part].1
    }
}

impl Chain {
    fn map(
        &self,
        head: Option<usize>,
        parts: &mut [MaybeUninit<Fragment>],
        slots: u32,
        busy: bool,
    ) -> Submission {
        // On a four-slot ring these cursors leave exactly the requested free space.
        gather(self, head, parts, available(0, slots + 1, 3), busy).submission(0)
    }
}

#[test]
fn send() {
    let mut chain = Chain {
        parts: [(20, 0x3000), (0, 0), (300, 0x1000)],
        maps: Cell::new(0),
    };
    let mut parts = [const {
        MaybeUninit::new(Fragment {
            address: 0,
            bytes: 0,
        })
    }; 2];
    let frame = chain.map(Some(0), &mut parts, 2, true);
    assert!(frame.result == Queued::Sent && !frame.linear && frame.count == 2);
    #[allow(unsafe_code, reason = "Inspect the two mapped fragment records")]
    // SAFETY: Both records start initialized. Gather only replaces them with complete fragments.
    let mapped = unsafe { parts.assume_init_ref() };
    assert_eq!(mapped[0].address, 0x3000);
    assert_eq!(mapped[1].bytes, 300);
    assert_eq!(chain.maps.get(), 2);

    assert!(chain.map(Some(0), &mut parts, 1, false).result != Queued::Sent);
    assert!(chain.map(Some(0), &mut parts[..1], 1, true).result != Queued::Sent);
    chain.parts[2].1 = 0;
    let frame = chain.map(Some(0), &mut parts, 1, false);
    assert!(frame.result == Queued::Sent && frame.linear && frame.count == 1);
    assert!(chain.map(Some(0), &mut parts, 0, false).result != Queued::Sent);
    assert!(chain.map(Some(0), &mut parts, 1, true).result != Queued::Sent);
    assert!(chain.map(None, &mut parts, 1, false).result != Queued::Sent);
}
