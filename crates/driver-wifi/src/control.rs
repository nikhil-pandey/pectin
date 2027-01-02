//! SDPCM and BCDC framing. The driver owns FIFO reads and delivers validated frames.

const HEADER: usize = 12;
#[cfg(any(test, target_os = "none", native_wifi_link))]
pub(super) const BLOCK: u32 = 512;
#[cfg(any(test, target_os = "none", all(native_wifi_link, not(native_wifi_cpp))))]
const FIRST_READ: u32 = 64;
#[cfg(any(test, target_os = "none", native_wifi_link))]
pub(super) const FRAME_LIMIT: u32 = 2048;
#[cfg(any(test, target_os = "none", native_wifi_link))]
pub const GLOM_LIMIT: u32 = 32768;

#[cfg(any(test, target_os = "none", native_wifi_link))]
pub(super) fn round_block(bytes: u32) -> u32 {
    bytes.wrapping_add(BLOCK - 1) & !(BLOCK - 1)
}

#[cfg(any(test, target_os = "none", all(native_wifi_link, not(native_wifi_cpp))))]
pub fn remaining(bytes: u32, capacity: u32) -> u32 {
    let tail = bytes.saturating_sub(FIRST_READ);
    let padded = round_block(tail);
    if tail > BLOCK && padded.wrapping_add(FIRST_READ) <= capacity {
        return padded;
    }
    tail.wrapping_add(3) & !3
}

pub fn pack_header(frame: &mut [u8; HEADER], size: u16, sequence: u8) {
    let [lo, hi] = size.to_le_bytes();
    *frame = [lo, hi, !lo, !hi, sequence, 0, 0, HEADER as u8, 0, 0, 0, 0];
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Header {
    pub size: u16,
    pub channel: u8,
    pub offset: u8,
    pub credit: u8,
    pub flow: u8,
    pub descriptor: bool,
}

#[cfg(any(test, target_os = "none", all(native_wifi_link, not(native_wifi_cpp))))]
pub fn header(bytes: &[u8], limit: u32) -> Option<Header> {
    let frame = bytes.first_chunk::<HEADER>()?;
    let size = u16::from_le_bytes([frame[0], frame[1]]);
    let inverse = u16::from_le_bytes([frame[2], frame[3]]);
    if !size != inverse
        || size < HEADER as u16
        || u32::from(size) > limit
        || frame[7] < HEADER as u8
        || u16::from(frame[7]) > size
    {
        return None;
    }
    Some(Header {
        size,
        channel: frame[5] & 15,
        offset: frame[7],
        credit: frame[9],
        flow: frame[8],
        descriptor: frame[5] & 0x80 != 0,
    })
}

#[repr(C)]
pub struct Glom {
    pub segments: [u16; 64],
    pub count: u32,
    pub bytes: u32,
}

#[cfg(any(test, target_os = "none", all(native_wifi_link, not(native_wifi_cpp))))]
impl Glom {
    pub fn parse(&mut self, descriptor: &[u8]) -> bool {
        self.count = 0;
        self.bytes = 0;
        if descriptor.is_empty() || !descriptor.len().is_multiple_of(2) || descriptor.len() > 128 {
            return false;
        }
        for (segment, &pair) in self.segments.iter_mut().zip(descriptor.as_chunks::<2>().0) {
            let length = u16::from_le_bytes(pair);
            let minimum = if self.count == 0 { 2 * HEADER } else { HEADER };
            if length < minimum as u16
                || u32::from(length) > FRAME_LIMIT
                || u32::from(length) > GLOM_LIMIT - self.bytes
            {
                return false;
            }
            *segment = length;
            self.count += 1;
            self.bytes += u32::from(length);
        }
        true
    }

    pub fn validate(&self, buffer: &[u8], outer: Header) -> bool {
        if outer.channel != 3
            || outer.descriptor
            || round_block(u32::from(outer.size)) != round_block(self.bytes)
            || u16::from(outer.offset) + HEADER as u16 > self.segments[0]
        {
            return false;
        }
        let Some(segments) = self.segments.get(..self.count as usize) else {
            return false;
        };
        let mut offset = usize::from(outer.offset);
        let mut end = 0;
        for &length in segments {
            end += usize::from(length);
            let Some(part) = buffer.get(offset..end) else {
                return false;
            };
            let Some(frame) = header(part, FRAME_LIMIT) else {
                return false;
            };
            if !frame.subframe(part.len())
                || offset + usize::from(frame.size) > usize::from(outer.size)
            {
                return false;
            }
            offset = end;
        }
        true
    }
}

#[cfg(any(test, target_os = "none", all(native_wifi_link, not(native_wifi_cpp))))]
impl Header {
    pub fn subframe(self, segment: usize) -> bool {
        usize::from(self.size) <= segment && !self.descriptor && matches!(self.channel, 1 | 2)
    }
}

pub fn pack_bcdc(command: u32, bytes: u32, id: u16, set: bool) -> [u8; 16] {
    let mut header = [0; 16];
    header[..4].copy_from_slice(&command.to_le_bytes());
    header[4..8].copy_from_slice(&bytes.to_le_bytes());
    header[8] = if set { 2 } else { 0 };
    header[10..12].copy_from_slice(&id.to_le_bytes());
    header
}

/// A matching error response with status zero updates the status but is invalid.
pub fn match_bcdc(message: &[u8], command: u32, id: u16) -> Option<(u32, bool)> {
    let [cmd, _, flags, status] = *message.as_chunks::<4>().0.first_chunk::<4>()?;
    let flags = u32::from_le_bytes(flags);
    if u32::from_le_bytes(cmd) != command || flags >> 16 != u32::from(id) || flags & 0xf000 != 0 {
        return None;
    }
    if flags & 1 == 0 {
        return Some((0, true));
    }
    let status = u32::from_le_bytes(status);
    Some((status, status != 0))
}

#[cfg(any(target_os = "none", all(native_wifi_link, not(native_wifi_cpp))))]
pub fn credit(sequence: u8, reported: u8) -> u8 {
    if reported.wrapping_sub(sequence) > 0x40 {
        sequence.wrapping_add(2)
    } else {
        reported
    }
}

#[cfg(any(target_os = "none", all(native_wifi_link, not(native_wifi_cpp))))]
pub fn descriptor(glom: &mut Glom, bytes: &[u8]) -> bool {
    glom.parse(bytes)
}

#[cfg(any(target_os = "none", all(native_wifi_link, not(native_wifi_cpp))))]
pub fn aggregate(glom: &Glom, bytes: &[u8]) -> Option<Header> {
    let outer = header(bytes, GLOM_LIMIT)?;
    glom.validate(bytes, outer).then_some(outer)
}

#[cfg(any(target_os = "none", all(native_wifi_link, not(native_wifi_cpp))))]
pub fn subframe(bytes: &[u8]) -> Option<Header> {
    let frame = header(bytes, FRAME_LIMIT)?;
    frame.subframe(bytes.len()).then_some(frame)
}
