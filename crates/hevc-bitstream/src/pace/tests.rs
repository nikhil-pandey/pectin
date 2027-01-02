//! Playback and discontinuity workloads. Check the complete state after each
//! operation, including history slots outside the current measurement window.

use super::{ALL, LEVELS, Pace, Picture};

#[derive(Default)]
struct CheckedPace {
    state: Pace,
}

impl CheckedPace {
    fn seen(&mut self, at: i64, level: u32) {
        let mut expected = self.state;
        let previous = (expected.next + 63) % 64;
        let last = expected.seen[previous as usize].at;
        if expected.count == 0 || !(last - 1_000_000..=last + 1_000_000).contains(&at) {
            expected.count = 0;
            expected.newest = at;
            expected.behind = 0;
        } else if at > expected.newest {
            expected.behind = (expected.behind + expected.newest - at).max(0);
            expected.newest = at;
        }
        expected.seen[expected.next as usize] = Picture {
            at,
            level: level.min(7) as u8,
        };
        expected.next = (expected.next + 1) % 64;
        expected.count = (expected.count + 1).min(64);

        self.state.seen(at, level);
        assert_eq!(self.state, expected);
    }

    fn took(&mut self, micros: u32) {
        let mut expected = self.state;
        let cost = micros.min(1_000_000);
        expected.cost = if expected.costs == 0 {
            cost
        } else {
            (7 * expected.cost).div_ceil(8) + cost / 8
        };
        expected.costs = (expected.costs + 1).min(8);
        expected.behind = (expected.behind + i64::from(cost)).min(800_000);

        self.state.took(micros);
        assert_eq!(self.state, expected);
    }

    // Recount each candidate layer directly from the pictures. The production
    // algorithm subtracts a histogram of discarded layers from the total.
    fn limit(&self, current: u8) -> u8 {
        let p = &self.state;
        if p.count < 32 || p.costs < 8 {
            return current;
        }
        let count = p.count - p.count % 16;
        let pictures = (64 + p.next - count..64 + p.next).map(|i| &p.seen[(i % 64) as usize]);
        let times = pictures.clone().map(|picture| picture.at);
        let span = times.clone().max().unwrap() - times.min().unwrap();
        if span == 0 {
            return current;
        }
        let budget = span as u64 * u64::from(count) / u64::from(count - 1);
        (1..=7)
            .rfind(|&candidate| {
                let wanted = pictures.clone().filter(|p| p.level <= candidate).count();
                let percent = if candidate <= current { 100 } else { 80 };
                wanted as u64 * u64::from(p.cost) * 100 <= budget * percent
            })
            .unwrap_or(0)
    }

    fn wants(&mut self, level: u32, key: bool, joins: bool, in_time: bool) -> bool {
        let mut expected = self.state;
        let mut highest = 7 - expected.dropped;
        let limit = if in_time { self.limit(highest) } else { 7 };
        let layer = level.min(7) as u8;
        if limit < highest {
            if expected.behind >= 400_000 {
                highest = limit;
            }
        } else if key {
            highest = limit;
        } else if joins && layer == highest + 1 && layer <= limit {
            highest = layer;
        }
        expected.dropped = 7 - highest;

        let wanted = self.state.wants(level, key, joins, in_time);
        assert_eq!(wanted, layer <= highest);
        assert_eq!(self.state, expected);
        wanted
    }
}

#[derive(Default)]
struct Stream {
    pace: CheckedPace,
    at: i64,
    skipped: [bool; LEVELS],
}

impl Stream {
    fn play(
        &mut self,
        seconds: u32,
        rate: u32,
        layers: u32,
        cost: u32,
        in_time: bool,
        joins: bool,
    ) -> f64 {
        let group = 1 << (layers - 1);
        let mut wanted = 0;
        for i in 0..seconds * rate {
            let mut level = 0;
            let mut interval = group;
            while i % interval != 0 {
                interval /= 2;
                level += 1;
            }
            let key = i % (rate * 2) == 0;
            self.pace.seen(self.at, level);
            let want = self.pace.wants(level, key, joins, in_time);
            if key {
                assert!(want);
                self.skipped.fill(false);
            }
            let level = level as usize;
            if joins {
                self.skipped[level] = false;
            }
            if want {
                // All layers this picture may reference must still be available.
                assert!(!self.skipped[..=level].contains(&true));
                wanted += 1;
                self.pace.took(cost);
            } else {
                self.skipped[level] = true;
            }
            self.at += i64::from(1_000_000 / rate);
        }
        f64::from(wanted) / f64::from(seconds)
    }
}

fn near(actual: f64, expected: f64) {
    assert!(
        (expected * 0.93..=expected * 1.07).contains(&actual),
        "wanted {actual} pictures per second, expected {expected}"
    );
}

#[test]
fn skips_only_whole_layers_when_time_is_short() {
    let mut stream = Stream::default();
    stream.play(2, 120, 4, 26_000, true, true);
    near(stream.play(10, 120, 4, 26_000, true, true), 30.0);
    assert_eq!(stream.pace.state.dropped, ALL - 1);
    stream.play(3, 120, 4, 5_000, true, true);
    near(stream.play(10, 120, 4, 5_000, true, true), 120.0);

    // Without join pictures the decoder can restore layers only at key pictures.
    stream.play(3, 120, 4, 26_000, true, false);
    near(stream.play(10, 120, 4, 26_000, true, false), 30.0);
    stream.play(4, 120, 4, 5_000, true, false);
    near(stream.play(10, 120, 4, 5_000, true, false), 120.0);

    stream.play(3, 120, 4, 26_000, true, true);
    stream.play(3, 120, 4, 26_000, false, true);
    near(stream.play(4, 120, 4, 26_000, false, true), 120.0);

    stream.pace = CheckedPace::default();
    stream.play(2, 60, 1, 30_000, true, true);
    near(stream.play(4, 60, 1, 30_000, true, true), 60.0);
    stream.pace = CheckedPace::default();
    stream.play(2, 60, 2, 12_000, true, true);
    near(stream.play(4, 60, 2, 12_000, true, true), 60.0);
    stream.play(1, 60, 2, 13_500, true, true);
    assert_eq!(stream.pace.state.dropped, 0);

    for jump in [60_000_000, -90_000_000] {
        stream.at += jump;
        stream.pace.seen(stream.at, 0);
        assert_eq!(stream.pace.state.count, 1);
    }
    stream.pace = CheckedPace::default();
    for _ in 0..200 {
        stream.pace.seen(0, 9);
        stream.pace.took(u32::MAX);
        assert!(stream.pace.wants(9, false, false, true));
    }
}

#[test]
fn history_wraps_repeated_timestamps_and_jump_thresholds() {
    let mut pace = CheckedPace::default();
    let levels = [0, 3, 2, 3, 1, 3, 2, 3];
    let jumps = [1_000_000, -1_000_000, 1_000_001, -1_000_001];
    let mut at = 0;
    for i in 0..4096 {
        let level = if i % 101 == 0 {
            u32::MAX
        } else {
            levels[i % 8]
        };
        if i % 512 == 0 {
            at += jumps[i / 512 % 4];
        } else if i % 17 != 0 {
            at += 8333;
        }
        pace.seen(at, level);
        if pace.wants(level, i % 240 == 0, i % 3 != 0, i % 127 != 0) {
            let cost = if i % 509 == 0 {
                u32::MAX
            } else if i / 256 % 2 != 0 {
                5003
            } else {
                26007
            };
            pace.took(cost);
        }
    }
}
