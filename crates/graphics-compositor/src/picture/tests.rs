//! Picture eligibility and history from tests/graphics/picture_parity.c at d3a24cc5.
use super::{Drawn, eligible, record, source, start};

// mfws.c copied each native word with memcpy, padding the final short
// word of each call before mixing the next field, color or packed row.
pub(crate) fn hash_bytes(mut hash: u64, bytes: &[u8]) -> u64 {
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
fn eligible_pictures_and_sources() {
    assert_eq!(start(0, 512, 512), 1);
    assert_eq!(start(0, 512, 513), 0);
    assert_eq!(start(1, 1, 1), 0);
    assert_eq!(start(0, u32::MAX, u32::MAX), 0);

    for flags in 0_u32..64 {
        let clear = flags & 1 != 0;
        let failed = flags & 2 != 0;
        let big = flags & 4 != 0;
        let staged = flags & 8 != 0;
        let plane = flags & 16 != 0;
        let clean = flags & 32 != 0;
        let hash = u64::from(flags & 4);
        let parts = flags & 8;
        let before = u64::from(flags & 16);
        let after = u64::from(flags & 32);
        // The only eligible combination has a hash, a clear, both generations,
        // no parts and no failure. A staged source must have no second plane.
        assert_eq!(
            eligible(hash, clear, parts, failed, before, after),
            flags == 0b110101
        );
        assert_eq!(
            source(big, staged, plane, clean),
            !(big || if staged { plane } else { !clean })
        );
    }
}

#[test]
fn repeated_pictures_and_colliding_handles() {
    let mut history = [Drawn::default(); 256];
    let mut expected = [(0, 0, 0); 256];
    for i in 0_u32..4096 {
        let group = i / 8 + 1;
        let mut handle = group;
        let mut hash = u64::from(group);
        let mut before = u64::from(i) + 1;
        let after = u64::from(i) + 2;
        match i % 8 {
            2 => before += 1,
            4 => hash += 1,
            6 => handle += 256,
            _ => {}
        }
        // The alternate handle always collides with the group's original
        // slot. The reference history is indexed by the group alone.
        let slot = (group & 255) as usize;
        let same = record(&mut history, handle, hash, before, after);
        assert_eq!(same, expected[slot] == (handle, hash, before));
        assert_eq!(same, matches!(i % 8, 1 | 3));
        expected[slot] = (handle, hash, after);
        for (entry, &want) in history.iter().zip(&expected) {
            assert_eq!((entry.handle, entry.hash, entry.generation), want);
        }
    }
}

impl Drawn {
    pub(crate) fn expected(handle: u32, hash: u64, generation: u64) -> Self {
        Self {
            handle,
            hash,
            generation,
        }
    }
}
