//! Layout assertions from native/dvfs_policy.hpp at be8add84.
#![forbid(unsafe_code)]

use super::reporting::{Readings, Schedule, Summary};
use super::{
    ArmReply, Load, OperatingPoint, Options, Params, Startup, State, Status, Table, V3dCheck,
};
use core::mem::{align_of, offset_of, size_of};

const _: () = {
    assert!(size_of::<Options>() == 40 && align_of::<Options>() == 4);
    assert!(offset_of!(Options, on) == 0 && offset_of!(Options, sample_ms) == 4);
    assert!(offset_of!(Options, up_percent) == 8 && offset_of!(Options, down_factor) == 12);
    assert!(offset_of!(Options, pmic_s) == 16 && offset_of!(Options, min_hz) == 20);
    assert!(offset_of!(Options, max_hz) == 24 && offset_of!(Options, current_hz) == 28);
    assert!(offset_of!(Options, tick_hz) == 32 && offset_of!(Options, cpus) == 36);
    assert!(size_of::<Status>() == 4);
    assert!(size_of::<Startup>() == 48 && align_of::<Startup>() == 8);
    assert!(offset_of!(Startup, tick_ns) == 0 && offset_of!(Startup, params) == 8);
    assert!(offset_of!(Startup, state) == 20 && offset_of!(Startup, cpus) == 28);
    assert!(offset_of!(Startup, sample_ms) == 32 && offset_of!(Startup, pmic_s) == 36);
    assert!(offset_of!(Startup, status) == 40);
    assert!(size_of::<ArmReply>() == 24 && align_of::<ArmReply>() == 8);
    assert!(offset_of!(ArmReply, failures) == 0 && offset_of!(ArmReply, consecutive) == 8);
    assert!(offset_of!(ArmReply, index) == 12 && offset_of!(ArmReply, changed) == 16);
    assert!(offset_of!(ArmReply, accepted) == 17 && offset_of!(ArmReply, log_failure) == 18);
    assert!(size_of::<V3dCheck>() == 3 && align_of::<V3dCheck>() == 1);
    assert!(offset_of!(V3dCheck, exact) == 0 && offset_of!(V3dCheck, restore) == 1);
    assert!(offset_of!(V3dCheck, satisfied) == 2);
    assert!(size_of::<Schedule>() == 40 && align_of::<Schedule>() == 8);
    assert!(offset_of!(Schedule, period_ns) == 0 && offset_of!(Schedule, next_pmic) == 8);
    assert!(offset_of!(Schedule, next_publish) == 16 && offset_of!(Schedule, next_summary) == 24);
    assert!(offset_of!(Schedule, sleep_ms) == 32 && offset_of!(Schedule, sample_rails) == 36);
    assert!(offset_of!(Schedule, publish) == 37 && offset_of!(Schedule, summarize) == 38);
    assert!(size_of::<Readings>() == 32 && align_of::<Readings>() == 8);
    assert!(offset_of!(Readings, core_uv) == 0 && offset_of!(Readings, core_ua) == 8);
    assert!(offset_of!(Readings, arm_hz) == 16 && offset_of!(Readings, measured_hz) == 20);
    assert!(offset_of!(Readings, milli_c) == 24 && offset_of!(Readings, paired) == 28);
    assert!(size_of::<Summary>() == 56 && align_of::<Summary>() == 8);
    assert!(offset_of!(Summary, average) == 0 && offset_of!(Summary, average_tenth) == 8);
    assert!(offset_of!(Summary, core_uv) == 16 && offset_of!(Summary, core_ua) == 24);
    assert!(offset_of!(Summary, arm_mhz) == 32 && offset_of!(Summary, measured_mhz) == 36);
    assert!(offset_of!(Summary, peak) == 40 && offset_of!(Summary, peak_tenth) == 44);
    assert!(offset_of!(Summary, degrees) == 48 && offset_of!(Summary, degree_tenth) == 52);
    assert!(size_of::<Table>() == 132 && align_of::<Table>() == 4 && offset_of!(Table, hz) == 4);
    assert!(size_of::<Params>() == 12 && align_of::<Params>() == 4);
    assert!(offset_of!(Params, down_factor) == 4 && offset_of!(Params, target_permille) == 8);
    assert!(
        size_of::<State>() == 8 && align_of::<State>() == 4 && offset_of!(State, rate_mult) == 4
    );
    assert!(size_of::<OperatingPoint>() == 8 && align_of::<OperatingPoint>() == 4);
    assert!(offset_of!(OperatingPoint, sram_mv) == 4);
    assert!(size_of::<Load>() == 64 && align_of::<Load>() == 8);
    assert!(offset_of!(Load, prev_idle) == 0 && offset_of!(Load, prev_sample_ns) == 32);
    assert!(offset_of!(Load, weighted) == 40 && offset_of!(Load, ms) == 48);
    assert!(offset_of!(Load, peak) == 56);
};
