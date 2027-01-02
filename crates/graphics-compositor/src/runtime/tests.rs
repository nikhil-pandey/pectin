//! Switch parsing, GPU retry timing and statistics from runtime_parity.c at ac4c0415.
use super::{HeldClear, Path, Recovery, Status, Switches};
use core::cell::Cell;
use std::sync::Mutex;

// The native workloads ran in separate processes. Serialize the cases
// that inspect backend availability or increment the shared counters.
pub(crate) static BACKEND: Mutex<()> = Mutex::new(());

pub(crate) fn draw_counts() -> (u64, u64) {
    let stats = super::statistics();
    (stats.draws, stats.tris)
}

#[cfg(native_compositor_unit)]
pub(crate) fn clear_counts() -> (u64, u64) {
    let stats = super::statistics();
    (stats.draws, stats.hw_clears)
}

pub(crate) fn save_counters() -> impl Drop {
    struct Saved(super::Statistics);
    impl Drop for Saved {
        fn drop(&mut self) {
            super::backend_ready(true);
            super::CLEARS.store(self.0.hw_clears, super::Relaxed);
            super::DRAWS.store(self.0.draws, super::Relaxed);
            super::TRIANGLES.store(self.0.tris, super::Relaxed);
            super::FAILURES.store(self.0.failures, super::Relaxed);
        }
    }
    Saved(super::statistics())
}

pub(crate) fn fused() -> u64 {
    super::statistics().fused_encs
}

pub(crate) fn restore_backend(fused: u64) {
    super::backend_ready(true);
    super::FUSED.store(fused, super::Relaxed);
}

const SECOND: u64 = 1_000_000_000;

#[test]
fn diagnostic_switch_edges_and_refresh() {
    let mut cache = Switches {
        next: 0,
        bytes: [0; 256],
    };
    let mut file = [0; 256];
    let reads = Cell::new(0);
    let read = |dst: &mut [u8], bytes: &[u8; 256]| {
        assert_eq!(dst.len(), 255);
        reads.set(reads.get() + 1);
        dst.copy_from_slice(&bytes[..255]);
    };
    let edges = [
        "", " ", ",", "\n", "\t", "\r", "x", "/", "\r\n", "\x0b", "park",
    ];
    for left in edges {
        for right in edges {
            let text = std::format!("{left}park{right}\0");
            file[..text.len()].copy_from_slice(text.as_bytes());
            // A carriage return may terminate a word but cannot introduce one.
            let expected = matches!(left, "" | " " | "," | "\n" | "\t" | "\r\n")
                && matches!(right, "" | " " | "," | "\n" | "\t" | "\r" | "\r\n");
            let start = cache.next;
            let before = reads.get();
            assert_eq!(
                cache.off(start, b"park", |dst| read(dst, &file)),
                expected,
                "{text:?}"
            );
            assert_eq!(cache.next, start + SECOND / 2);
            assert_eq!(reads.get(), before + 1);
            if expected {
                file[0] = 0;
            } else {
                file[..5].copy_from_slice(b"park\0");
            }
            assert_eq!(
                cache.off(cache.next - 1, b"park", |dst| read(dst, &file)),
                expected
            );
            assert_eq!(reads.get(), before + 1);
        }
    }
    file.fill(b' ');
    file[251..].copy_from_slice(b"parkX");
    assert!(cache.off(cache.next, b"park", |dst| read(dst, &file)));
    file[..12].copy_from_slice(b"onepass\0park");
    assert!(cache.off(cache.next, b"onepass", |dst| read(dst, &file)));
    assert!(!cache.off(cache.next - 1, b"park", |dst| read(dst, &file)));
    let words = b"onepasses,copytrim\tblurtmu\nclearfold\r\n\0";
    file[..words.len()].copy_from_slice(words);
    assert!(!cache.off(u64::MAX, b"onepass", |dst| read(dst, &file)));
    assert_eq!(cache.next, SECOND / 2 - 1);
    for word in [b"copytrim".as_slice(), b"blurtmu", b"clearfold"] {
        assert!(cache.off(0, word, |dst| read(dst, &file)));
    }
}

fn check_recovery() {
    // A burst pauses on its fourth failure. The original thirteen-failure
    // sequence crosses the cap, then the eleven-second gap starts it over.
    const DELAYS: [u64; 13] = [0, 0, 0, 1, 2, 4, 8, 16, 32, 60, 60, 60, 60];
    const NEXT: [u64; 13] = [1, 1, 1, 2, 4, 8, 16, 32, 60, 60, 60, 60, 60];
    let mut recovery = Recovery::fresh();
    let first = Cell::new(b'0');
    let now = Cell::new(0);
    let queries = Cell::new(0);
    let samples = Cell::new(0);
    let environment = || {
        queries.set(queries.get() + 1);
        first.get()
    };
    let clock = || {
        samples.set(samples.get() + 1);
        now.get()
    };
    let probe = || super::probe(environment, clock);
    assert!(matches!(probe(), Path::Off));
    first.set(b'1');
    assert!(matches!(probe(), Path::Off));
    assert_eq!((queries.get(), samples.get()), (1, 0));
    assert!(!super::dead());
    super::force_backend();
    assert!(matches!(probe(), Path::On));
    super::backend_ready(false);
    assert!(super::dead() && matches!(probe(), Path::Off));
    super::backend_ready(true);

    now.set(100 * SECOND);
    for i in 1..=40 {
        let index = (i - 1) % 13;
        let delay = DELAYS[index];
        let mut held = HeldClear {
            active: true,
            generation: 0,
            handle: 0,
            color: [0.0; 4],
        };
        let failure = super::failure(&mut recovery, &mut held, now.get());
        assert_eq!((failure.number, failure.seconds), (i as u64, delay));
        assert_eq!(held.active, delay == 0);
        assert_eq!(super::dead(), delay != 0);
        assert_eq!(recovery.last_failure, now.get());
        assert_eq!(recovery.delay, delay * SECOND);
        assert_eq!(
            recovery.pause_state(),
            (NEXT[index] * SECOND, (index as u32 + 1).min(3))
        );
        let before = samples.get();
        if delay != 0 {
            let resume = now.get() + delay * SECOND;
            now.set(resume - 1);
            assert!(matches!(probe(), Path::Off));
            assert!(!super::resume(&mut recovery, clock));
            now.set(resume);
            assert!(matches!(probe(), Path::CheckResume));
            now.set(resume + 7);
            assert!(super::resume(&mut recovery, clock) && !super::dead());
            assert!(!super::resume(&mut recovery, clock));
            assert_eq!(samples.get(), before + 4);
            assert_eq!(recovery.last_failure, resume);
        } else {
            assert!(!super::resume(&mut recovery, clock));
            assert_eq!(samples.get(), before);
        }
        assert!(matches!(probe(), Path::On));
        assert_eq!(queries.get(), 1);
        if i % 13 == 0 {
            now.set(now.get() + 11 * SECOND);
        }
    }
}

// These operations share process-wide availability and counters. Keep the
// original recovery and accounting order in one test, including the 40 failures.
#[test]
fn recovery_and_statistics() {
    let _lock = BACKEND.lock().unwrap();
    check_recovery();
    let (mut tris, mut wait, mut total) = (0, 0, 0);
    for i in 0u64..128 {
        let clear = i % 5 == 0;
        let vertices = if clear { 0 } else { i * 17 };
        super::drawn(vertices as u32, clear);
        tris += vertices / 3;
        assert_eq!(super::log_decline(), if i < 32 { i as u32 + 1 } else { 0 });
        if i % 9 == 0 {
            super::declined();
        }
        let status = Status {
            work: false,
            fused: i & 1 != 0,
            pending: i & 2 != 0,
            nowait: false,
        };
        assert_eq!(super::end_encoding(status), i & 2 != 0);
        let waiting = i % 3 == 0;
        super::elapsed(u64::MAX - i, i * 167, waiting);
        let duration = i * 168 + 1;
        total += duration;
        if waiting {
            wait += duration;
        }

        let stats = super::statistics();
        assert_eq!(stats.draws, i + 1);
        assert_eq!(stats.hw_clears, i / 5 + 1);
        assert_eq!(stats.declined, i / 9 + 1);
        assert_eq!(stats.failures, 40);
        assert_eq!(stats.tris, tris);
        assert_eq!(stats.fused_encs, i.div_ceil(2));
        assert_eq!(stats.timing.total, total);
        assert_eq!(stats.timing.wait, wait);
        assert_eq!(stats.timing.submission, total - wait);
        assert_eq!(stats.timing.batches, i - i / 3);
    }
}
