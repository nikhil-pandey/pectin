//! Skip whole temporal layers to keep the remaining pictures evenly spaced.

#![forbid(unsafe_code)]

use core::mem::{align_of, offset_of, size_of};

// The contexts archive sets cfg(test) for the native CABAC workload only.
#[cfg(all(test, feature = "library"))]
mod tests;

const LEVELS: usize = 8;
const ALL: u8 = LEVELS as u8 - 1;
const WINDOW: u32 = 64;

// Measure whole groups so each temporal layer has its usual share.
const GROUP: u32 = 16;
const ENOUGH: u32 = 2 * GROUP;
const COSTS: u32 = 8;
const JUMP: u32 = 1_000_000;
const LATE: i64 = 400_000;
const RISE: u64 = 80; // Percent of available time allowed when restoring a layer.

#[repr(C)]
struct Picture {
    at: i64,
    level: u8,
}

#[repr(C)]
pub struct Pace {
    seen: [Picture; WINDOW as usize],
    count: u32,
    next: u32,
    cost: u32,
    costs: u32,
    newest: i64,
    behind: i64,
    dropped: u8,
}

// Match the C layout in media/hevc/src/pace.h on all supported hosts.
const _: () = {
    assert!(size_of::<Picture>() == 16);
    assert!(align_of::<Picture>() == 8);
    assert!(offset_of!(Picture, at) == 0);
    assert!(offset_of!(Picture, level) == 8);
    assert!(size_of::<Pace>() == 1064);
    assert!(align_of::<Pace>() == 8);
    assert!(offset_of!(Pace, seen) == 0);
    assert!(offset_of!(Pace, count) == 1024);
    assert!(offset_of!(Pace, next) == 1028);
    assert!(offset_of!(Pace, cost) == 1032);
    assert!(offset_of!(Pace, costs) == 1036);
    assert!(offset_of!(Pace, newest) == 1040);
    assert!(offset_of!(Pace, behind) == 1048);
    assert!(offset_of!(Pace, dropped) == 1056);
};

#[cfg(feature = "library")]
impl Default for Pace {
    fn default() -> Self {
        Self {
            seen: [const { Picture { at: 0, level: 0 } }; WINDOW as usize],
            count: 0,
            next: 0,
            cost: 0,
            costs: 0,
            newest: 0,
            behind: 0,
            dropped: 0,
        }
    }
}

impl Pace {
    #[cfg(feature = "library")]
    pub fn highest_layer(&self) -> u8 {
        ALL - self.dropped
    }

    fn recent(&self, offset: u32) -> &Picture {
        let index = (self.next + WINDOW - 1 - offset) % WINDOW;
        &self.seen[index as usize]
    }

    /// Record the presentation time in microseconds, including skipped pictures.
    pub fn seen(&mut self, at: i64, level: u32) {
        if self.count != 0 && at.abs_diff(self.recent(0).at) > u64::from(JUMP) {
            self.count = 0;
        }
        if self.count == 0 {
            self.newest = at;
            self.behind = 0;
        } else if at > self.newest {
            self.behind = (self.behind - (at - self.newest)).max(0);
            self.newest = at;
        }

        // Keep the ring and layer bounds visible to the compiler across FFI calls.
        // Otherwise the Metal bundle pulls in Rust's bounds-panic runtime.
        self.seen[(self.next % WINDOW) as usize] = Picture {
            at,
            level: level.min(u32::from(ALL)) as u8,
        };
        self.next = (self.next + 1) % WINDOW;
        self.count = (self.count + 1).min(WINDOW);
    }

    /// Record the time spent decoding a picture, in microseconds.
    pub fn took(&mut self, us: u32) {
        let us = us.min(JUMP);
        self.cost = if self.costs == 0 {
            us
        } else {
            // Round each term separately, as in pace.c.
            self.cost - self.cost / 8 + us / 8
        };
        self.costs = (self.costs + 1).min(COSTS);
        self.behind = (self.behind + i64::from(us)).min(2 * LATE);
    }

    fn affordable(&self) -> u8 {
        let current = ALL - self.dropped;
        if self.count < ENOUGH || self.costs < COSTS {
            return current;
        }

        let count = self.count / GROUP * GROUP;
        let mut pictures = [0_u32; LEVELS];
        let mut first = i64::MAX;
        let mut last = i64::MIN;
        for offset in 0..count {
            let picture = self.recent(offset);
            first = first.min(picture.at);
            last = last.max(picture.at);
            pictures[usize::from(picture.level.min(ALL))] += 1;
        }

        // The timestamps span count - 1 intervals. Budget for count pictures.
        let time = last.abs_diff(first) * u64::from(count) / u64::from(count - 1);
        if time == 0 {
            return current;
        }
        let mut total = count;
        for level in (1..=ALL).rev() {
            let percent = if level > current { RISE } else { 100 };
            if u64::from(total) * u64::from(self.cost) * 100 <= time * percent {
                return level;
            }
            total -= pictures[usize::from(level)];
        }
        0
    }

    pub fn wants(&mut self, level: u32, key: bool, joins: bool, in_time: bool) -> bool {
        let level = level.min(u32::from(ALL)) as u8;
        let current = ALL - self.dropped;
        let best = if in_time { self.affordable() } else { ALL };
        let switch = if best < current {
            self.behind >= LATE
        } else {
            key
        };
        if switch {
            self.dropped = ALL - best;
        } else if joins && level == current + 1 && level <= best {
            self.dropped -= 1;
        }
        level <= ALL - self.dropped
    }
}
