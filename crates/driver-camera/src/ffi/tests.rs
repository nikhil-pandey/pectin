//! Camera buffer and packed USB cases from tests/drivers/cam_rp1_host_test.cpp
//! at 542aa2db. Exercise the same raw pointers as the native UVC bridge.

use super::pump::{Capture, convert};
use super::{Descriptors, Device, Effects, State, Stats};
use crate::image::Adjustments;
use crate::uvc::pump::{Conversion, Frame};
use core::ffi::CStr;
use core::ptr;

#[test]
fn capture_buffers() {
    let mut stats = Stats::default();
    let mut output = [0; 16 * 4];
    let raw = [0; 64 * 8];
    let mut half = Frame {
        deadline_us: 0,
        width: 8,
        height: 4,
        conversion: Conversion::Half,
    };
    let mut invalid = Capture {
        data: ptr::null(),
        sequence: 1,
        stride: 64,
        width: 16,
        height: 8,
    };
    let settings = |brightness| Adjustments {
        red: 256,
        blue: 256,
        brightness,
    };
    // SAFETY: A null capture is allowed. The separate output holds all 8x4 YUY2 pixels.
    let converted = unsafe {
        convert(
            &half,
            &invalid,
            0,
            output.as_mut_ptr(),
            settings(0),
            &mut stats,
        )
    };
    assert!(!converted);

    half.width = 3;
    invalid.data = raw.as_ptr();
    invalid.width = 6;
    // SAFETY: All eight 64-byte rows are live. Only the RAW10 group width is
    // invalid, and the output allocation still holds the smaller frame.
    let converted = unsafe {
        convert(
            &half,
            &invalid,
            0,
            output.as_mut_ptr(),
            settings(0),
            &mut stats,
        )
    };
    assert!(!converted);

    // Four gray samples and a low-bit byte per RAW10 group, then row padding.
    let mut patch = [0; 128 * 32];
    for row in patch.as_chunks_mut::<128>().0 {
        for group in row[..80].as_chunks_mut::<5>().0 {
            group[..4].fill(100);
        }
    }
    let plan = Frame {
        deadline_us: 0,
        width: 64,
        height: 32,
        conversion: Conversion::Full,
    };
    let capture = Capture {
        data: patch.as_ptr(),
        sequence: 1,
        stride: 128,
        width: 64,
        height: 32,
    };
    let mut yuy2 = [0; 64 * 32 * 2];
    // SAFETY: The patch has 32 initialized rows with a 128-byte stride. The
    // distinct, exclusively lent output holds the complete 64x32 YUY2 frame.
    let converted = unsafe {
        convert(
            &plan,
            &capture,
            0,
            yuy2.as_mut_ptr(),
            settings(16),
            &mut stats,
        )
    };
    assert!(converted);
    assert!(stats.samples > 0);
    assert_eq!((stats.red, stats.green, stats.blue), (100, 100, 100));
    // BT.601 studio-range luma is 102 before the brightness adjustment.
    assert_eq!((stats.luma, yuy2[0]), (118, 118));
    assert_eq!((yuy2[1], yuy2[3]), (128, 128));
}

fn device(port: u32, product: &'static CStr, serial: &'static CStr) -> Device {
    let mut device = Device {
        port: 0,
        desc: Descriptors {
            device: [0; 18],
            qualifier: [0; 10],
            config: [0; 201],
        },
        product: c"Raspberry Pi Camera".as_ptr().cast(),
        serial: c"PI5-CAM0".as_ptr().cast(),
        controls: State {
            ae_mode: 2,
            exposure: 166,
            gain: 100,
            ..State::default()
        },
    };
    device.init(port, product.as_ptr().cast(), serial.as_ptr().cast());
    device
}

#[test]
fn usb_records() {
    let mut first = device(0, c"Raspberry Pi Camera (CAM0)", c"PI5-CAM0-CSI");
    let second = device(1, c"Raspberry Pi Camera (CAM1)", c"PI5-CAM1-CSI");
    assert_eq!(&first.desc.device[10..12], &[1, 0xc0]);
    assert_eq!(&second.desc.device[10..12], &[2, 0xc0]);

    let mut data = [0; 256];
    let mut length = 0;
    let mut effects = Effects::default();
    let mut transfer = |setup: [u8; 8], data: &mut [u8; 256], effects: &mut Effects| {
        // SAFETY: Both strings are static and NUL-terminated. Each transfer
        // borrows the entire initialized scratch array and distinct outputs.
        let result = unsafe { first.ep0(&setup, data.as_mut_ptr(), 256, &mut length, effects) };
        (result, length, first.controls.committed)
    };
    for index in 0..=3 {
        let (result, count, _) =
            transfer([0x80, 6, index, 3, 9, 4, 64, 0], &mut data, &mut effects);
        assert_eq!(result, 0);
        assert!(count >= 4);
        assert_eq!((u32::from(data[0]), data[1]), (count, 3));
    }

    // UVC 1.1 Table 4-47. Keep the 26-byte wire record independent of the
    // implementation, including the unaligned dwMaxVideoFrameSize at byte 18.
    let mut control = [0; 26];
    control[2] = 1;
    control[3] = 2;
    control[4..8].copy_from_slice(&333_333u32.to_le_bytes());
    data[..26].copy_from_slice(&control);
    let (result, _, _) = transfer([0x21, 1, 0, 1, 1, 0, 26, 0], &mut data, &mut effects);
    assert_eq!(result, 0);
    assert!(!effects.commit_changed);
    let (result, count, _) = transfer([0xa1, 0x81, 0, 1, 1, 0, 26, 0], &mut data, &mut effects);
    assert_eq!((result, count), (0, 26));
    assert_eq!(data[3], 2);
    assert_eq!(&data[18..22], &(640u32 * 360 * 2).to_le_bytes());

    control[3] = 1;
    data[..26].copy_from_slice(&control);
    let (result, _, committed) = transfer([0x21, 1, 0, 2, 1, 0, 26, 0], &mut data, &mut effects);
    assert_eq!(result, 0);
    assert!(effects.commit_changed && effects.frame == 1 && committed);

    let (result, _, _) = transfer([0xa1, 0x81, 0, 0x3f, 0, 2, 2, 0], &mut data, &mut effects);
    assert_eq!(result, 1);
    assert_ne!(first.controls.error, 0);
}
