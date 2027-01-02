//! Recording ownership and picture history from recording_parity.c at ac4c0415.
use super::{Drawn, Receipt, Recording, Slots, Snapshot, Target, lost};
use crate::receipt_ffi::deliver_checked;
use core::sync::atomic::{AtomicU64, Ordering::Acquire};

const TARGET: Target = Target {
    handle: 259,
    va: 4096,
    offset: 17,
    width: 512,
    height: 512,
    pitch: 2048,
    format: 3,
    alpha_offset: 8192,
    alpha_pitch: 512,
};

// The original hash_bytes in mfws.c read native words with memcpy. Pad the
// final four-byte draw count within the shape, before starting the color.
fn hash_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
    for chunk in bytes.chunks(8) {
        let mut word = [0; 8];
        word[..chunk.len()].copy_from_slice(chunk);
        let argument = u64::from_ne_bytes(word) ^ hash ^ 0x9e37_79b9_7f4a_7c15;
        let product = u128::from(argument) * 0xd6e8_feb8_6659_fd93;
        hash = (product ^ (product >> 64)) as u64 ^ hash.rotate_right(41);
    }
    hash.max(1)
}

#[test]
fn picture_generations_shape_and_color_bits() {
    let mut history = [Drawn::default(); 256];
    let mut job = Recording::default();
    let mut previous = (0, 0, 0);
    for i in 1u32..120 {
        let handle = 259 + 256 * (i / 30);
        let alpha_offset = 8192 + i / 10;
        let generation = u64::from(i);
        let dst = Target {
            handle,
            alpha_offset,
            ..TARGET
        };
        job.begin(dst, 0, generation);
        assert!(job.active);
        assert_eq!((job.hash, job.before, job.after), (1, generation, 0));
        assert_eq!((job.progress.ops, job.progress.draws), (0, 0));
        job.progress.draws = 100 + i / 5;
        job.wrote(handle + 1, generation);
        assert_eq!(job.after, 0);
        assert!(!job.eligible(true, false));
        job.wrote(handle, generation + 1);
        assert_eq!(job.after, generation + 1);
        assert!(job.eligible(true, false));
        assert!(!job.eligible(false, false));
        assert!(!job.eligible(true, true));

        let used = i % 2 != 0;
        let mut cache = used;
        assert_eq!(job.close(&mut cache), used);
        assert!(!cache && !job.active);
        job.wrote(handle, generation + 2);
        assert_eq!(job.after, generation + 1);
        let bits = [0x7fc0_1234, 0x8000_0000 * ((i / 3) & 1), 0x3f80_0000, 0];
        let shape = [4096, 17, 512, 512, 2048, 3, alpha_offset, 512, 100 + i / 5];
        let hash = hash_bytes(1, shape.map(u32::to_ne_bytes).as_flattened());
        let hash = hash_bytes(hash, bits.map(u32::to_ne_bytes).as_flattened());
        let same = previous == (handle, hash, generation);
        assert_eq!(job.remember(&mut history, &bits.map(f32::from_bits)), same);
        assert_eq!(history[3], Drawn::expected(handle, hash, generation + 1));
        previous = (handle, hash, generation + 1);
    }
}

#[test]
fn uploads_continue_after_table_fills() {
    let mut table = core::array::from_fn(|_| Snapshot::default());
    let mut job = Recording::default();
    job.begin(TARGET, 11, 12);
    assert_eq!(job.hash, 0);
    let (mut small, mut large) = (0, 0);
    for i in 0..48 {
        let mut entry = Snapshot::default();
        entry.source.pitch = i + 1;
        entry.binding.offset = 32 * i;
        let big = i % 3 == 1;
        let bytes = 1024 * (i + 1);
        if big {
            large += bytes;
        } else {
            small += bytes;
        }
        job.stage(&mut table, entry, bytes, big);
        assert_eq!(
            (job.small, job.large, job.uploads),
            (small, large, (i + 1).min(32))
        );
    }
    for (i, entry) in table.iter().enumerate() {
        assert_eq!(entry.source.pitch, i as u32 + 1);
        assert_eq!(entry.binding.offset, 32 * i as u32);
    }
    job.begin(TARGET, 0, 13);
    assert_eq!((job.small, job.large, job.uploads), (0, 0, 0));
}

fn link(job: &mut Recording, receipts: &[AtomicU64]) {
    let count = receipts.len() as u32;
    job.begin(TARGET, 0, 1);
    job.wrote(TARGET.handle, 2);
    let other = Target {
        alpha_pitch: TARGET.alpha_pitch + 1,
        ..TARGET
    };
    assert!(!job.can_share(&other, false, true));
    assert!(!job.can_share(&TARGET, true, false));
    for (i, slot) in receipts.iter().enumerate() {
        assert!(job.can_share(&TARGET, false, true));
        job.add(Receipt::new(slot.as_ptr()).unwrap(), i as u32 + 1);
    }
    assert_eq!(job.can_share(&TARGET, false, true), count < 12);
    assert!(job.can_share(&TARGET, false, false));
    assert_eq!(job.eligible(true, false), count == 0);
    assert_eq!(job.parts, count);
    assert_eq!(job.progress.draws, count * (count + 1) / 2);
    assert_eq!(job.progress.ops, if count == 0 { 0 } else { 1 << 30 });
}

fn ownership(first: usize, second: usize, failed: bool) {
    let mut slots = Slots::indices(23, 0, 0, -1);
    let mut open = Recording::default();
    let receipts = [const { AtomicU64::new(0) }; 24];
    let (a, b) = receipts.split_at(12);
    link(&mut open, &a[..first]);
    // The native operation copies the batch before releasing the abandoned
    // owner. Keep Clone confined to tests, and check ownership on both paths.
    let mut parked = open.clone();
    open.transferred(&mut slots, false);
    assert_eq!(open.parts, 0);
    assert!(!open.active && !open.can_share(&TARGET, false, false));
    assert_eq!((slots.current, slots.parked), (0, 23));
    link(&mut open, &b[..second]);
    if failed {
        let mut history = core::array::from_fn(|i| Drawn::expected(i as u32 + 1, 3, 4));
        lost(
            &mut open,
            &mut parked,
            &mut slots,
            &mut history,
            |address| deliver_checked(address, u64::MAX, &receipts),
        );
        // Only recordings with outstanding shared passes lose their backing.
        assert_eq!(parked.active, first == 0);
        assert_eq!(open.active, second == 0);
        assert_eq!(slots.parked, if first == 0 { 23 } else { -1 });
        assert_eq!((open.parts, parked.parts), (0, 0));
        assert_eq!(history, [Drawn::default(); 256]);
    } else {
        open.publish(|address| deliver_checked(address, 101, b));
        assert_eq!(open.parts, 0);
        open = parked.clone();
        parked.transferred(&mut slots, true);
        assert_eq!(parked.parts, 0);
        assert!(!parked.active);
        assert_eq!((slots.parked, slots.current), (-1, 23));
        open.publish(|address| deliver_checked(address, 102, a));
        parked.publish(|address| deliver_checked(address, 103, a));
        open.publish(|address| deliver_checked(address, 104, a));
    }
    for (group, count, sequence) in [(a, first, 102), (b, second, 101)] {
        for (i, receipt) in group.iter().enumerate() {
            let expected = if i >= count {
                0
            } else if failed {
                u64::MAX
            } else {
                sequence
            };
            assert_eq!(receipt.load(Acquire), expected);
        }
    }
}

#[test]
fn parked_and_open_pass_receipts() {
    for first in 0..=12 {
        for second in 0..=12 {
            ownership(first, second, false);
            ownership(first, second, true);
        }
    }
}
