//! Synchronous IOKit calls from native/display.h. Only the native presenter accesses pixel storage.
#![allow(
    unsafe_code,
    reason = "native/display.h exports and typed IOKit callbacks"
)]

use crate::display::{self, Display, Mode, Rect, Refresh};
use core::{mem::offset_of, ptr::NonNull};

#[repr(C)]
struct Source {
    connection: u32,
    index: u32,
    query: extern "C" fn(u32, u32, bool, &mut [u64; 6]) -> bool,
    map: extern "C" fn(u32, u32, bool, &mut u64) -> *mut u8,
}

#[derive(Default)]
#[repr(u32)]
enum Change {
    #[default]
    Retry,
    Current,
    Replaced,
}

#[derive(Default)]
#[repr(C)]
struct Update {
    mode: Mode,
    cpu: Option<NonNull<u8>>,
    handle: u32,
    address: u32,
    change: Change,
}

const _: () = {
    assert!(size_of::<Mode>() == 32 && align_of::<Mode>() == 8);
    assert!(offset_of!(Mode, generation) == 0 && offset_of!(Mode, width) == 8);
    assert!(offset_of!(Mode, height) == 12 && offset_of!(Mode, pitch) == 16);
    assert!(offset_of!(Mode, size) == 20 && offset_of!(Mode, white) == 24);
    assert!(size_of::<Source>() == 24 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, connection) == 0 && offset_of!(Source, index) == 4);
    assert!(offset_of!(Source, query) == 8 && offset_of!(Source, map) == 16);
    assert!(size_of::<Change>() == 4);
    assert!(size_of::<Update>() == 56 && align_of::<Update>() == 8);
    assert!(offset_of!(Update, mode) == 0 && offset_of!(Update, cpu) == 32);
    assert!(offset_of!(Update, handle) == 40 && offset_of!(Update, address) == 44);
    assert!(offset_of!(Update, change) == 48);
    assert!(size_of::<Rect>() == 16 && align_of::<Rect>() == 4);
    assert!(offset_of!(Rect, x) == 0 && offset_of!(Rect, y) == 4);
    assert!(offset_of!(Rect, width) == 8 && offset_of!(Rect, height) == 12);
};

impl Display for Source {
    type Mapping = NonNull<u8>;

    fn info(&self) -> Option<[u64; 6]> {
        let mut info = [0; 6];
        (self.query)(self.connection, self.index, false, &mut info).then_some(info)
    }

    fn gpu(&self) -> Option<[u64; 3]> {
        let mut words = [0; 6];
        (self.query)(self.connection, self.index, true, &mut words)
            .then_some([words[0], words[1], words[2]])
    }

    fn map(&self, back: bool) -> Option<(Self::Mapping, u64)> {
        let mut size = 0;
        let cpu = (self.map)(self.connection, self.index, back, &mut size);
        Some((NonNull::new(cpu)?, size))
    }
}

// SAFETY: Unique native/display.h comparison of two copied snapshots.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_display_same(a: Mode, b: Mode) -> bool {
    a.same_buffers(b)
}

/// # Safety
/// Supply the synchronous native/display.h callbacks for this connection and display.
/// Neither callback may retain its output storage or unwind across the boundary.
// SAFETY: Unique native/display.h entry. Rust never accesses the returned mapping.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_display_back(
    source: Source,
    mode: Mode,
    front_mapped: bool,
    back_mapped: bool,
) -> Option<NonNull<u8>> {
    source.back(mode, front_mapped, back_mapped)
}

/// # Safety
/// Supply the same synchronous callbacks as pectin_metal_display_back.
// SAFETY: Unique native/display.h entry. Publication remains with the native owner.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_display_refresh(
    source: Source,
    mode: Mode,
    front_mapped: bool,
) -> Update {
    match source.refresh(front_mapped.then_some(mode)) {
        None => Update::default(),
        Some(Refresh::Current { white }) => Update {
            mode: Mode { white, ..mode },
            change: Change::Current,
            ..Update::default()
        },
        Some(Refresh::Replaced {
            mode,
            cpu,
            handle,
            address,
        }) => Update {
            mode,
            cpu: Some(cpu),
            handle,
            address,
            change: Change::Replaced,
        },
    }
}

// SAFETY: Unique native/display.h entry with copied texture and display sizes.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_display_fit(w: usize, h: usize, width: u32, height: u32) -> Rect {
    display::fit(w, h, width, height)
}
