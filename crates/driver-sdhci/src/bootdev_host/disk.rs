//! A single APFS or FAT partition behind the production SDHCI PIO inspector.
#![forbid(unsafe_code)]

use crate::bus::Tuner;
use crate::command::{Host, Register};
use crate::pio_fixture::Reader;
use core::cell::{Cell, RefCell};
use pectin_driver_block::gpt::{Partitions, SECTOR, card::PREFIX};

const _: () = assert!(PREFIX == 34 && SECTOR == 512);

// This card needs neither identification nor a speed change. Preserve the
// command responses and initial Host Control 2 from sdhci_fixture.hpp.
struct Card(Cell<u16>);

impl Host for Card {
    fn write(&self, _: Register, _: u32) {}
    fn available(&self, _: u32) -> bool {
        true
    }
    fn poll(&self, event: u32, _: u64, _: u32) -> u32 {
        event
    }
    fn recover(&self) {}
    fn inhibited(&self, _: u32) {}
    fn busy_expired(&self, _: u32) {}
    fn receive(&self, data: &mut [u8]) {
        data.fill(0)
    }
    fn read(&self, _: Register) -> u32 {
        0
    }
}

impl Tuner for Card {
    fn commands(&self) -> &impl Host {
        self
    }
    fn read_control2(&self) -> u16 {
        self.0.get()
    }
    fn write_control2(&self, value: u16) {
        self.0.set(value)
    }
    fn deadline(&self, us: u64) -> u64 {
        us
    }
    fn expired(&self, _: u64) -> bool {
        false
    }
}

#[repr(align(4))]
struct Work([u8; PREFIX * SECTOR]);

pub(super) fn inspect(kind: [u8; 16], id: [u8; 16], recorded: Option<&[u8; 16]>) -> Partitions {
    let mut image = [0; PREFIX * SECTOR];
    let header = &mut image[SECTOR..];
    header[..8].copy_from_slice(b"EFI PART");
    header[72..80].copy_from_slice(&2u64.to_le_bytes());
    header[80..84].copy_from_slice(&1u32.to_le_bytes());
    header[84..88].copy_from_slice(&128u32.to_le_bytes());
    let partition = &mut header[SECTOR..];
    // Keep the fixture's independent GUID byte order.
    for (i, source) in [3, 2, 1, 0, 5, 4, 7, 6, 8, 9, 10, 11, 12, 13, 14, 15]
        .into_iter()
        .enumerate()
    {
        partition[i] = kind[source];
        partition[16 + i] = id[source];
    }
    partition[32..40].copy_from_slice(&40u64.to_le_bytes());
    partition[40..48].copy_from_slice(&54u64.to_le_bytes());

    let mut work = Work([0; PREFIX * SECTOR]);
    let card = Card(Cell::new(0xffff));
    let completed = Cell::new(0);
    let disk = crate::ffi::inspect_prefix(&mut work.0, recorded, |bytes| {
        let destination = RefCell::new(bytes);
        let reader = Reader {
            card: &card,
            blocks: PREFIX as u32,
            capacity: PREFIX as u32,
            block: |block: u32| {
                if block >= PREFIX as u32 || block != completed.get() {
                    std::process::abort();
                }
                let start = block as usize * SECTOR;
                destination.borrow_mut()[start..start + SECTOR]
                    .copy_from_slice(&image[start..start + SECTOR]);
                completed.set(block + 1);
            },
        };
        crate::retry::run(&reader, PREFIX as u32)
    });
    if completed.get() != PREFIX as u32 {
        std::process::abort();
    }
    disk
}
