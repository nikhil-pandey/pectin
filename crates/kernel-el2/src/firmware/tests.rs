//! The firmware() assertions in tests/cpu/platform.c at c3205fc7.

use super::{PowerCall, power_request, should_report, wake_result};

#[test]
fn firmware() {
    // Use the original fixture's PSCI IDs, independent of the decoder.
    const CPU_ON64: u64 = 0xc400_0003;
    const SYSTEM_RESET: u64 = 0x8400_0009;
    const SYSTEM_OFF: u64 = 0x8400_0008;

    assert!(matches!(
        power_request(0x8400_0000, 0, 4),
        PowerCall::Reply(0x10001)
    ));
    for i in 0..256 {
        let call = power_request(CPU_ON64, i | 0x100, 4);
        if (1..=3).contains(&i) {
            assert!(matches!(call, PowerCall::Wake(cpu) if u64::from(cpu) == i));
        } else {
            assert!(matches!(call, PowerCall::Reply(value) if value == (-2_i64) as u64));
        }
    }
    assert_eq!(wake_result((-4_i64) as u64), 0);
    assert_eq!(wake_result((-3_i64) as u64), (-3_i64) as u64);
    assert_eq!(wake_result(0), 0);

    let ids = [CPU_ON64, SYSTEM_RESET, SYSTEM_OFF, 0x8400_0003, 0x8400_0012];
    for (i, id) in ids.into_iter().enumerate() {
        let expected = if i < 3 { 0 } else { u64::MAX };
        let feature = power_request(0x8400_000a, id, 4);
        assert!(matches!(feature, PowerCall::Reply(value) if value == expected));
        if i != 0 {
            let call = power_request(id, 0, 4);
            if i < 3 {
                let PowerCall::PowerDown(function) = call else {
                    panic!("expected a PSCI power-down call");
                };
                assert_eq!(function as u64, id);
            } else {
                assert!(matches!(call, PowerCall::Unknown));
            }
        }
    }

    let mut count = 0;
    for i in 1..100_000 {
        assert_eq!(should_report(&mut count), i <= 256 && i & (i - 1) == 0);
    }
    assert_eq!(count, 256);
}
