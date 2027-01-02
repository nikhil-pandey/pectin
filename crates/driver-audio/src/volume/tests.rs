// SPDX-License-Identifier: MIT
//! Volume workload from tests/drivers/volume_test.cpp at 8b9bac3b.
use super::{MAX_LEVEL, UNITY, approach, gain, to_pcm};

fn expected(value: f32, gain: u32, full: i32) -> i32 {
    let full = f64::from(full);
    let sample = (f64::from(value) * f64::from(gain) / 65536.0 * full).round();
    sample.clamp(-full, full - 1.0) as i32
}

#[test]
fn volume_steps_ramp_and_pcm_rounding() {
    assert_eq!(gain(0), 0);
    assert_eq!(gain(MAX_LEVEL), UNITY);
    for level in 1..=MAX_LEVEL {
        let exact = 65536.0 * 10_f64.powf(f64::from(level - MAX_LEVEL) / 40.0);
        assert!((f64::from(gain(level)) - exact).abs() <= 0.51);
        assert!(gain(level) > gain(level - 1));
    }

    let mut applied = UNITY;
    for _ in 0..256 {
        assert_ne!(applied, 0);
        applied = approach(applied, 0);
    }
    assert_eq!(applied, 0);
    for _ in 0..4 {
        assert_ne!(applied, 1000);
        applied = approach(applied, 1000);
    }
    assert_eq!(applied, 1000);
    assert_eq!(approach(1000, 1000), 1000);

    for bits in [16, 20, 24] {
        let full = 1_i32 << (bits - 1);
        let convert = |value: f32, level| to_pcm(value.to_bits(), level, bits);
        let step = if bits == 16 { 1 } else { 7 };
        for sample in (-full..full).step_by(step) {
            assert_eq!(convert(sample as f32 / full as f32, UNITY), sample);
        }

        let gains = [0, 1, 60, 126, 127].map(gain);
        let mut random = 1_u32;
        for i in 0..2_000_000 {
            random = random.wrapping_mul(1664525).wrapping_add(1013904223);
            let value = random as i32 as f32 * 2_f32.powi(-30 - i % 28);
            for level in gains {
                assert_eq!(convert(value, level), expected(value, level, full));
            }
        }
        for level in [UNITY, gain(1)] {
            assert_eq!(convert(f32::INFINITY, level), full - 1);
            assert_eq!(convert(f32::NEG_INFINITY, level), -full);
            assert_eq!(convert(1e30, level), full - 1);
            assert_eq!(convert(1e-30, level), 0);
            assert_eq!(convert(f32::NAN, level), 0);
            assert_eq!(convert(-0.0, level), 0);
        }
        assert_eq!(convert(f32::INFINITY, 0), 0);
    }
}
