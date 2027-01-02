//! Skip repeated draws only when both the picture and its destination generation match.
#![forbid(unsafe_code)]

#[cfg(test)]
pub(crate) mod tests;

#[repr(C)]
#[derive(Clone, Copy, Default)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub struct Drawn {
    handle: u32,
    hash: u64,
    generation: u64,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Drawn>() == 24 && align_of::<Drawn>() == 8);
    assert!(offset_of!(Drawn, handle) == 0 && offset_of!(Drawn, hash) == 8);
    assert!(offset_of!(Drawn, generation) == 16);
};

pub fn start(surface_id: u32, width: u32, height: u32) -> u64 {
    u64::from(surface_id == 0 && u64::from(width) * u64::from(height) <= 256 * 1024)
}

// Match mfws.c's hash_bytes. Zero disables picture matching, so replace
// zero only at the end of each original byte range, never between words.
pub(crate) fn mix_words(mut hash: u64, words: impl IntoIterator<Item = u64>) -> u64 {
    for word in words {
        let value = hash ^ word ^ 0x9e37_79b9_7f4a_7c15;
        let product = u128::from(value) * 0xd6e8_feb8_6659_fd93;
        hash = product as u64 ^ (product >> 64) as u64 ^ hash.rotate_left(23);
    }
    hash.max(1)
}

// hash_bytes copies up to eight native-endian bytes into a zeroed word.
// The draw count in the target shape occupies the first four bytes alone.
pub(crate) fn mix_fields(hash: u64, fields: &[u32]) -> u64 {
    let words = fields.chunks(2).map(|pair| {
        let first = u64::from(pair[0]);
        let second = u64::from(pair.get(1).copied().unwrap_or(0));
        if cfg!(target_endian = "little") {
            first | second << 32
        } else {
            first << 32 | second
        }
    });
    mix_words(hash, words)
}

pub fn eligible(hash: u64, clear: bool, parts: u32, failed: bool, before: u64, after: u64) -> bool {
    hash != 0 && clear && parts == 0 && !failed && before != 0 && after != 0
}

pub fn source(big: bool, staged: bool, second_plane: bool, clean_generation: bool) -> bool {
    !big && if staged {
        !second_plane
    } else {
        clean_generation
    }
}

pub fn record(history: &mut [Drawn; 256], handle: u32, hash: u64, before: u64, after: u64) -> bool {
    let index = handle as usize % history.len();
    let previous = history[index];
    history[index] = Drawn {
        handle,
        hash,
        generation: after,
    };
    previous.handle == handle && previous.hash == hash && previous.generation == before
}
