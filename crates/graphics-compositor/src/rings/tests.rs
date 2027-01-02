//! Draw ring states and cache boundaries from tests/graphics/rings_parity.c at d3a24cc5.
use super::{Reservation, Usage, cache_capacity};

// Values from the original mfws.c fixture, independent of the planner.
const VERTICES: u32 = 512 << 10;
const PARAMS: u32 = 148 << 10;
const STRIDE: u32 = 1024;
const SMALL: u32 = 1 << 20;
const CUTOFF: u32 = 256 << 10;
const LARGE: u32 = 10 << 20;
const PARAM_START: u32 = 2048;
const UPLOAD_START: u32 = 6144;
const PAGE: u32 = 16384;
const NEEDS: [u32; 11] = [
    0,
    1,
    1024,
    10240,
    10241,
    CUTOFF,
    CUTOFF + 1,
    SMALL,
    SMALL + 1,
    LARGE - 1,
    LARGE,
];

impl Reservation {
    pub(crate) fn amounts(self) -> (u32, u32, u32) {
        (self.small, self.large, self.total)
    }
}

fn reservations(used: Usage) {
    for first in NEEDS {
        for pack_small in [false, true] {
            let plan = used.placement(first, pack_small);
            let large = !pack_small && first > CUTOFF;
            let (start, capacity) = if large {
                (used.large, LARGE)
            } else {
                (used.small, SMALL)
            };
            let end = start + first;
            let valid = first != 0 && end <= capacity;
            assert_eq!(plan.valid, valid);
            if valid {
                let compact = !large && end <= PAGE - UPLOAD_START;
                assert_eq!(plan.large, large);
                assert_eq!(plan.compact, compact);
                assert_eq!(plan.offset, start + if compact { UPLOAD_START } else { 0 });
            }
        }
        for second in NEEDS {
            for hits in 0..4 {
                let mut reservation = Reservation::default();
                let mut small = 0;
                let mut large = 0;
                for (index, bytes) in [first, second].into_iter().enumerate() {
                    let hit = hits & (1 << index) != 0;
                    reservation = reservation.add(bytes, hit);
                    if !hit {
                        if bytes > CUTOFF {
                            large += bytes;
                        } else {
                            small += bytes;
                        }
                    }
                }
                let total = first + second;
                assert_eq!(reservation.small, small);
                assert_eq!(reservation.large, large);
                assert_eq!(reservation.total, total);
                assert_eq!(reservation.fits(), small <= SMALL && large <= LARGE);
                assert_eq!(
                    reservation.pack_small(used.small),
                    total <= SMALL - used.small
                );
                for foreign in [38, 39] {
                    let full = used.vertex + 120 > VERTICES
                        || used.params + STRIDE > PARAMS
                        || used.small + small > SMALL
                        || used.large + large > LARGE
                        || foreign + 2 > 40;
                    assert_eq!(used.full(reservation, 120, STRIDE, foreign), full);
                }
            }
        }
    }
}

#[test]
fn stream_usage_and_reservations() {
    for vertex in [0, 1928, 1929, 2048, VERTICES - 120, VERTICES] {
        for params in [0, 1024, 2048, 3072, 4096, PARAMS - 1024, PARAMS] {
            for small in [0, 1, 10239, 10240, 10241, SMALL - 1, SMALL] {
                for large in [0, LARGE / 2, LARGE - 1, LARGE] {
                    let used = Usage::new((vertex, params), small, large);
                    let compact_used = match (small, params) {
                        (0, 0) => vertex.min(PARAM_START),
                        (0, _) => (PARAM_START + params).min(UPLOAD_START),
                        _ => (UPLOAD_START + small).min(PAGE),
                    };
                    assert_eq!(used.compact_used(), compact_used);
                    for bytes in [1024, 2048, 3072] {
                        let plan = used.streams(120, bytes);
                        let compact = params + bytes <= UPLOAD_START - PARAM_START;
                        assert_eq!(plan.vertex_compact, vertex + 120 <= PARAM_START);
                        assert_eq!(plan.params_compact, compact);
                        assert_eq!(
                            plan.param_offset,
                            params + if compact { PARAM_START } else { 0 }
                        );
                    }
                    reservations(used);
                }
            }
        }
    }
}

#[test]
fn cache_capacity_boundaries() {
    const STEP: u32 = 4 << 20;
    const LAST: u32 = 64 << 20;
    for boundary in (0..=LAST).step_by(STEP as usize) {
        let bytes = u64::from(boundary);
        // Unsigned subtraction at the first boundary also checks UINT64_MAX.
        assert_eq!(cache_capacity(bytes.wrapping_sub(1)), boundary);
        assert_eq!(cache_capacity(bytes), boundary);
        let next = if boundary == LAST { 0 } else { boundary + STEP };
        assert_eq!(cache_capacity(bytes + 1), next);
    }
}
