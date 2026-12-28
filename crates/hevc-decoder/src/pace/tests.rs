//! The playback workload from tests/hevc/pace.c.

use super::{ALL, LEVELS, Pace};

#[derive(Default)]
struct Stream {
    pace: Pace,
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
    assert_eq!(stream.pace.dropped, ALL - 1);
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

    stream.pace = Pace::default();
    stream.play(2, 60, 1, 30_000, true, true);
    near(stream.play(4, 60, 1, 30_000, true, true), 60.0);
    stream.pace = Pace::default();
    stream.play(2, 60, 2, 12_000, true, true);
    near(stream.play(4, 60, 2, 12_000, true, true), 60.0);
    stream.play(1, 60, 2, 13_500, true, true);
    assert_eq!(stream.pace.dropped, 0);

    for jump in [60_000_000, -90_000_000] {
        stream.at += jump;
        stream.pace.seen(stream.at, 0);
        assert_eq!(stream.pace.count, 1);
    }
    stream.pace = Pace::default();
    for _ in 0..200 {
        stream.pace.seen(0, 9);
        stream.pace.took(u32::MAX);
        assert!(stream.pace.wants(9, false, false, true));
    }
}
