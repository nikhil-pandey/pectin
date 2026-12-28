//! Journal workloads from tests/drivers/run_nvstore_tests.sh and nvstore_host_test.cpp.
//! Keep the two metadata copies and slot bytes in memory. The native tests own
//! the provider, board binding and I/O error paths.

use super::{
    Fields, MAX_IMAGES, MetaEntry, MetaPage, PAGE_SIZE, ReadStatus, SLOT_COUNT, SwapStatus,
    WriteStatus, build_meta, commit, find_image, meta_valid, plan_read, plan_swap, plan_write,
    recovery,
};
use crate::{crc32::crc32, ffi::checksum};
use std::{vec, vec::Vec};

const MAGIC: &[u8; 8] = b"PECTNV01";
const CURRENT: u32 = u32::from_be_bytes(*b"xrtC");
const PREVIOUS: u32 = u32::from_be_bytes(*b"xrtP");

const EMPTY: MetaPage = MetaPage {
    magic: [0; 8],
    version: 0,
    page_size: 0,
    generation: 0,
    slot_pages: 0,
    slot_count: 0,
    image_count: 0,
    flags: 0,
    key_check: [0; 16],
    reserved0: [0; 16],
    entries: [const {
        MetaEntry {
            fields: Fields {
                key: 0,
                slot: 0,
                length: 0,
                update_count: 0,
                data_crc: 0,
            },
            reserved: [0; 3],
        }
    }; MAX_IMAGES],
    reserved1: [0; PAGE_SIZE as usize - 72 - 32 * MAX_IMAGES - 4],
    crc: 0,
};

struct Store {
    pages: [MetaPage; 2],
    slots: [Vec<u8>; SLOT_COUNT as usize],
    images: Vec<Fields>,
    generations: [u64; 2],
    reserved: [u32; 2],
    floor: u64,
}

impl Store {
    fn empty() -> Self {
        Self {
            pages: [EMPTY, EMPTY],
            slots: Default::default(),
            images: Vec::new(),
            generations: [0; 2],
            reserved: [0; 2],
            floor: 0,
        }
    }

    fn reboot(&mut self) {
        self.images.clear();
        self.generations = self.pages.each_ref().map(|page| {
            if meta_valid(page, MAGIC, checksum) {
                page.generation
            } else {
                0
            }
        });
        let plan = recovery(&self.pages, self.generations, 0);
        self.floor = plan.floor;
        self.reserved = plan.slots;
        for attempt in plan.attempts {
            let copy = usize::from(attempt.copy);
            if self.generations[copy] == 0 {
                continue;
            }
            let page = &self.pages[copy];
            let entries = &page.entries[..page.image_count as usize];
            let intact = entries.iter().map(|entry| entry.fields).filter(|image| {
                let data = &self.slots[image.slot as usize][..image.length as usize];
                crc32(data) == image.data_crc
            });
            self.images.extend(intact);
            if attempt.partial || self.images.len() == entries.len() {
                if attempt.discard_newer {
                    self.generations[copy ^ 1] = 0;
                }
                return;
            }
            self.images.clear();
        }
    }

    fn publish(&mut self, next: Vec<Fields>, torn: bool) {
        let plan = commit(next.iter().copied(), self.generations, self.floor);
        let copy = plan.target as usize;
        let mut page = EMPTY;
        build_meta(
            &mut page,
            MAGIC,
            plan.generation,
            next.iter().copied(),
            checksum,
        );
        if torn {
            // The fixture writes only the first half. In the second half
            // all bytes except the trailing CRC are reserved and zero.
            page.crc = self.pages[copy].crc;
        } else {
            self.images = next;
            self.generations[copy] = plan.generation;
            self.reserved[copy] = plan.slots;
            self.floor = plan.generation;
        }
        self.pages[copy] = page;
    }

    // xART save writes P, initializes C only when absent, then swaps C and P.
    // Count each data and metadata write separately as in fixture::raw_write.
    fn save(&mut self, pages: u32, fill: u8, crash_at: u32) {
        let length = pages * PAGE_SIZE;
        let data = vec![fill; length as usize];
        let mut write = 0;
        for key in [PREVIOUS, CURRENT] {
            if key == CURRENT && find_image(self.images.iter().copied(), key).is_some() {
                break;
            }
            let plan = plan_write(
                self.images.iter().copied(),
                key,
                length,
                self.reserved[0] | self.reserved[1],
            );
            assert!(matches!(plan.status, WriteStatus::Ready));
            let image = Fields {
                key,
                slot: plan.slot,
                length,
                update_count: plan.updates,
                data_crc: crc32(&data),
            };
            let mut next = self.images.clone();
            let index = plan.position as usize;
            if index == next.len() {
                next.push(image);
            } else {
                next[index] = image;
            }

            write += 1;
            let slot = &mut self.slots[plan.slot as usize];
            slot.resize(slot.len().max(data.len()), 0);
            if write == crash_at {
                let half = data.len() / 2;
                slot[..half].copy_from_slice(&data[..half]);
                return;
            }
            slot[..data.len()].copy_from_slice(&data);
            write += 1;
            self.publish(next, write == crash_at);
            if write == crash_at {
                return;
            }
        }

        let swap = plan_swap(self.images.iter().copied(), CURRENT, PREVIOUS);
        assert!(matches!(swap.status, SwapStatus::Ready));
        let mut next = self.images.clone();
        for change in swap.changes {
            next[change.position as usize].key = change.key;
        }
        self.publish(next, write + 1 == crash_at);
    }

    fn read(&self, key: u32) -> Option<&[u8]> {
        let (_, image) = find_image(self.images.iter().copied(), key)?;
        let plan = plan_read(self.images.iter().copied(), key, image.length, true);
        assert!(matches!(plan.status, ReadStatus::Ready));
        let slot = self.images[plan.position as usize].slot;
        Some(&self.slots[slot as usize][..plan.bytes as usize])
    }
}

fn two_saves() -> Store {
    let mut store = Store::empty();
    store.reboot();
    assert!(store.read(CURRENT).is_none());
    store.save(3, 0x41, 0);
    store.save(3, 0x42, 0);
    store.reboot();
    store
}

#[test]
fn fresh_store_and_reboot() {
    let store = two_saves();
    let data = store.read(CURRENT).unwrap();
    assert_eq!(data.len(), 12288);
    assert_eq!(data.last(), Some(&0x42));
}

#[test]
fn interrupted_save() {
    for write in 1..=3 {
        let mut store = two_saves();
        store.save(3, 0x43, write);
        store.reboot();
        let data = store.read(CURRENT).unwrap();
        assert_eq!(data.len(), 12288);
        assert!(matches!(data.last(), Some(0x42 | 0x43)));
    }
}

#[test]
fn successive_power_losses() {
    let mut store = two_saves();
    for write in 1..=6 {
        store.save(2, 0x50 + write as u8, write);
        store.reboot();
    }
    assert!(store.read(CURRENT).is_some());
}

#[test]
fn corrupt_slot_keeps_other_images() {
    let mut store = two_saves();
    store.slots[2][100] = b'Z';
    store.reboot();
    assert!(store.read(CURRENT).is_none());
    assert!(store.read(PREVIOUS).is_some());
}

#[test]
fn legacy_store() {
    let mut store = Store::empty();
    store.pages[0].magic = *b"MALUMNV1";
    store.reboot();
    assert!(store.images.is_empty());
    store.save(1, 0x48, 0);
    store.reboot();
    assert_eq!(store.read(CURRENT).unwrap().last(), Some(&0x48));
}
