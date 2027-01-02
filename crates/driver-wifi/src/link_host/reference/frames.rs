//! Independent hosted SDPCM and BCDC reference. Translated from
//! drivers/wifi/cyw43455_{control,station}.hpp at 8b43f3b2. Credit handling
//! follows ControlLink::update_credits in cyw43455_link.cpp at 88951d6f.
#![forbid(unsafe_code)]

use crate::control::{Glom, Header};

pub(crate) fn credit(sequence: u8, reported: u8) -> u8 {
    let advance = reported.wrapping_sub(sequence);
    if advance > 0x40 {
        return sequence.wrapping_add(2);
    }
    reported
}

fn padded(size: u32) -> u32 {
    size.wrapping_add(511) & !511
}

pub(crate) fn remaining(bytes: u32, limit: u32) -> u32 {
    if bytes <= 64 {
        return 0;
    }
    let tail = bytes - 64;
    if tail > 512 && padded(tail).wrapping_add(64) <= limit {
        return padded(tail);
    }
    tail.wrapping_add(3) & !3
}

pub(crate) fn header(bytes: &[u8], limit: u32) -> Option<Header> {
    if bytes.len() < 12 {
        return None;
    }
    let tag = u32::from_le_bytes(bytes[..4].try_into().ok()?);
    let size = tag as u16;
    if (tag >> 16) as u16 != !size
        || size < 12
        || u32::from(size) > limit
        || bytes[7] < 12
        || u16::from(bytes[7]) > size
    {
        return None;
    }
    Some(Header {
        size,
        channel: bytes[5] & 15,
        offset: bytes[7],
        credit: bytes[9],
        flow: bytes[8],
        descriptor: bytes[5] & 0x80 != 0,
    })
}

pub(crate) fn descriptor(glom: &mut Glom, bytes: &[u8]) -> bool {
    glom.count = 0;
    glom.bytes = 0;
    if bytes.is_empty() || bytes.len() & 1 != 0 || bytes.len() > 128 {
        return false;
    }
    for offset in (0..bytes.len()).step_by(2) {
        let length = u16::from_le_bytes([bytes[offset], bytes[offset + 1]]);
        let minimum = if offset == 0 { 24 } else { 12 };
        if length < minimum || length > 2048 || u32::from(length) > 32768 - glom.bytes {
            return false;
        }
        glom.segments[glom.count as usize] = length;
        glom.count += 1;
        glom.bytes += u32::from(length);
    }
    true
}

pub(crate) fn subframe(bytes: &[u8]) -> Option<Header> {
    let frame = header(bytes, 2048)?;
    if usize::from(frame.size) > bytes.len() || frame.descriptor || !matches!(frame.channel, 1 | 2)
    {
        return None;
    }
    Some(frame)
}

pub(crate) fn aggregate(glom: &Glom, bytes: &[u8]) -> Option<Header> {
    let segments = glom.segments.get(..glom.count as usize)?;
    if *segments.first()? < 24 {
        return None;
    }
    let outer = header(bytes.get(..glom.bytes as usize)?, 32768)?;
    if outer.channel != 3
        || outer.descriptor
        || padded(u32::from(outer.size)) != padded(glom.bytes)
        || u16::from(outer.offset) > segments[0] - 12
    {
        return None;
    }
    let mut offset = usize::from(outer.offset);
    for (index, &size) in segments.iter().enumerate() {
        let adjustment = if index == 0 { offset } else { 0 };
        let end = offset + usize::from(size) - adjustment;
        let frame = subframe(bytes.get(offset..end)?)?;
        if offset + usize::from(frame.size) > usize::from(outer.size) {
            return None;
        }
        offset = end;
    }
    Some(outer)
}

pub(crate) fn pack_header(output: &mut [u8; 12], size: u16, sequence: u8) {
    output[..2].copy_from_slice(&size.to_le_bytes());
    output[2..4].copy_from_slice(&(!size).to_le_bytes());
    output[4..].fill(0);
    output[4] = sequence;
    output[7] = 12;
}

pub(crate) fn pack_bcdc(command: u32, bytes: u32, id: u16, set: bool) -> [u8; 16] {
    let mut output = [0; 16];
    output[..4].copy_from_slice(&command.to_le_bytes());
    output[4..8].copy_from_slice(&bytes.to_le_bytes());
    let flags = (u32::from(id) << 16) | if set { 2 } else { 0 };
    output[8..12].copy_from_slice(&flags.to_le_bytes());
    output
}

pub(crate) fn match_bcdc(message: &[u8], command: u32, id: u16) -> Option<(u32, bool)> {
    if message.len() < 16 || message[..4] != command.to_le_bytes() {
        return None;
    }
    let flags = u32::from_le_bytes(message[8..12].try_into().ok()?);
    if flags >> 16 != u32::from(id) || flags & 0xf000 != 0 {
        return None;
    }
    let status = if flags & 1 != 0 {
        u32::from_le_bytes(message[12..16].try_into().ok()?)
    } else {
        0
    };
    Some((status, flags & 1 == 0 || status != 0))
}

// Precedence bits from brcmf_map_prio_to_prec in Raspberry Pi Linux.
// https://github.com/raspberrypi/linux/blob/73f9ff1d14b6117a23b9e089aa1481598ac8eb66/drivers/net/wireless/broadcom/brcm80211/brcmfmac/cfg80211.c
pub(crate) fn flow_stopped(flow: u8, category: u8) -> bool {
    let precedence = [2, 0, 5, 6][usize::from(category)];
    flow & (1 << precedence) != 0
}

pub(crate) fn pack_station_data(frame: &mut [u8; 16], size: u16, sequence: u8, category: u8) {
    pack_header(frame.first_chunk_mut().unwrap(), size, sequence);
    frame[5] = 2;
    frame[12] = 0x20;
    frame[13] = [0, 1, 5, 6][usize::from(category)];
    frame[14..].fill(0);
}

pub(crate) fn eapol_frame(frame: &[u8]) -> bool {
    frame.len() >= 18
        && frame[12..14] == [0x88, 0x8e]
        && usize::from(u16::from_be_bytes([frame[16], frame[17]])) <= frame.len() - 18
}
