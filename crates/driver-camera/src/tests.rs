//! Camera cases from tests/drivers/cam_rp1_host_test.cpp.
#![forbid(unsafe_code)]

use crate::capture::range;
use crate::i2c::Status;
use crate::sensor::{clamp_exposure, gain_register, register_gain, standby};
use crate::uvc::string_descriptor;

#[test]
fn imx219_standby_stops_at_first_failure() {
    fn run(fail_at: usize) -> (Status, usize) {
        let mut writes = 0;
        let status = standby(|address, _, _| {
            assert_eq!(address, 0x10);
            writes += 1;
            if writes == fail_at {
                Status::TxAbort
            } else {
                Status::Ok
            }
        });
        (status, writes)
    }

    let (status, total) = run(0);
    assert!(status == Status::Ok);
    for fail_at in 1..=total {
        let (status, writes) = run(fail_at);
        assert!(status == Status::TxAbort);
        assert_eq!(writes, fail_at);
    }
}

#[test]
fn imx219_exposure_and_gain() {
    assert_eq!(clamp_exposure(0, 1763), 4);
    assert_eq!(clamp_exposure(500, 1763), 500);
    assert_eq!(clamp_exposure(5000, 1763), 1759);

    assert_eq!(gain_register(128, 256, 232), 0);
    for (gain, register) in [(256, 0), (512, 128), (1024, 192), (2048, 224)] {
        assert_eq!(gain_register(gain, 256, 232), u16::from(register));
        assert_eq!(register_gain(register), gain);
    }
    assert_eq!(gain_register(9999, 256, 232), 232);
}

#[test]
fn dphy_lane_rates() {
    assert_eq!(range(79), None);
    assert_eq!(range(1501), None);

    // DDR lane rates for OV5647, IMX708/477, IMX219 and IMX296.
    for (mhz, code) in [(280, 0x37), (450, 0x29), (456, 0x29), (594, 0x3b)] {
        assert_eq!(range(mhz * 2), Some(code));
    }
    assert_eq!(range(80), Some(0x00));
    assert_eq!(range(1500), Some(0x2c));
    for mbps in 80..=1500 {
        assert!(range(mbps).is_some(), "{mbps} Mbps");
    }
}

#[test]
fn usb_string_descriptor() {
    let mut bytes = [0; 64];
    let length = string_descriptor(b"PI5", &mut bytes);
    assert_eq!(length, 8);
    assert_eq!(&bytes[..length], &[8, 3, b'P', 0, b'I', 0, b'5', 0]);
}
