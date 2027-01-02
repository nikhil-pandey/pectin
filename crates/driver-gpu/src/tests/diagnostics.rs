//! Host-only V3D diagnostics from drivers/gpu/diagnostics.hpp and
//! tests/drivers/gpu_host_test.cpp at ed9a47f7.
#![forbid(unsafe_code)]

const REPETITIONS: u32 = 8;

#[derive(Default)]
struct Timing {
    first_us: u64,
    series_us: u64,
    started: bool,
    complete: bool,
}

// Warm up once, then time eight submissions. Only the compute counter
// requires the first dispatch to report a nonzero duration.
fn measure(
    mut submit: impl FnMut(Option<&mut u64>) -> bool,
    mut clock: impl FnMut() -> u64,
    require_duration: bool,
) -> Timing {
    let mut result = Timing::default();
    if !submit(Some(&mut result.first_us)) || (require_duration && result.first_us == 0) {
        return result;
    }
    result.started = true;
    let start = clock();
    let mut finished = 0;
    while finished < REPETITIONS && submit(None) {
        finished += 1;
    }
    result.series_us = clock().wrapping_sub(start);
    result.complete = finished == REPETITIONS;
    result
}

#[test]
fn timing() {
    for fail in 0..=9 {
        let mut calls = 0;
        let mut stamps = 0;
        let submit = |duration: Option<&mut u64>| {
            assert_eq!(duration.is_some(), calls == 0);
            if let Some(duration) = duration {
                *duration = 31;
            }
            let ok = calls != fail;
            calls += 1;
            ok
        };
        let clock = |stamps: &mut u64| {
            *stamps += 1;
            *stamps * 32
        };
        let result = measure(submit, || clock(&mut stamps), true);
        assert_eq!(result.started, fail > 0);
        assert_eq!(result.complete, fail == 9);
        assert_eq!(result.first_us, 31);
        assert_eq!(result.series_us, if fail == 0 { 0 } else { 32 });
        assert_eq!(calls, (fail + 1).min(9));
        assert_eq!(stamps, if fail == 0 { 0 } else { 2 });
        assert!(!measure(|_| true, || clock(&mut stamps), true).started);
        assert!(measure(|_| true, || clock(&mut stamps), false).complete);
    }
}

mod copy {
    use super::REPETITIONS;

    const WIDTH: u32 = 1024;
    const HEIGHT: u32 = 768;
    pub const PIXELS: usize = (WIDTH * HEIGHT) as usize;

    pub fn prepare(from: &mut [u32], to: &mut [u32]) {
        let mut pattern = 0u32;
        for i in 0..PIXELS {
            from[i] = pattern ^ 0xff00_0000;
            to[i] = 0xdead_beef;
            pattern = pattern.wrapping_add(2_654_435_761);
        }
    }

    pub fn mismatches(from: &[u32], to: &[u32]) -> usize {
        (0..PIXELS).filter(|&i| from[i] != to[i]).count()
    }

    // PectinTfuJob in drivers/gpu/jobs.h, raster input and RGBA8UI.
    pub const fn request(from: u32, to: u32) -> [u32; 12] {
        let mut words = [0; 12];
        words[0] = 101 << 16;
        words[1] = from;
        words[2] = WIDTH;
        words[5] = to;
        words[6] = (HEIGHT << 16) | WIDTH;
        words[7] = WIDTH << 16;
        words
    }

    pub const fn megabytes_per_second(us: u64) -> u32 {
        let bytes = (PIXELS * size_of::<u32>()) as u64;
        match (bytes * 2 * REPETITIONS as u64).checked_div(us) {
            Some(rate) => rate as u32,
            None => 0,
        }
    }
}

#[test]
fn transfer() {
    let mut src = std::vec![0u32; copy::PIXELS];
    let mut dst = std::vec![0u32; copy::PIXELS];
    copy::prepare(&mut src, &mut dst);
    for i in 0..copy::PIXELS {
        assert_eq!(src[i], 0xff00_0000 ^ (i as u32).wrapping_mul(2_654_435_761));
        assert_eq!(dst[i], 0xdead_beef);
    }
    dst.copy_from_slice(&src);
    assert_eq!(copy::mismatches(&src, &dst), 0);
    dst[1] = dst[1].wrapping_add(1);
    dst[copy::PIXELS - 1] = dst[copy::PIXELS - 1].wrapping_add(1);
    assert_eq!(copy::mismatches(&src, &dst), 2);
    const JOB: [u32; 12] = copy::request(0x10000, 0x20000);
    assert_eq!(
        JOB,
        [
            0x650000, 65536, 1024, 0, 0, 131072, 0x03000400, 0x4000000, 0, 0, 0, 0
        ]
    );
    const { assert!(copy::megabytes_per_second(1024) == 49152) }
}

mod compute {
    use super::REPETITIONS;

    const GROUPS: u32 = 1024;
    const BATCHES: u32 = 16;
    const LANES: u32 = 16;
    const INSTRUCTIONS: usize = 512;
    pub const WORDS: usize = INSTRUCTIONS + 6;

    // Dual issue on V3D 7.1. Disjoint register pairs repeat every fourth instruction.
    const fn arithmetic(bank: u64) -> u64 {
        let a = bank * 4;
        let c = a + 2;
        let add = (5 << 24) | (a << 32) | (a << 6) | (a + 1);
        let mul = (21 << 58) | (c << 38) | (c << 18) | ((c + 1) << 12);
        add | mul
    }

    pub fn prepare(program: &mut [u64; WORDS]) {
        const NOP: u64 = 0x3800_0000_bb03_f000;
        const THREAD_SWITCH: u64 = 1 << 53;
        let (groups, _) = program[..INSTRUCTIONS].as_chunks_mut::<4>();
        for group in groups {
            for (bank, word) in group.iter_mut().enumerate() {
                *word = arithmetic(bank as u64);
            }
        }
        for (i, word) in program[INSTRUCTIONS..].iter_mut().enumerate() {
            *word = NOP | if i < 2 { THREAD_SWITCH } else { 0 };
        }
    }

    // PectinCsdJob contains seven configuration words followed by CFG7.
    pub const fn request(revision: u32, code: u32, uniforms: u32) -> [u32; 8] {
        let schedule = (1 << 26) | (15 << 20) | ((BATCHES - 1) << 12) | (1 << 8);
        let count = GROUPS * BATCHES - (revision < 6) as u32;
        [
            GROUPS << 16,
            1 << 16,
            1 << 16,
            schedule,
            count,
            code | 6,
            uniforms,
            0,
        ]
    }

    pub struct Rate {
        pub measured: u32,
        pub peak: u64,
    }

    impl Rate {
        pub const fn plausible(self) -> bool {
            self.peak == 0 || self.measured as u64 <= self.peak
        }
    }

    // Tenths of a GFLOP/s. The four-wide ALU executes a batch in four cycles.
    pub const fn rate(us: u64, qpus: u32, hz: u32) -> Rate {
        let operations = REPETITIONS as u64
            * GROUPS as u64
            * BATCHES as u64
            * LANES as u64
            * INSTRUCTIONS as u64
            * 2;
        let measured = match (operations / 100).checked_div(us) {
            Some(rate) => rate as u32,
            None => 0,
        };
        Rate {
            measured,
            peak: qpus as u64 * 8 * (hz / 1_000_000) as u64 / 100,
        }
    }
}

#[test]
fn dispatch() {
    let mut program = [0; compute::WORDS];
    compute::prepare(&mut program);
    let banks = [
        0x5400_0080_0508_3001,
        0x5400_0184_0518_7105,
        0x5400_0288_0528_b209,
        0x5400_038c_0538_f30d,
    ];
    for i in 0..512 {
        assert_eq!(program[i], banks[i % 4]);
    }
    assert_eq!(&program[512..514], &[0x3820_0000_bb03_f000; 2]);
    assert_eq!(&program[514..518], &[0x3800_0000_bb03_f000; 4]);
    const JOB: [u32; 8] = compute::request(7, 0x10000, 0x20000);
    assert_eq!(
        JOB,
        [0x4000000, 65536, 65536, 0x4f0f100, 16384, 65542, 131072, 0]
    );
    const {
        assert!(compute::request(5, 0, 0)[4] == 16383);
        assert!(compute::rate(0, 16, 0).measured == 0);
        assert!(compute::rate(32768, 16, 800_000_000).measured == 655);
        assert!(compute::rate(32768, 16, 800_000_000).peak == 1024);
        assert!(!compute::rate(1, 16, 800_000_000).plausible());
        assert!(compute::rate(1, 16, 0).plausible());
    }
}
