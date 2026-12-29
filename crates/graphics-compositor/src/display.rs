//! Matching display render targets to BGRA scanout buffers under g_lock.
#![forbid(unsafe_code)]

use crate::compositor::{BGRA8, XR10_2P};
use crate::draw_plan::{Progress, Room};
use crate::params::STRIDE;
use crate::pipeline::ONEPASS;
use crate::storage::{self, Client, Handle, Selected};
use crate::validation::Surface;
use crate::validation::presentation::MAX_RECTS;

// Content generation, synchronization flags and IOSurface identity may change
// without changing which raster an open job renders into.
#[repr(C)]
#[derive(Default, PartialEq)]
pub struct Target {
    pub(crate) handle: u32,
    pub(crate) va: u32,
    pub(crate) offset: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pitch: u32,
    pub(crate) format: i32,
    pub(crate) alpha_offset: u32,
    pub(crate) alpha_pitch: u32,
}

impl Target {
    pub(crate) fn raster(&self) -> storage::Raster {
        let alpha = if self.format == XR10_2P {
            self.alpha_offset
        } else {
            0
        };
        storage::raster(self.format, self.offset, alpha)
    }

    pub(crate) fn picture_shape(&self, draws: u32) -> [u32; 9] {
        [
            self.va,
            self.offset,
            self.width,
            self.height,
            self.pitch,
            self.format as u32,
            self.alpha_offset,
            self.alpha_pitch,
            draws,
        ]
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Scanout {
    pub(crate) client: Client,
    pub(crate) offset: u32,
    pub(crate) width: u32,
    pub(crate) height: u32,
    pub(crate) pitch: u32,
}

#[cfg(not(feature = "comparison"))]
impl Scanout {
    pub(crate) fn raster(&self, bo: *mut storage::Buffer) -> crate::v3d::Surface {
        crate::v3d::raster(
            bo.cast(),
            self.offset,
            self.width,
            self.height,
            self.pitch,
            crate::v3d::BGRA8_UNORM,
        )
    }
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Pair {
    pub(crate) source: Target,
    pub(crate) scanout: Scanout,
}

#[repr(C)]
pub struct Displays {
    pairs: [Pair; 12],
    next: u32,
}

impl Displays {
    pub(crate) fn attach(
        &mut self,
        source: Surface,
        display: Surface,
        layout: impl FnOnce() -> Pair,
    ) {
        if source.can_pair(&display) {
            self.pair(layout());
        }
    }

    // A replacement for the same BO updates its raster layout in place.
    // Only a new BO advances the eviction cursor, even after a removal.
    pub(crate) fn pair(&mut self, new: Pair) {
        let existing = self.pairs.iter().rposition(|pair| {
            pair.scanout.client.handle != 0
                && pair.source.handle == new.source.handle
                && pair.source.va == new.source.va
        });
        let index = existing.unwrap_or_else(|| {
            let index = self.next as usize % self.pairs.len();
            self.next = self.next.wrapping_add(1);
            index
        });
        self.pairs[index] = new;
    }

    pub fn find(&self, target: &Target) -> Option<&Scanout> {
        if target.handle == 0 {
            return None;
        }
        self.pairs
            .iter()
            .find(|pair| pair.scanout.client.handle != 0 && pair.source == *target)
            .map(|pair| &pair.scanout)
    }

    // A scanout BO may have been attached to more than one source. The
    // caller first flushes the last open job that still names it.
    pub fn forget(&mut self, handle: u32) {
        for pair in &mut self.pairs {
            if pair.scanout.client.handle == handle {
                *pair = Pair::default();
            }
        }
    }
}

#[repr(C)]
pub struct Output {
    pub(crate) handle: u32,
    pub(crate) draws: u32,
    pub(crate) second: bool,
    pub(crate) stored: bool,
    pub(crate) copy: bool,
}

#[repr(transparent)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub struct Presentation(u32);

impl Presentation {
    pub(crate) const REJECT: Self = Self(0);
    pub(crate) const COPY: Self = Self(1);
    pub(crate) const CONVERT: Self = Self(2);
    pub(crate) const STANDALONE: Self = Self(3);
}

impl Output {
    pub fn uses(&self, display: u32) -> bool {
        self.handle == display && (self.second || self.copy)
    }

    pub fn present(
        &self,
        open: &Target,
        source: &Target,
        display: u32,
        count: i32,
    ) -> Presentation {
        if !(1..=MAX_RECTS as i32).contains(&count) || source != open {
            return Presentation::REJECT;
        }
        // BGRA8 can add a store to a rendered batch. For other formats the
        // second render target had to be bound when the job was opened.
        if source.format == BGRA8 {
            if self.draws != 0 && source.handle != 0 {
                return Presentation::COPY;
            }
        } else if self.second && !self.stored && self.handle == display {
            return Presentation::CONVERT;
        }
        Presentation::REJECT
    }
}

impl Presentation {
    pub fn record(self, progress: &mut Progress) {
        match self {
            Self::COPY => progress.copy_tiles(false),
            Self::STANDALONE => progress.copy_tiles(true),
            Self::CONVERT => {
                progress.record(31, 6, STRIDE as u32);
            }
            _ => {}
        }
    }
}

#[repr(C)]
#[derive(Default)]
pub struct Conversion {
    pub(crate) key: u64,
    pub(crate) streams: Selected,
}

pub fn conversion(room: &Room, buffers: &[Handle]) -> Conversion {
    match room.conversion(buffers) {
        Some(streams) => Conversion {
            key: ONEPASS,
            streams,
        },
        None => Conversion::default(),
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Target>() == 36 && align_of::<Target>() == 4);
    assert!(offset_of!(Target, handle) == 0 && offset_of!(Target, va) == 4);
    assert!(offset_of!(Target, offset) == 8 && offset_of!(Target, width) == 12);
    assert!(offset_of!(Target, height) == 16 && offset_of!(Target, pitch) == 20);
    assert!(offset_of!(Target, format) == 24);
    assert!(offset_of!(Target, alpha_offset) == 28 && offset_of!(Target, alpha_pitch) == 32);
    assert!(size_of::<Scanout>() == 48 && align_of::<Scanout>() == 8);
    assert!(offset_of!(Scanout, client) == 0 && offset_of!(Scanout, offset) == 32);
    assert!(offset_of!(Scanout, width) == 36 && offset_of!(Scanout, height) == 40);
    assert!(offset_of!(Scanout, pitch) == 44);
    assert!(size_of::<Pair>() == 88 && align_of::<Pair>() == 8);
    assert!(offset_of!(Pair, source) == 0 && offset_of!(Pair, scanout) == 40);
    assert!(size_of::<Displays>() == 1064 && align_of::<Displays>() == 8);
    assert!(offset_of!(Displays, pairs) == 0 && offset_of!(Displays, next) == 1056);
    assert!(size_of::<Output>() == 12 && align_of::<Output>() == 4);
    assert!(offset_of!(Output, handle) == 0 && offset_of!(Output, draws) == 4);
    assert!(offset_of!(Output, second) == 8 && offset_of!(Output, stored) == 9);
    assert!(offset_of!(Output, copy) == 10);
    assert!(size_of::<Presentation>() == 4 && align_of::<Presentation>() == 4);
    assert!(size_of::<Conversion>() == 32 && align_of::<Conversion>() == 8);
    assert!(offset_of!(Conversion, key) == 0 && offset_of!(Conversion, streams) == 8);
};
