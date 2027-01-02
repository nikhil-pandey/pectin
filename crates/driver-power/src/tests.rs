//! Governor and rail cases from tests/drivers/cpu_dvfs_host_test.cpp at 93653ac9.
#![forbid(unsafe_code)]

use crate::dvfs::{
    Load, MAX_CPUS, MAX_LEVELS, Options, Params, State, Table, ack_accepted, ack_exact, check_v3d,
    load_permille,
};
use crate::pmic::{self, Reading};
use crate::pmic_ffi;
use core::mem::{align_of, offset_of, size_of};
use pectin_platform_mailbox_channel::Simulated;

// Match the original per-channel record even though the mailbox now
// transfers a whole array of rails through the native boundary.
const _: () = {
    assert!(size_of::<Reading>() == 12 && align_of::<Reading>() == 4);
    assert!(offset_of!(Reading, uv) == 0 && offset_of!(Reading, ua) == 4);
    assert!(offset_of!(Reading, voltage) == 8 && offset_of!(Reading, current) == 9);
};

pub(crate) fn mhz(value: u32) -> u32 {
    value * 1_000_000
}

pub(crate) fn pi5_table() -> Table {
    let mut table = Table {
        count: 0,
        hz: [0; MAX_LEVELS],
    };
    table.build(mhz(1500), mhz(2400));
    table
}

// The old native fixture also sent each range through the driver's startup
// operation. Check that its table and default parameters match the policy.
fn build(table: &mut Table, min_hz: u32, max_hz: u32) {
    table.build(min_hz, max_hz);
    let mut boot = Table {
        count: 0,
        hz: [0; MAX_LEVELS],
    };
    let startup = boot.start(Options {
        on: 0,
        sample_ms: 0,
        up_percent: 50,
        down_factor: 50,
        pmic_s: 0,
        min_hz,
        max_hz,
        current_hz: 0,
        tick_hz: 0,
        cpus: 0,
    });
    assert_eq!(boot.count, table.count);
    assert_eq!(boot.hz, table.hz);
    assert_eq!(startup.params.up_permille, 500);
    assert_eq!(startup.params.down_factor, 50);
    assert_eq!(startup.params.target_permille, 400);
}

fn defaults() -> Params {
    Params::new(500, 50)
}

fn state(idx: u32) -> State {
    State { idx, rate_mult: 1 }
}

#[test]
fn frequency_table() {
    let table = pi5_table();
    assert_eq!(table.count, 10);
    for i in 0..table.count {
        assert_eq!(table.hz[i as usize], mhz(1500 + 100 * i));
    }

    let mut other = pi5_table();
    build(&mut other, mhz(1500), mhz(2400));
    build(&mut other, mhz(1500), mhz(2450));
    assert_eq!(other.count, 11);
    assert_eq!(&other.hz[9..11], &[mhz(2400), mhz(2450)]);
    build(&mut other, 0, mhz(2400));
    assert_eq!((other.count, other.hz[0]), (1, mhz(2400)));
    build(&mut other, mhz(2400), mhz(1500));
    assert_eq!((other.count, other.hz[0]), (1, mhz(1500)));
    build(&mut other, mhz(1500), 0);
    assert_eq!(other.count, 0);
    build(&mut other, mhz(100), u32::MAX);
    assert_eq!(other.count as usize, MAX_LEVELS);
    assert_eq!(other.hz[MAX_LEVELS - 1], u32::MAX);
    assert!(other.hz.windows(2).all(|pair| pair[0] < pair[1]));

    for (cap, index) in [(0, 9), (2400, 9), (2399, 8), (1000, 0)] {
        assert_eq!(table.cap_index(mhz(cap)), index);
    }
    for (rate, index) in [(1549, 0), (1550, 1), (2200, 7)] {
        assert_eq!(table.nearest_index(mhz(rate).into()), index);
    }
    assert_eq!(table.nearest_index(9_999_000_000), 9);
}

#[test]
fn idle_tick_load() {
    // Exercise both the tick calculation and the governor's one-core window.
    let check = |previous, now, tick, elapsed, expected| {
        assert_eq!(load_permille(previous, now, tick, elapsed), expected);
        let mut history = Load {
            prev_idle: [0; MAX_CPUS],
            prev_sample_ns: 0,
            weighted: 0,
            ms: 0,
            peak: 0,
        };
        history.prev_idle[0] = previous;
        let mut idle = [0; MAX_CPUS];
        idle[0] = now;
        assert_eq!(history.sample(elapsed, tick, &idle, 1, 1), expected);
    };
    let tick = 10_000_000;
    let window = 100_000_000;
    for (now, load) in [(110, 0), (105, 500), (100, 1000), (112, 0)] {
        check(100, now, tick, window, load);
    }
    check(0xffff_fffb, 3, tick, window, 200);
    check(0, 5, tick, 0, 0);
    check(0, 5, 0, window, 0);
    check(0, u32::MAX, tick, 1, 0);
}

#[test]
fn boost_and_hold() {
    let table = pi5_table();
    let mut clock = state(0);
    for _ in 0..20 {
        assert_eq!(table.evaluate(defaults(), &mut clock, 50, 0), 0);
    }
    assert_eq!(clock.rate_mult, 1);
    clock.idx = table.evaluate(defaults(), &mut clock, 501, 0);
    assert_eq!((clock.idx, clock.rate_mult), (9, 50));
    assert_ne!(table.evaluate(defaults(), &mut state(0), 500, 0), 9);
    assert_eq!(table.evaluate(defaults(), &mut clock, 900, 0), 9);
    assert_eq!(clock.rate_mult, 50);
    assert_eq!(table.evaluate(defaults(), &mut clock, 0, 0), 0);
    assert_eq!(clock.rate_mult, 1);
}

#[test]
fn proportional_and_hysteresis() {
    let table = pi5_table();
    assert_eq!(defaults().target_permille, 400);
    let mut clock = state(0);
    for (load, expected) in [(426, 0), (427, 1), (500, 4), (501, 9)] {
        assert_eq!(table.evaluate(defaults(), &mut clock, load, 0), expected);
    }
    for load in 378..=422 {
        assert_eq!(table.evaluate(defaults(), &mut state(3), load, 0), 3);
    }
    for (index, load, expected) in [(3, 377, 2), (3, 423, 4), (9, 100, 0), (9, 400, 9)] {
        assert_eq!(
            table.evaluate(defaults(), &mut state(index), load, 0),
            expected
        );
    }
}

#[test]
fn caps() {
    let mut table = pi5_table();
    let mut high = State {
        idx: 9,
        rate_mult: 50,
    };
    assert_eq!(table.evaluate(defaults(), &mut high, 0, mhz(2000)), 5);
    let mut low = state(0);
    assert_eq!(table.evaluate(defaults(), &mut low, 1000, mhz(2000)), 5);
    assert_eq!(low.rate_mult, 50);
    assert_eq!(
        table.evaluate(defaults(), &mut state(2), 1000, mhz(1000)),
        0
    );
    assert_eq!(
        table.evaluate(defaults(), &mut state(0), 1000, mhz(2400)),
        9
    );
    let mut invalid = State {
        idx: 77,
        rate_mult: 0,
    };
    assert!(table.evaluate(defaults(), &mut invalid, 0, 0) < table.count);
    table.build(0, 0);
    assert_eq!(table.evaluate(defaults(), &mut state(0), 1000, 0), 0);
}

#[test]
fn random_invariants() {
    let table = pi5_table();
    let mut clock = state(0);
    let mut seed = 12345_u32;
    let mut random = || {
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        seed >> 8
    };
    for _ in 0..2_000_000 {
        let load = random() % 1101;
        let cap = if random().is_multiple_of(4) {
            mhz(1000 + random() % 2000)
        } else {
            0
        };
        // The stock table is 1500 to 2400 MHz in 100 MHz steps. Derive
        // the expected cap separately from the governor's table search.
        let top = if cap == 0 {
            9
        } else {
            (cap.saturating_sub(mhz(1500)) / mhz(100)).min(9)
        };
        assert_eq!(table.cap_index(cap), top);
        let next = table.evaluate(defaults(), &mut clock, load, cap);
        assert!(next < table.count && next <= top);
        if load > defaults().up_permille {
            assert_eq!(next, top);
        }
        assert!(clock.rate_mult >= 1);
        clock.idx = next;
    }
}

#[test]
fn closed_loop() {
    let table = pi5_table();
    for work in (0..=2600).step_by(10) {
        let mut clock = state(9);
        for sample in 0..400 {
            let rate = u64::from(table.hz[clock.idx as usize]);
            let load = (u64::from(mhz(work)) * 1000 / rate).min(1000);
            let previous = clock.idx;
            clock.idx = table.evaluate(defaults(), &mut clock, load as u32, 0);
            if sample > 100 {
                assert_eq!(clock.idx, previous);
            }
        }
        if u64::from(mhz(work)) * 2 > u64::from(table.hz[clock.idx as usize]) {
            assert_eq!(clock.idx, 9);
        }
        if work <= 150 {
            assert_eq!(clock.idx, 0);
        }
    }
    assert_eq!(table.evaluate(defaults(), &mut state(0), 1000, 0), 9);
}

#[test]
fn desktop_noise() {
    let table = pi5_table();
    let mut clock = state(0);
    for load in [50, 150, 100].into_iter().cycle().take(10_000) {
        assert_eq!(table.evaluate(defaults(), &mut clock, load, 0), 0);
    }
}

#[test]
fn acknowledgements_and_endpoints() {
    let empty = Table {
        count: 0,
        hz: [0; MAX_LEVELS],
    };
    let check_reply = |request, actual, accepted| {
        assert_eq!(ack_accepted(request, actual), accepted);
        assert_eq!(empty.arm_reply(request, actual, 0, 0, 0).accepted, accepted);
    };
    for (request, actual, accepted, exact) in [
        (1500, 2400, false, false),
        (1500, 1500, true, true),
        (1500, 1550, true, true),
        (2400, 2200, true, false),
        (1500, 0, false, false),
    ] {
        check_reply(mhz(request), mhz(actual), accepted);
        assert_eq!(ack_exact(mhz(request), mhz(actual)), exact);
        assert_eq!(check_v3d(mhz(request), mhz(actual)).exact, exact);
    }
    check_reply(mhz(1500), mhz(1551), false);
    check_reply(u32::MAX, u32::MAX, true);

    let mut table = pi5_table();
    table.collapse_to_endpoints();
    assert_eq!(table.count, 2);
    assert_eq!(&table.hz[..2], &[mhz(1500), mhz(2400)]);
    assert!(table.hz[2..].iter().all(|&rate| rate == 0));
    table.collapse_to_endpoints();
    assert_eq!(table.count, 2);
    let mut one = pi5_table();
    one.build(0, mhz(2400));
    one.collapse_to_endpoints();
    assert_eq!((one.count, one.hz[0]), (1, mhz(2400)));
    let mut clock = state(1);
    assert_eq!(table.evaluate(defaults(), &mut clock, 100, 0), 0);
    clock.idx = 0;
    assert_eq!(table.evaluate(defaults(), &mut clock, 501, 0), 1);
    assert_eq!(table.evaluate(defaults(), &mut state(1), 400, 0), 1);
    assert_eq!(table.evaluate(defaults(), &mut state(0), 450, 0), 0);
}

// Keep the expected slot order independent of the driver's rail catalogue.
// Exercise the standalone parser and the complete 263-word firmware exchange.
fn read_rail(text: Option<&[u8]>, label: &[u8]) -> Reading {
    const LABELS: [&[u8]; 14] = [
        b"VDD_CORE",
        b"3V7_WL_SW",
        b"3V3_SYS",
        b"1V8_SYS",
        b"DDR_VDD2",
        b"DDR_VDDQ",
        b"1V1_SYS",
        b"0V8_SW",
        b"3V3_DAC",
        b"3V3_ADC",
        b"0V8_AON",
        b"HDMI",
        b"EXT5V",
        b"BATT",
    ];
    let index = LABELS.iter().position(|&name| name == label).unwrap();
    let expected = pmic::read(text.unwrap_or_default(), label);
    let mut reply = [0_u32; 263];
    let words = if let Some(bytes) = text {
        reply[0] = 263 * 4;
        reply[1] = 0x8000_0000;
        reply[2] = 0x0003_0080;
        reply[3] = 1024;
        reply[4] = 0x8000_0400;
        for (i, &byte) in bytes.iter().take(1023).enumerate() {
            reply[6 + i / 4] |= u32::from(byte) << (8 * (i % 4));
        }
        reply.as_slice()
    } else {
        &[]
    };
    let channel = Simulated::new(|frame| {
        if frame.len() != words.len() {
            return false;
        }
        frame.copy_from_slice(words);
        true
    });
    pmic_ffi::check_sample(&channel, index, expected);
    expected
}

#[test]
fn pmic_channels() {
    let read = |text: &[u8], label: &[u8]| read_rail(Some(text), label);
    let response = concat!(
        "     3V7_WL_SW_A current(0)=0.00000000A\n",
        "   VDD_CORE_A current(7)=1.86424000A\n",
        "  XVDD_CORE_V2 volt(9)=9.00000000V\n",
        "     3V7_WL_SW_V volt(8)=3.71134400V\n",
        "   VDD_CORE_V volt(15)=0.72071880V\n",
        "        EXT5V_V volt(24)=5.14108000V\n",
    )
    .as_bytes();
    let core = read(response, b"VDD_CORE");
    assert!(core.paired());
    assert_eq!(
        (core.ua, core.uv, core.microwatts()),
        (1_864_240, 720_718, 1_343_591)
    );
    let wifi = read(response, b"3V7_WL_SW");
    assert!(wifi.paired());
    assert_eq!((wifi.ua, wifi.microwatts()), (0, 0));
    let input = read(response, b"EXT5V");
    assert!(input.voltage && !input.current);
    assert_eq!(input.uv, 5_141_080);
    assert!(!read(response, b"DDR_VDD2").voltage);
    assert!(!read_rail(None, b"VDD_CORE").paired());
    for value in [
        "",
        "VDD_CORE_V volt(15)\n",
        "VDD_CORE_V volt(15)=0.7",
        "VDD_CORE_V volt(15)=0.7A",
    ] {
        assert!(!read(value.as_bytes(), b"VDD_CORE").voltage);
    }
    assert!(!read(b"VDD_CORE_A volt(15)=0.7A", b"VDD_CORE").current);
    assert!(!read(b"HDMI_V volt(23)=99999999999V", b"HDMI").voltage);
    assert!(!read(b"HDMI_V volt(23)=5Vextra", b"HDMI").voltage);
    let hdmi = read(b"HDMI_V volt(23)=5V\r\nHDMI_A current(22)=0.007A", b"HDMI");
    assert!(hdmi.paired());
    assert_eq!(hdmi.microwatts(), 35_000);
}
