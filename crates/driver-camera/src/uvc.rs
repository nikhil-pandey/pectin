//! UVC 1.1 EP0 controls and Bulk IN framing from cam_uvc_proto.hpp.
//! Setup packets and streaming controls stay byte arrays on the wire.
#![forbid(unsafe_code)]

mod descriptors;
pub(crate) mod pump;
#[cfg(test)]
mod tests;

use crate::sensor;

const SET_CUR: u8 = 1;
const GET_CUR: u8 = 0x81;
const GET_MIN: u8 = 0x82;
const GET_MAX: u8 = 0x83;
const GET_RES: u8 = 0x84;
const GET_LEN: u8 = 0x85;
const GET_INFO: u8 = 0x86;
const GET_DEF: u8 = 0x87;
const OUT_OF_RANGE: u8 = 4;
const INVALID_CONTROL: u8 = 6;
const INVALID_REQUEST: u8 = 7;
const INTERVAL: u32 = 333_333;
// IMX219 mode 1 supplies both active resolutions at 30 fps.
const FRAME_LINES: u16 = 1763;
const PAYLOAD: u32 = 65_536;

#[repr(C)]
pub struct Descriptors {
    pub device: [u8; 18],
    pub qualifier: [u8; 10],
    pub config: [u8; 201],
}

pub static TEMPLATE: Descriptors = descriptors::build(0);

pub struct Strings<'a> {
    pub product: &'a [u8],
    pub serial: &'a [u8],
}

pub fn string_descriptor(ascii: &[u8], output: &mut [u8]) -> usize {
    let [length, kind, chars @ ..] = output else {
        return 0;
    };
    let mut total = 2;
    for (&byte, dest) in ascii.iter().zip(chars.as_chunks_mut::<2>().0).take(120) {
        *dest = [byte, 0];
        total += 2;
    }
    *length = total;
    *kind = 3;
    usize::from(total)
}

#[repr(C)]
pub struct Effects {
    pub commit_changed: bool,
    pub frame: u8,
    pub exposure_changed: bool,
    pub exposure: u32,
    pub ae_changed: bool,
    pub auto: bool,
    pub gain_changed: bool,
    pub gain: u16,
    pub exposure_lines: u32,
    pub gain_x256: u32,
}

impl Default for Effects {
    fn default() -> Self {
        Self {
            commit_changed: false,
            frame: 1,
            exposure_changed: false,
            exposure: 166,
            ae_changed: false,
            auto: true,
            gain_changed: false,
            gain: 100,
            exposure_lines: 0,
            gain_x256: 0,
        }
    }
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct State {
    pub configuration: u8,
    pub alternate: u8,
    pub error: u8,
    pub probe: [u8; 26],
    pub commit: [u8; 26],
    pub committed: bool,
    pub ae_mode: u8,
    pub exposure: u32,
    pub brightness: i16,
    pub gain: u16,
}

fn frame_for_index(index: u8) -> descriptors::Frame {
    if index == descriptors::HALF.index {
        descriptors::HALF
    } else {
        descriptors::FULL
    }
}

fn sanitize(control: &mut [u8; 26]) {
    let frame = frame_for_index(control[3]);
    control[2] = 1;
    control[3] = frame.index;
    control[4..8].copy_from_slice(&INTERVAL.to_le_bytes());
    control[16..18].copy_from_slice(&33u16.to_le_bytes());
    control[18..22].copy_from_slice(&frame.bytes().to_le_bytes());
    control[22..26].copy_from_slice(&PAYLOAD.to_le_bytes());
}

fn defaults(frame: u8) -> [u8; 26] {
    let mut control = [0; 26];
    control[0] = 1; // bmHint, dwFrameInterval
    control[3] = frame;
    sanitize(&mut control);
    control
}

pub struct Request<'a> {
    pub setup: [u8; 8],
    pub data: &'a mut [u8],
    pub missing: bool,
}

// Keep both variable-length UVC copies out of the compiler's freestanding
// memcpy, which uses XNU's reserved x18. Read only the current packet.
#[inline(never)]
fn copy_payload(output: &mut [u8], source: &[u8], count: usize) {
    for (index, &byte) in source.iter().take(count).enumerate() {
        if let Some(dst) = output.get_mut(index) {
            *dst = byte;
        }
    }
}

impl Request<'_> {
    fn length(&self) -> usize {
        usize::from(u16::from_le_bytes([self.setup[6], self.setup[7]]))
    }

    fn reply(&mut self, src: &[u8]) -> Option<u32> {
        if self.setup[0] & 0x80 == 0 {
            return None;
        }
        let len = src.len().min(self.length());
        if self.missing && len != 0 {
            return None;
        }
        let count = len.min(self.data.len());
        copy_payload(self.data, src, count);
        Some(count as u32)
    }

    fn read<const N: usize>(&self) -> Option<[u8; N]> {
        if self.setup[0] & 0x80 != 0 || self.length() < N {
            return None;
        }
        self.data.first_chunk().copied()
    }
}

impl State {
    pub fn init(&mut self, port: u32, desc: &mut Descriptors) {
        desc.device[10..12].copy_from_slice(&descriptors::product_id(port));
        self.configuration = 0;
        self.alternate = 0;
        self.error = 0;
        self.ae_mode = 2;
        self.exposure = 166;
        self.brightness = 0;
        self.gain = 100;
        self.committed = false;
        self.probe = defaults(1);
        self.commit = defaults(1);
    }

    fn standard(
        &mut self,
        req: &mut Request<'_>,
        desc: &Descriptors,
        strings: Strings<'_>,
    ) -> Option<u32> {
        let [_, request, value, kind, interface, ..] = req.setup;
        match request {
            0 => req.reply(&[0, 0]),
            1 | 3 | 5 => Some(0), // clear/set feature or set address
            6 => match (kind, value) {
                (1, _) => req.reply(&desc.device),
                (6, _) => req.reply(&desc.qualifier),
                (2, 0) => req.reply(&desc.config),
                (3, 0) => req.reply(&[4, 3, 9, 4]),
                (3, 1..=3) => {
                    let ascii = match value {
                        1 => b"Raspberry Pi".as_slice(),
                        2 => strings.product,
                        _ => strings.serial,
                    };
                    let mut bytes = [0; 128];
                    let len = string_descriptor(ascii, &mut bytes);
                    req.reply(bytes.get(..len)?)
                }
                _ => None,
            },
            8 => req.reply(&[self.configuration]),
            9 if value <= 1 => {
                self.configuration = value;
                Some(0)
            }
            10 => req.reply(&[if interface == 1 { self.alternate } else { 0 }]),
            11 if interface <= 1 && value == 0 => {
                if interface == 1 {
                    self.alternate = 0;
                }
                Some(0)
            }
            _ => None,
        }
    }

    fn streaming(&mut self, req: &mut Request<'_>, commit: bool, fx: &mut Effects) -> Option<u32> {
        match req.setup[1] {
            SET_CUR => {
                let Some(mut control) = req.read::<26>() else {
                    self.error = OUT_OF_RANGE;
                    return None;
                };
                sanitize(&mut control);
                self.probe = control;
                if commit {
                    self.commit = control;
                    self.committed = true;
                    fx.commit_changed = true;
                    fx.frame = control[3];
                }
                self.error = 0;
                Some(26)
            }
            GET_LEN => req.reply(&[26, 0]),
            GET_INFO => req.reply(&[3]),
            GET_CUR | GET_MIN | GET_MAX | GET_DEF => {
                self.error = 0;
                match req.setup[1] {
                    GET_CUR => req.reply(if commit { &self.commit } else { &self.probe }),
                    GET_MAX => req.reply(&defaults(2)),
                    _ => req.reply(&defaults(1)),
                }
            }
            _ => {
                self.error = INVALID_REQUEST;
                None
            }
        }
    }

    pub fn handle(
        &mut self,
        req: &mut Request<'_>,
        desc: &Descriptors,
        strings: Strings<'_>,
        fx: &mut Effects,
    ) -> Option<u32> {
        *fx = Effects::default();
        let [kind, request, _, selector, iface, entity, ..] = req.setup;
        match (kind >> 5) & 3 {
            0 => return self.standard(req, desc, strings),
            1 => {}
            _ => return None,
        }
        match (iface, entity, selector) {
            (1, _, 1 | 2) => self.streaming(req, selector == 2, fx),
            (0, 0, 2) if request == GET_CUR => req.reply(&[self.error]),
            (0, 1, 2) => match request {
                SET_CUR => {
                    let [mode] = req.read()?;
                    if !matches!(mode, 1 | 2) {
                        self.error = OUT_OF_RANGE;
                        return None;
                    }
                    self.ae_mode = mode;
                    fx.ae_changed = true;
                    fx.auto = mode == 2;
                    Some(1)
                }
                GET_INFO | GET_RES => req.reply(&[3]),
                GET_DEF => req.reply(&[2]),
                GET_CUR => req.reply(&[self.ae_mode]),
                _ => None,
            },
            (0, 1, 4) => match request {
                SET_CUR => {
                    self.exposure = u32::from_le_bytes(req.read()?).clamp(1, 330);
                    fx.exposure = self.exposure;
                    fx.exposure_lines = exposure_lines(self.exposure, FRAME_LINES);
                    fx.exposure_changed = true;
                    Some(4)
                }
                GET_INFO => req.reply(&[3]),
                _ => {
                    let value = match request {
                        GET_CUR => self.exposure,
                        GET_MIN | GET_RES => 1,
                        GET_MAX => 330,
                        GET_DEF => 166,
                        _ => return None,
                    };
                    req.reply(&value.to_le_bytes())
                }
            },
            (0, 2, 2) => match request {
                SET_CUR => {
                    self.brightness = i16::from_le_bytes(req.read()?).clamp(-64, 64);
                    Some(2)
                }
                GET_INFO => req.reply(&[3]),
                _ => {
                    let value = match request {
                        GET_CUR => self.brightness,
                        GET_MIN => -64,
                        GET_MAX => 64,
                        GET_RES => 1,
                        GET_DEF => 0,
                        _ => return None,
                    };
                    req.reply(&value.to_le_bytes())
                }
            },
            (0, 2, 4) => match request {
                SET_CUR => {
                    self.gain = u16::from_le_bytes(req.read()?).clamp(100, 1067);
                    fx.gain = self.gain;
                    fx.gain_x256 = u32::from(self.gain) * 256 / 100;
                    fx.gain_changed = true;
                    Some(2)
                }
                GET_INFO => req.reply(&[3]),
                _ => {
                    let value = match request {
                        GET_CUR => self.gain,
                        GET_MIN | GET_DEF => 100,
                        GET_MAX => 1067,
                        GET_RES => 1,
                        _ => return None,
                    };
                    req.reply(&value.to_le_bytes())
                }
            },
            _ => {
                self.error = INVALID_CONTROL;
                None
            }
        }
    }
}

fn exposure_lines(exposure: u32, vts: u16) -> u32 {
    sensor::clamp_exposure(exposure.wrapping_mul(vts.into()) / 333, vts).into()
}

#[repr(C)]
#[derive(Default)]
pub struct Framer {
    pub fid: u8,
    pub offset: u32,
    pub pts: u32,
    pub sof_counter: u16,
    pub frames: u64,
}

impl Framer {
    pub fn bulk(&mut self, frame: &[u8], output: &mut [u8], clock: u32, sof: u16) -> (u32, bool) {
        if frame.is_empty() || output.len() <= 12 {
            return (0, false);
        }
        if self.offset == 0 {
            self.pts = clock;
        }
        let remaining = frame.get(self.offset as usize..).unwrap_or(&[]);
        let take = remaining.len().min(output.len() - 12);
        let eof = take == remaining.len();
        output[0] = 12;
        output[1] = 0x8c | (self.fid & 1) | if eof { 2 } else { 0 };
        output[2..6].copy_from_slice(&self.pts.to_le_bytes());
        output[6..10].copy_from_slice(&clock.to_le_bytes());
        output[10..12].copy_from_slice(&(sof & 0x7ff).to_le_bytes());
        copy_payload(&mut output[12..], remaining, take);
        if eof {
            self.offset = 0;
            self.fid ^= 1;
            self.frames = self.frames.wrapping_add(1);
        } else {
            self.offset += take as u32;
        }
        (12 + take as u32, eof)
    }
}
