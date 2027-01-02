//! Camera cases from tests/drivers/cam_rp1_host_test.cpp.
#![forbid(unsafe_code)]

use core::cell::{Cell, RefCell};
use core::num::NonZeroUsize;
use std::collections::VecDeque;
use std::vec::Vec;

use crate::capture::{Bus, range, stride};
use crate::i2c::{Master, State, Status};
use crate::image::{self, Adjustments, Plane, Stats};
use crate::sensor::{clamp_exposure, gain_register, register_gain, standby};
use crate::uvc::pump::{Conversion, Frame};
use crate::uvc::string_descriptor;

#[test]
fn dw_i2c_framing() {
    // Standard and fast SCL timing bounds for RP1's 200 MHz system clock.
    let standard = pectin_driver_i2c_timing::compute(200_000_000, false);
    let fast = pectin_driver_i2c_timing::compute(200_000_000, true);
    assert!((801..900).contains(&standard.hcnt));
    assert!((1101..1200).contains(&standard.lcnt));
    assert!((151..210).contains(&fast.hcnt));
    assert!((301..350).contains(&fast.lcnt));
    assert_eq!(fast.spklen, 10);

    // Record IC_DATA_CMD as seen by the controller. Offsets and bits follow
    // drivers/i2c/designware.hpp at d1d7cff2 independently of the Rust master.
    const READ: u32 = 1 << 8;
    const STOP: u32 = 1 << 9;
    const RESTART: u32 = 1 << 10;

    #[derive(Default)]
    struct Controller {
        enabled: Cell<u32>,
        target: Cell<u32>,
        commands: RefCell<Vec<u32>>,
        replies: RefCell<VecDeque<u8>>,
        pending: Cell<bool>,
        abort: Cell<bool>,
    }

    impl Bus for Controller {
        fn write(&self, reg: u32, value: u32) {
            match reg {
                0x04 => self.target.set(value),
                0x6c => self.enabled.set(value & 1),
                0x10 => {
                    self.commands.borrow_mut().push(value);
                    if value & READ != 0 {
                        if self.target.get() == 0x36 {
                            self.abort.set(true);
                        } else {
                            self.pending.set(true);
                        }
                    }
                }
                _ => (),
            }
        }

        fn read(&self, reg: u32) -> u32 {
            match reg {
                0x9c => self.enabled.get(),
                0x70 => (1 << 1) | (1 << 2) | (u32::from(self.pending.get()) << 3),
                0x10 => {
                    assert!(self.pending.replace(false));
                    self.replies.borrow_mut().pop_front().unwrap().into()
                }
                0x34 => u32::from(self.abort.get()) << 6,
                0x80 => u32::from(self.abort.get()), // ABRT_7B_ADDR_NOACK
                0x40 | 0x54 => {
                    self.abort.set(false);
                    0
                }
                _ => 0,
            }
        }

        fn delay(&self, _: u32) {}
    }

    let bus = Controller::default();
    let check = |address, commands: &[u32]| {
        assert_eq!(bus.target.get(), address);
        assert_eq!(bus.commands.take(), commands);
        assert!(!bus.pending.get());
        assert!(bus.replies.borrow().is_empty());
    };
    let mut master = Master {
        bus: &bus,
        state: &mut State {
            clock: 200_000_000,
            last_abort: 0,
            address: 0xff,
            fast_mode: false,
        },
    };
    assert!(master.init(false));

    let mut byte = [0];
    assert!(master.byte(0x10, 0x0100, 1) == Status::Ok);
    check(0x10, &[1, 0, STOP | 1]);
    bus.replies.borrow_mut().push_back(1);
    assert!(master.transfer(0x10, &[1, 0], &mut byte) == Status::Ok);
    check(0x10, &[1, 0, READ | RESTART | STOP]);
    assert_eq!(byte, [1]);

    let mut word = [0; 2];
    assert!(master.word(0x10, 0x0160, 0x06e3) == Status::Ok);
    check(0x10, &[1, 0x60, 6, STOP | 0xe3]);
    bus.replies.borrow_mut().extend([6, 0xe3]);
    assert!(master.transfer(0x10, &[1, 0x60], &mut word) == Status::Ok);
    check(0x10, &[1, 0x60, READ | RESTART, READ | STOP]);
    assert_eq!(u16::from_be_bytes(word), 0x06e3);

    // IMX296 uses a little-endian reply. DW9807 uses an 8-bit register address.
    bus.replies.borrow_mut().extend([0, 0x4a]);
    assert!(master.transfer(0x10, &[0x31, 0x48], &mut word) == Status::Ok);
    check(0x10, &[0x31, 0x48, READ | RESTART, READ | STOP]);
    assert_eq!(u16::from_le_bytes(word), 0x4a00);
    bus.replies.borrow_mut().push_back(0xa5);
    assert!(master.transfer(0x0c, &[2], &mut byte) == Status::Ok);
    check(0x0c, &[2, READ | RESTART | STOP]);
    assert_eq!(byte, [0xa5]);
    assert!(master.transfer(0x0c, &[3, 0x3f], &mut []) == Status::Ok);
    check(0x0c, &[3, STOP | 0x3f]);

    let mut missing = [0; 2];
    assert!(master.transfer(0x36, &[0x30, 0x0a], &mut missing) == Status::TxAbort);
    check(0x36, &[0x30, 0x0a, READ | RESTART]);
    assert_eq!(missing, [0, 0]);
    assert_eq!(master.state.last_abort & 1, 1);
    assert_eq!(master.state.address, 0xff);
    assert!(!bus.abort.get());
    bus.replies.borrow_mut().extend([6, 0xe3]);
    assert!(master.transfer(0x10, &[1, 0x60], &mut word) == Status::Ok);
    check(0x10, &[1, 0x60, READ | RESTART, READ | STOP]);
    assert_eq!(u16::from_be_bytes(word), 0x06e3);
    assert_eq!(master.state.last_abort, 0);

    assert!(master.transfer(0x80, &[1], &mut []) == Status::InvalidArg);
    assert!(master.transfer(0x10, &[], &mut []) == Status::InvalidArg);
    check(0x10, &[]);
}

#[test]
fn bayer_debayer() {
    const WIDTH: usize = 16;
    const HEIGHT: usize = 8;
    let pitch = stride(WIDTH as u32, 10);
    let mut raw = std::vec![0; pitch as usize * HEIGHT];
    let mut y = [0; WIDTH * HEIGHT];
    let mut uv = [0; WIDTH * HEIGHT / 2];
    let mut yuy2 = [0; WIDTH * HEIGHT / 2];
    let stride = NonZeroUsize::new(WIDTH).unwrap();
    let plan = Frame {
        deadline_us: 0,
        width: WIDTH as u32 / 2,
        height: HEIGHT as u32 / 2,
        conversion: Conversion::Half,
    };

    // Independent bytes from rgb8_to_bt601 in cam_rp1_regs.hpp at 3d37d761.
    for ([r, g, b], [luma, u, v]) in [
        ([0, 0, 0], [16, 128, 128]),
        ([255, 255, 255], [235, 128, 128]),
        ([255, 0, 0], [82, 90, 240]),
        ([0, 255, 0], [144, 54, 34]),
        ([0, 0, 255], [41, 240, 110]),
        ([128, 128, 128], [126, 128, 128]),
    ] {
        for (index, row) in raw.chunks_exact_mut(pitch as usize).enumerate() {
            let group = if index % 2 == 0 {
                [r, g, r, g, 0]
            } else {
                [g, b, g, b, 0]
            };
            row[..WIDTH / 4 * 5].as_chunks_mut::<5>().0.fill(group);
        }
        crate::ffi::with_raw10(&raw, pitch, WIDTH as u32, HEIGHT as u32, |frame| {
            assert!(plan.convert(
                frame,
                WIDTH,
                Plane {
                    data: &mut yuy2,
                    stride
                },
                Adjustments {
                    red: 256,
                    blue: 256,
                    brightness: 0
                },
                &mut Stats::default(),
            ));
            image::nv12(
                frame,
                WIDTH,
                Plane {
                    data: &mut y,
                    stride,
                },
                Plane {
                    data: &mut uv,
                    stride,
                },
            )
        })
        .unwrap();
        assert_eq!(
            yuy2.as_chunks::<4>().0,
            &[[luma, u, luma, v]; WIDTH * HEIGHT / 8]
        );
        assert_eq!(y, [luma; WIDTH * HEIGHT]);
        assert_eq!(uv.as_chunks::<2>().0, &[[u, v]; WIDTH * HEIGHT / 4]);
    }
    assert!(
        crate::ffi::with_raw10(&raw, pitch, WIDTH as u32, 3, |frame| {
            image::nv12(
                frame,
                WIDTH,
                Plane {
                    data: &mut y,
                    stride,
                },
                Plane {
                    data: &mut uv,
                    stride,
                },
            )
        })
        .is_none()
    );
}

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
