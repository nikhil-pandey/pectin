//! DA9091 register IDs and VideoCore property tags from rtc_bcm2712.hpp.
//! Protocol references in raspberrypi/linux are drivers/rtc/rtc-rpi.c and
//! include/soc/bcm2835/raspberrypi-firmware.h.
#![forbid(unsafe_code)]

pub const TIME: u32 = 0;
pub const ALARM: u32 = 1;
#[cfg(test)]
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

pub fn response(write: bool, frame: Option<&Frame>) -> Option<u32> {
    let frame = frame?;
    // Firmware can report 0, 4 or 8 bytes with a valid value in word 6.
    // Only the response bit is required in the tag length field.
    (frame[0] >= BYTES && frame[1] == SUCCESS && frame[2] == tag(write) && frame[4] & RESPONSE != 0)
        .then_some(frame[6])
}

#[repr(u8)]
pub enum Reply {
    Unavailable = 0,
    Failed = 1,
    Received = 2,
}

// The native transport copies between this local frame and its own DMA arena.
// Both callbacks borrow the frame synchronously and never retain it.
#[repr(C)]
pub struct Mailbox {
    pub send: extern "C" fn(&mut Frame) -> Reply,
    pub failure: extern "C" fn(bool, u32, u32, bool, &Frame),
}

impl Mailbox {
    fn exchange(&self, write: bool, reg: u32, value: u32) -> Option<u32> {
        if !valid_register(reg) {
            return None;
        }
        let mut frame = request(write, reg, value);
        let received = match (self.send)(&mut frame) {
            Reply::Unavailable => return None,
            Reply::Failed => false,
            Reply::Received => true,
        };
        if let Some(result) = response(write, received.then_some(&frame)) {
            return Some(result);
        }
        // A failed call can still leave a partial response. Keep both the
        // original request arguments and those words for the native log.
        (self.failure)(write, reg, value, received, &frame);
        None
    }

    pub fn get(&self, reg: u32, out: &mut u32) -> bool {
        let Some(value) = self.exchange(false, reg, 0) else {
            return false;
        };
        *out = value;
        true
    }

    pub fn set(&self, reg: u32, value: u32) -> bool {
        self.exchange(true, reg, value).is_some()
    }
}
