//! Descriptor, control and streaming cases from cam_rp1_host_test.cpp at 3d37d761.
#![forbid(unsafe_code)]

use std::vec::Vec;

use super::{Descriptors, Effects, Framer, Request, State, Strings, pump};
use crate::image::{Controller, Stats};
use pump::{Conversion, Frame};

fn initialize(port: u32) -> (State, Descriptors) {
    let mut descriptors = Descriptors {
        device: [0; 18],
        qualifier: [0; 10],
        config: [0; 201],
    };
    crate::ffi::install_descriptors(&mut descriptors);
    let mut state = State::default();
    state.init(port, &mut descriptors);
    (state, descriptors)
}

#[test]
fn descriptors() {
    let (_, first) = initialize(0);
    let (_, second) = initialize(1);
    assert_eq!(&first.device[..2], &[18, 1]);
    assert_eq!(&first.device[4..7], &[0xef, 2, 1]);
    assert_eq!(&first.device[8..12], &[0x8a, 0x2e, 1, 0xc0]);
    assert_eq!(&second.device[10..12], &[2, 0xc0]);
    assert_eq!(&first.qualifier[..2], &[10, 6]);

    // Read lengths from the installed bytes independently of the descriptor builder.
    let mut remaining = first.config.as_slice();
    assert_eq!(u16::from_le_bytes([remaining[2], remaining[3]]), 201);
    let mut count = 0;
    let mut association = false;
    let mut control = false;
    let mut streaming = false;
    let mut bulk = false;
    let mut frames = Vec::new();
    while !remaining.is_empty() {
        let length = usize::from(remaining[0]);
        assert!((2..=remaining.len()).contains(&length));
        let (descriptor, tail) = remaining.split_at(length);
        match descriptor {
            [_, 0x0b, ..] => {
                assert_eq!(&descriptor[..6], &[8, 0x0b, 0, 2, 0x0e, 3]);
                association = true;
            }
            [13, 0x24, 1, ..] => {
                assert_eq!(&descriptor[5..7], &52u16.to_le_bytes());
                control = true;
            }
            [14, 0x24, 1, ..] => {
                assert_eq!(&descriptor[4..6], &107u16.to_le_bytes());
                assert_eq!(descriptor[6], 0x81);
                streaming = true;
            }
            [30, 0x24, 5, ..] => {
                let width = u16::from_le_bytes([descriptor[5], descriptor[6]]);
                let height = u16::from_le_bytes([descriptor[7], descriptor[8]]);
                frames.push((width, height));
            }
            [_, 5, ..] => {
                assert_eq!(&descriptor[..4], &[7, 5, 0x81, 2]);
                assert_eq!(&descriptor[4..6], &512u16.to_le_bytes());
                bulk = true;
            }
            _ => (),
        }
        remaining = tail;
        count += 1;
    }
    assert_eq!(count, 14);
    assert!(association && control && streaming && bulk);
    assert_eq!(frames, [(1280, 720), (640, 360)]);
}

struct ControlPipe {
    state: State,
    descriptors: Descriptors,
    data: [u8; 256],
    effects: Effects,
}

impl ControlPipe {
    // Eight wire bytes, including little-endian wValue, wIndex and wLength.
    fn transfer(&mut self, setup: [u8; 8]) -> Option<u32> {
        let strings = Strings {
            product: b"Raspberry Pi Camera (CAM0)",
            serial: b"PI5-CAM0-CSI",
        };
        let mut request = Request {
            setup,
            data: &mut self.data,
            missing: false,
        };
        self.state
            .handle(&mut request, &self.descriptors, strings, &mut self.effects)
    }
}

#[test]
fn ep0_state_machine() {
    let (state, descriptors) = initialize(0);
    let mut pipe = ControlPipe {
        state,
        descriptors,
        data: [0; 256],
        effects: Effects::default(),
    };
    assert_eq!(pipe.transfer([0x80, 6, 0, 1, 0, 0, 18, 0]), Some(18));
    assert_eq!((pipe.data[0], pipe.data[4]), (18, 0xef));
    assert_eq!(pipe.transfer([0x80, 6, 0, 2, 0, 0, 255, 0]), Some(201));
    for index in 0..=3 {
        let len = pipe.transfer([0x80, 6, index, 3, 9, 4, 64, 0]).unwrap();
        assert!(len >= 4);
        assert_eq!((u32::from(pipe.data[0]), pipe.data[1]), (len, 3));
    }
    assert!(pipe.transfer([0, 9, 1, 0, 0, 0, 0, 0]).is_some());
    assert_eq!(pipe.state.configuration, 1);
    assert_eq!(pipe.transfer([0x80, 8, 0, 0, 0, 0, 1, 0]), Some(1));
    assert_eq!(pipe.data[0], 1);

    // Probe frame 2, then commit frame 1.
    assert_eq!(pipe.transfer([0xa1, 0x85, 0, 1, 1, 0, 2, 0]), Some(2));
    assert_eq!(&pipe.data[..2], &[26, 0]);
    assert_eq!(pipe.transfer([0xa1, 0x86, 0, 1, 1, 0, 1, 0]), Some(1));
    assert_eq!(pipe.data[0], 3);
    let mut control = [0; 26];
    control[2] = 1;
    control[3] = 2;
    control[4..8].copy_from_slice(&333_333u32.to_le_bytes());
    pipe.data[..26].copy_from_slice(&control);
    assert!(pipe.transfer([0x21, 1, 0, 1, 1, 0, 26, 0]).is_some());
    assert!(!pipe.effects.commit_changed);
    assert_eq!(pipe.transfer([0xa1, 0x81, 0, 1, 1, 0, 26, 0]), Some(26));
    assert_eq!(pipe.data[3], 2);
    assert_eq!(&pipe.data[18..22], &(640u32 * 360 * 2).to_le_bytes());
    control[3] = 1;
    pipe.data[..26].copy_from_slice(&control);
    assert!(pipe.transfer([0x21, 1, 0, 2, 1, 0, 26, 0]).is_some());
    assert!(pipe.effects.commit_changed && pipe.effects.frame == 1 && pipe.state.committed);

    // Manual auto-exposure mode, absolute exposure, brightness and gain.
    pipe.data[0] = 1;
    assert!(pipe.transfer([0x21, 1, 0, 2, 0, 1, 1, 0]).is_some());
    assert!(pipe.effects.ae_changed && !pipe.effects.auto);
    pipe.data[..4].copy_from_slice(&250u32.to_le_bytes());
    assert!(pipe.transfer([0x21, 1, 0, 4, 0, 1, 4, 0]).is_some());
    assert!(pipe.effects.exposure_changed && pipe.effects.exposure == 250);
    pipe.data[..2].copy_from_slice(&24i16.to_le_bytes());
    assert!(pipe.transfer([0x21, 1, 0, 2, 0, 2, 2, 0]).is_some());
    assert_eq!(pipe.state.brightness, 24);
    pipe.data[..2].copy_from_slice(&400u16.to_le_bytes());
    assert!(pipe.transfer([0x21, 1, 0, 4, 0, 2, 2, 0]).is_some());
    assert!(pipe.effects.gain_changed && pipe.effects.gain == 400);

    // An invalid processing unit selector stalls and leaves a readable error code.
    assert_eq!(pipe.transfer([0xa1, 0x81, 0, 0x3f, 0, 2, 2, 0]), None);
    assert_ne!(pipe.state.error, 0);
    assert_eq!(pipe.transfer([0xa1, 0x81, 0, 2, 0, 0, 1, 0]), Some(1));
    assert_ne!(pipe.data[0], 0);
}

#[test]
fn payload_framer() {
    let mut framer = Framer::default();
    let frame_bytes = 640 * 360 * 2;
    for (fid, capacity, factor, bias) in [(0u8, 65536, 7, 3), (1, 5120, 13, 91)] {
        let source: Vec<_> = (0..frame_bytes)
            .map(|i| (i * factor + bias) as u8)
            .collect();
        let mut reassembled = Vec::with_capacity(frame_bytes);
        let mut packet = std::vec![0; capacity];
        // The second frame adds a 32-bit wrap to make the 24 MHz stamp integral in us.
        let clock_us = (0x1234_5678 + u64::from(fid) * (0x1_0000_0000 + 800_000)) / 24;
        let mut chunks = 0;
        loop {
            let (clock, sof) = pump::packet_clock(clock_us, (100 + chunks) * 1000);
            let (written, done) = framer.bulk(&source, &mut packet, clock, sof);
            let bytes = written as usize;
            assert!(bytes > 12 && bytes <= capacity);
            assert_eq!(packet[0], 12);
            let flags = packet[1];
            assert_eq!(flags & 0x8c, 0x8c); // EOH, PTS and SCR
            assert_eq!(flags & 1, fid);
            assert_eq!(flags & 2 != 0, done);
            reassembled.extend_from_slice(&packet[12..bytes]);
            chunks += 1;
            assert!(chunks < 200);
            if done {
                break;
            }
        }
        assert_eq!(reassembled.len(), frame_bytes);
        assert_eq!(reassembled, source);
        assert_eq!(framer.offset, 0);
        assert_eq!(framer.fid, (fid + 1) & 1);
    }
}

#[test]
fn exposure_and_white_balance() {
    let plan = Frame {
        deadline_us: 0,
        width: 64,
        height: 32,
        conversion: Conversion::Full,
    };
    let mut controller = Controller::default();
    let mut framer = Framer::default();
    let mut last_sequence = 0;
    let mut last_us = 0;
    let mut fallback = 0;
    let mut reset = |ctrl: &mut Controller, sequence: &mut u64| {
        pump::prepare(1, true, false, &mut framer, ctrl, sequence, &mut last_us);
    };
    let mut update = |ctrl: &mut Controller, sequence: &mut u64, stats: &Stats| {
        plan.publish(ctrl, stats, *sequence + 1, sequence, &mut fallback, None)
    };
    reset(&mut controller, &mut last_sequence);
    let initial = controller.exposure;
    let gray = |level| Stats {
        red: level,
        green: level,
        blue: level,
        luma: level,
        samples: 100,
    };
    for _ in 0..40 {
        update(&mut controller, &mut last_sequence, &gray(20));
    }
    assert!(controller.exposure > initial);
    assert_eq!(controller.exposure, 1759);
    assert!(controller.gain > 256);
    for _ in 0..80 {
        update(&mut controller, &mut last_sequence, &gray(230));
    }
    assert_eq!(controller.gain, 256);
    assert!(controller.exposure < initial);

    let stable = (controller.exposure, controller.gain);
    for _ in 0..20 {
        let changes = update(&mut controller, &mut last_sequence, &gray(118));
        assert!(!changes.set_exposure && !changes.set_gain);
    }
    assert_eq!((controller.exposure, controller.gain), stable);

    reset(&mut controller, &mut last_sequence);
    let warm = Stats {
        red: 160,
        green: 110,
        blue: 70,
        luma: 118,
        samples: 100,
    };
    for _ in 0..30 {
        update(&mut controller, &mut last_sequence, &warm);
    }
    assert!((128..256).contains(&controller.red_gain));
    assert!((257..=640).contains(&controller.blue_gain));
}
