//! DA9091 register IDs and VideoCore property tags from rtc_bcm2712.hpp.
//! Protocol references in raspberrypi/linux are drivers/rtc/rtc-rpi.c and
//! include/soc/bcm2835/raspberrypi-firmware.h.
#![forbid(unsafe_code)]

pub const TIME: u32 = 0;
pub const ALARM: u32 = 1;
#[cfg(not(target_os = "none"))]
pub const ALARM_PENDING: u32 = 2;
pub const ALARM_ENABLE: u32 = 3;
pub const CHARGE: u32 = 4;
pub const CHARGE_MIN: u32 = 5;
pub const CHARGE_MAX: u32 = 6;
pub const BATTERY: u32 = 7;

pub fn valid_register(reg: u32) -> bool {
    reg <= BATTERY
}

pub type Frame = [u32; 8];
const BYTES: u32 = size_of::<Frame>() as u32;
const PAYLOAD: u32 = 8;
const SUCCESS: u32 = 0x8000_0000;
const RESPONSE: u32 = 1 << 31;

pub const fn tag(write: bool) -> u32 {
    if write { 0x0003_8087 } else { 0x0003_0087 }
}

pub fn request(write: bool, register: u32, value: u32) -> Frame {
    [BYTES, 0, tag(write), PAYLOAD, PAYLOAD, register, value, 0]
}

pub fn response(write: bool, frame: &Frame) -> Option<u32> {
    // Firmware can report 0, 4 or 8 bytes with a valid value in word 6.
    // Only the response bit is required in the tag length field.
    (frame[0] >= BYTES && frame[1] == SUCCESS && frame[2] == tag(write) && frame[4] & RESPONSE != 0)
        .then_some(frame[6])
}
