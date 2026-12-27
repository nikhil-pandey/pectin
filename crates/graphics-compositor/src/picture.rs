//! Skip repeated draws only when both the picture and its destination generation match.
#![forbid(unsafe_code)]

#[repr(C)]
#[derive(Clone, Copy, Default)]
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
