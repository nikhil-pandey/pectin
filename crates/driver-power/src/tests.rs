//! Direct translations of the governor and rail cases in tests/drivers/cpu_dvfs_host_test.cpp.
//! The native workload still checks the ABI, null pointers and initialized output bytes.
#![forbid(unsafe_code)]

use crate::dvfs::{MAX_LEVELS, Params, State, Table, ack_accepted, ack_exact, load_permille};
use crate::pmic::{Reading, read};
use core::mem::{align_of, offset_of, size_of};

// Match the original per-channel record even though the mailbox now
// transfers a whole array of rails through the native boundary.
const _: () = {
    assert!(size_of::<Reading>() == 12 && align_of::<Reading>() == 4);
    assert!(offset_of!(Reading, uv) == 0 && offset_of!(Reading, ua) == 4);
    assert!(offset_of!(Reading, voltage) == 8 && offset_of!(Reading, current) == 9);
};

fn mhz(value: u32) -> u32 {
    value * 1_000_000
}

fn pi5_table() -> Table {
    let mut table = Table {
        count: 0,
        hz: [0; MAX_LEVELS],
    };
    table.build(mhz(1500), mhz(2400));
    table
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
    other.build(mhz(1500), mhz(2450));
    assert_eq!(other.count, 11);
    assert_eq!(&other.hz[9..11], &[mhz(2400), mhz(2450)]);
    other.build(0, mhz(2400));
    assert_eq!((other.count, other.hz[0]), (1, mhz(2400)));
    other.build(mhz(2400), mhz(1500));
    assert_eq!((other.count, other.hz[0]), (1, mhz(1500)));
    other.build(mhz(1500), 0);
    assert_eq!(other.count, 0);
    other.build(mhz(100), u32::MAX);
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
    let tick = 10_000_000;
    let window = 100_000_000;
    for (now, load) in [(110, 0), (105, 500), (100, 1000), (112, 0)] {
        assert_eq!(load_permille(100, now, tick, window), load);
    }
    assert_eq!(load_permille(0xffff_fffb, 3, tick, window), 200);
    assert_eq!(load_permille(0, 5, tick, 0), 0);
    assert_eq!(load_permille(0, 5, 0, window), 0);
    assert_eq!(load_permille(0, u32::MAX, tick, 1), 0);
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
        let top = table.cap_index(cap);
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
    for (request, actual, accepted, exact) in [
        (1500, 2400, false, false),
        (1500, 1500, true, true),
        (1500, 1550, true, true),
        (2400, 2200, true, false),
        (1500, 0, false, false),
    ] {
        assert_eq!(ack_accepted(mhz(request), mhz(actual)), accepted);
        assert_eq!(ack_exact(mhz(request), mhz(actual)), exact);
    }
    assert!(!ack_accepted(mhz(1500), mhz(1551)));
    assert!(ack_accepted(u32::MAX, u32::MAX));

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

#[test]
fn pmic_channels() {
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
