//! Compositor upload reservations and the shared first page of each draw slot.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

pub(crate) const BIG_CACHE_MAX: u32 = 64 << 20;

pub(crate) const VERTEX_CAPACITY: u32 = 512 << 10;
pub(crate) const PARAM_CAPACITY: u32 = 148 << 10;
const PARAMS: u32 = 2048;
const UPLOAD: u32 = PARAMS + 4 * 1024;
pub(crate) const PAGE: u32 = 16 * 1024;
pub(crate) const SMALL: u32 = 1 << 20;
const CUTOFF: u32 = 256 << 10;
pub(crate) const LARGE: u32 = 10 << 20;

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Usage {
    pub(crate) vertex: u32,
    pub(crate) params: u32,
    pub(crate) small: u32,
    pub(crate) large: u32,
}

#[repr(C)]
pub struct Streams {
    pub(crate) vertex_compact: bool,
    pub(crate) params_compact: bool,
    pub(crate) param_offset: u32,
}

#[repr(C)]
pub struct Placement {
    pub(crate) valid: bool,
    pub(crate) large: bool,
    pub(crate) compact: bool,
    pub(crate) offset: u32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Reservation {
    small: u32,
    large: u32,
    total: u32,
}

impl Reservation {
    // Reserve all sources for a fresh batch even if today's snapshot is reusable.
    pub fn add(mut self, bytes: u32, hit: bool) -> Self {
        self.total = self.total.wrapping_add(bytes);
        if !hit {
            let ring = if bytes > CUTOFF {
                &mut self.large
            } else {
                &mut self.small
            };
            *ring = ring.wrapping_add(bytes);
        }
        self
    }

    pub fn fits(self) -> bool {
        self.small <= SMALL && self.large <= LARGE
    }

    pub fn pack_small(self, used: u32) -> bool {
        self.total <= SMALL.wrapping_sub(used)
    }
}

impl Usage {
    pub(crate) fn new((vertex, params): (u32, u32), small: u32, large: u32) -> Self {
        Self {
            vertex,
            params,
            small,
            large,
        }
    }

    pub fn streams(self, vertices: u32, params: u32) -> Streams {
        let params_compact = self.params.wrapping_add(params) <= UPLOAD - PARAMS;
        Streams {
            vertex_compact: self.vertex.wrapping_add(vertices) <= PARAMS,
            params_compact,
            param_offset: self
                .params
                .wrapping_add(if params_compact { PARAMS } else { 0 }),
        }
    }

    // A stream that moved to its own buffer still counts towards this upper bound.
    pub fn compact_used(self) -> u32 {
        if self.small != 0 {
            UPLOAD.wrapping_add(self.small).min(PAGE)
        } else if self.params != 0 {
            PARAMS.wrapping_add(self.params).min(UPLOAD)
        } else {
            self.vertex.min(PARAMS)
        }
    }

    pub fn placement(self, bytes: u32, pack_small: bool) -> Placement {
        let large = !pack_small && bytes > CUTOFF;
        let (used, limit) = if large {
            (self.large, LARGE)
        } else {
            (self.small, SMALL)
        };
        let valid = bytes != 0 && bytes <= limit.wrapping_sub(used);
        let compact = !large && used.wrapping_add(bytes) <= PAGE - UPLOAD;
        Placement {
            valid,
            large,
            compact,
            offset: used.wrapping_add(if compact { UPLOAD } else { 0 }),
        }
    }

    pub(crate) fn streams_full(self, vertices: u32, params: u32) -> bool {
        self.vertex.wrapping_add(vertices) > VERTEX_CAPACITY
            || self.params.wrapping_add(params) > PARAM_CAPACITY
    }

    pub fn full(self, add: Reservation, vertices: u32, params: u32, foreign: u32) -> bool {
        self.streams_full(vertices, params)
            || self.small.wrapping_add(add.small) > SMALL
            || self.large.wrapping_add(add.large) > LARGE
            || foreign.wrapping_add(2) > 40
    }
}

pub fn cache_capacity(bytes: u64) -> u32 {
    if bytes == 0 || bytes > u64::from(BIG_CACHE_MAX) {
        return 0;
    }
    (bytes as u32).next_multiple_of(4 << 20).min(BIG_CACHE_MAX)
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Usage>() == 16 && align_of::<Usage>() == 4);
    assert!(offset_of!(Usage, vertex) == 0);
    assert!(offset_of!(Usage, params) == 4);
    assert!(offset_of!(Usage, small) == 8);
    assert!(offset_of!(Usage, large) == 12);
    assert!(size_of::<Streams>() == 8 && align_of::<Streams>() == 4);
    assert!(offset_of!(Streams, vertex_compact) == 0);
    assert!(offset_of!(Streams, params_compact) == 1);
    assert!(offset_of!(Streams, param_offset) == 4);
    assert!(size_of::<Placement>() == 8 && align_of::<Placement>() == 4);
    assert!(offset_of!(Placement, valid) == 0);
    assert!(offset_of!(Placement, large) == 1);
    assert!(offset_of!(Placement, compact) == 2);
    assert!(offset_of!(Placement, offset) == 4);
    assert!(size_of::<Reservation>() == 12 && align_of::<Reservation>() == 4);
    assert!(offset_of!(Reservation, small) == 0);
    assert!(offset_of!(Reservation, large) == 4);
    assert!(offset_of!(Reservation, total) == 8);
};
