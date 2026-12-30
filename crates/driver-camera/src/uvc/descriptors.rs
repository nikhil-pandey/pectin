//! USB 2.0 high-speed UVC 1.1 descriptors from drivers/camera/cam_uvc_proto.hpp
//! at 4d547ee. Build the template at compile time, as in the C++ bridge.
#![forbid(unsafe_code)]

use super::{Descriptors, INTERVAL};

const CLASS_INTERFACE: u8 = 0x24;
const BULK_IN: u8 = 0x81;
const CLOCK_HZ: u32 = 24_000_000;
const CAMERA: u8 = 1;
const PROCESSING: u8 = 2;
const OUTPUT: u8 = 3;

// Keep the fields in wire order. The declared descriptor length must match
// the sum of its parts at compile time.
const fn join<const N: usize>(parts: &[&[u8]]) -> [u8; N] {
    let mut result = [0; N];
    let mut rest = result.as_mut_slice();
    let mut i = 0;
    while i < parts.len() {
        let (field, next) = rest.split_at_mut(parts[i].len());
        field.copy_from_slice(parts[i]);
        rest = next;
        i += 1;
    }
    assert!(rest.is_empty());
    result
}

pub(super) struct Frame {
    pub index: u8,
    pub width: u16,
    pub height: u16,
}

pub(super) const FULL: Frame = Frame {
    index: 1,
    width: 1280,
    height: 720,
};
pub(super) const HALF: Frame = Frame {
    index: 2,
    width: 640,
    height: 360,
};

impl Frame {
    pub const fn bytes(&self) -> u32 {
        self.width as u32 * self.height as u32 * 2
    }

    const fn descriptor(&self) -> [u8; 30] {
        let rate = (self.bytes() * 8 * 30).to_le_bytes();
        let interval = INTERVAL.to_le_bytes();
        join(&[
            &[30, CLASS_INTERFACE, 5, self.index, 0],
            &self.width.to_le_bytes(),
            &self.height.to_le_bytes(),
            &rate, // minimum and maximum bit rates are equal at 30 fps
            &rate,
            &self.bytes().to_le_bytes(),
            &interval,
            &[1], // one discrete interval
            &interval,
        ])
    }
}

const CONTROL: [u8; 52] = join(&[
    // Header for UVC 1.10, clock and associated streaming interface.
    &[13, CLASS_INTERFACE, 1, 0x10, 1, 52, 0],
    &CLOCK_HZ.to_le_bytes(),
    &[1, 1],
    // Camera terminal with auto-exposure mode and absolute exposure.
    &[18, CLASS_INTERFACE, 2, CAMERA, 1, 2, 0, 0],
    &[0; 6], // focal lengths
    &[3, 0x0a, 0, 0],
    // Brightness and gain processing unit followed by the streaming terminal.
    &[12, CLASS_INTERFACE, 5, PROCESSING, CAMERA, 0, 0],
    &[2, 1, 2, 0, 0],
    &[9, CLASS_INTERFACE, 3, OUTPUT, 1, 1, 0, PROCESSING, 0],
]);

const STREAMING: [u8; 107] = join(&[
    // One format from the output terminal, with no still capture or trigger.
    &[14, CLASS_INTERFACE, 1, 1, 107, 0, BULK_IN, 0, OUTPUT],
    &[0, 0, 0, 1, 0],
    // Uncompressed YUY2 GUID, 16 bits per pixel, full resolution by default.
    &[27, CLASS_INTERFACE, 4, 1, 2],
    b"YUY2",
    &[0, 0, 0x10, 0, 0x80, 0, 0, 0xaa, 0, 0x38, 0x9b, 0x71],
    &[16, FULL.index, 0, 0, 0, 0],
    &FULL.descriptor(),
    &HALF.descriptor(),
    // BT.709 primaries and transfer function, SMPTE 170M matrix.
    &[6, CLASS_INTERFACE, 0x0d, 1, 1, 4],
]);

pub(super) const fn product_id(port: u32) -> [u8; 2] {
    (0xc001u16 + (port & 0xff) as u16).to_le_bytes()
}

pub(super) const fn build(port: u32) -> Descriptors {
    Descriptors {
        // Composite device, 64-byte EP0, Raspberry Pi VID and per-port PID.
        device: join(&[
            &[18, 1, 0, 2, 0xef, 2, 1, 64, 0x8a, 0x2e],
            &product_id(port),
            &[0, 1, 1, 2, 3, 1],
        ]),
        qualifier: [10, 6, 0, 2, 0xef, 2, 1, 64, 1, 0],
        config: join(&[
            // One 100 mA bus-powered configuration and its interface association.
            &[9, 2, 201, 0, 2, 1, 0, 0x80, 50],
            &[8, 0x0b, 0, 2, 0x0e, 3, 0, 2],
            &[9, 4, 0, 0, 0, 0x0e, 1, 0, 2],
            &CONTROL,
            &[9, 4, 1, 0, 1, 0x0e, 2, 0, 2],
            &STREAMING,
            &[7, 5, BULK_IN, 2, 0, 2, 0], // 512-byte bulk IN endpoint
        ]),
    }
}
