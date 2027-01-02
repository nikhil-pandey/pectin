//! Independent hosted reference from drivers/wifi/cyw43455_{scan,station}.hpp
//! at 8b43f3b2. Returned views borrow only the supplied frame.
#![forbid(unsafe_code)]

use crate::station::{BdcFrame, FirmwareEvent, SaeRequest, ScanBss};
use core::mem::MaybeUninit;

pub(crate) fn parse_bdc(bytes: &[u8]) -> Option<BdcFrame<'_>> {
    if bytes.len() < 4 || bytes[0] >> 4 != 2 {
        return None;
    }
    let offset = 4 + 4 * usize::from(bytes[3]);
    if offset > bytes.len() || bytes.len() - offset < 14 {
        return None;
    }
    Some(BdcFrame {
        ethernet: &bytes[offset..],
        interface: bytes[2] & 15,
    })
}

pub(crate) fn parse_firmware_event(frame: &[u8]) -> Option<FirmwareEvent<'_>> {
    if frame.len() < 72
        || frame[12..14] != [0x88, 0x6c]
        || frame[14..16] != [0x80, 1]
        || frame[19..22] != [0, 0x10, 0x18]
        || frame[22..24] != [0, 1]
    {
        return None;
    }
    let message = &frame[24..];
    let length = u32::from_be_bytes(message[20..24].try_into().ok()?) as usize;
    if length > frame.len() - 72 {
        return None;
    }
    Some(FirmwareEvent {
        kind: u32::from_be_bytes(message[4..8].try_into().ok()?),
        status: u32::from_be_bytes(message[8..12].try_into().ok()?),
        reason: u32::from_be_bytes(message[12..16].try_into().ok()?),
        flags: u16::from_be_bytes([message[2], message[3]]),
        interface: message[46],
        bsscfg: message[47],
        peer: message[24..30].try_into().ok()?,
        payload: &frame[72..72 + length],
    })
}

pub(crate) fn pack_escan<'a>(
    output: &mut [MaybeUninit<u8>],
    version2: bool,
    id: u16,
    active: bool,
    channels: &[u16],
    names: impl ExactSizeIterator<Item = Option<&'a [u8]>>,
) -> Option<u32> {
    if channels.len() > 400 || names.len() > 10 {
        return None;
    }
    let count = if active && names.len() == 0 {
        1
    } else {
        names.len()
    };
    let channel_bytes = (channels.len() * 2 + 3) & !3;
    let fixed = if version2 { 80 } else { 72 };
    let bytes = fixed + channel_bytes + count * 36;
    let mut command = [0; 1240];
    command[0] = if version2 { 2 } else { 1 };
    command[4] = 1;
    command[6..8].copy_from_slice(&id.to_le_bytes());
    if version2 {
        command[8] = 2;
        command[10..12].copy_from_slice(&((bytes - 8) as u16).to_le_bytes());
    }
    let scan = &mut command[if version2 { 12 } else { 8 }..];
    scan[36..42].fill(0xff);
    scan[42] = 2;
    scan[if version2 { 44 } else { 43 }] = u8::from(!active);
    let dwell = if version2 { 48 } else { 44 };
    scan[dwell..dwell + 16].fill(0xff);
    let counts = (count as u32) << 16 | channels.len() as u32;
    command[fixed - 4..fixed].copy_from_slice(&counts.to_le_bytes());
    for (index, channel) in channels.iter().enumerate() {
        let offset = fixed + 2 * index;
        command[offset..offset + 2].copy_from_slice(&channel.to_le_bytes());
    }
    for (index, name) in names.enumerate() {
        let name = name?;
        if name.len() > 32 {
            return None;
        }
        let offset = fixed + channel_bytes + index * 36;
        command[offset..offset + 4].copy_from_slice(&(name.len() as u32).to_le_bytes());
        command[offset + 4..offset + 4 + name.len()].copy_from_slice(name);
    }
    for (slot, byte) in output.get_mut(..bytes)?.iter_mut().zip(command) {
        slot.write(byte);
    }
    Some(bytes as u32)
}

fn valid_elements(mut elements: &[u8]) -> bool {
    while !elements.is_empty() {
        if elements.len() < 2 {
            return false;
        }
        let next = 2 + usize::from(elements[1]);
        if next > elements.len() {
            return false;
        }
        elements = &elements[next..];
    }
    true
}

fn le16(bytes: &[u8], offset: usize) -> u16 {
    u16::from_le_bytes([bytes[offset], bytes[offset + 1]])
}

fn le32(bytes: &[u8], offset: usize) -> u32 {
    u32::from(le16(bytes, offset)) | u32::from(le16(bytes, offset + 2)) << 16
}

pub(crate) fn parse_bss(payload: &[u8], id: Option<u16>) -> Option<ScanBss<'_>> {
    let bss = if let Some(id) = id {
        if payload.len() < 12 || le16(payload, 8) != id || le16(payload, 10) != 1 {
            return None;
        }
        let length = le32(payload, 0) as usize;
        if length < 20 || length > payload.len() || le32(payload, 16) as usize != length - 12 {
            return None;
        }
        &payload[12..length]
    } else {
        payload
    };
    if bss.len() < 128 {
        return None;
    }
    let size = le32(bss, 4) as usize;
    if le32(bss, 0) != 109 || size < 128 || size > bss.len() || bss[18] > 32 || le32(bss, 52) > 16 {
        return None;
    }
    let offset = usize::from(le16(bss, 116));
    let bytes = le32(bss, 120) as usize;
    if offset > size || bytes > size - offset || (bytes != 0 && offset < 128) {
        return None;
    }
    let elements = &bss[offset..offset + bytes];
    if !valid_elements(elements) {
        return None;
    }
    Some(ScanBss {
        bssid: bss[8..14].try_into().ok()?,
        chanspec: le16(bss, 72),
        control_channel: bss[88],
        rssi: le16(bss, 78) as i16,
        phy_noise: bss[80] as i8,
        snr: le16(bss, 124) as i16,
        firmware_flags: bss[96],
        beacon_interval: le16(bss, 14),
        capability: le16(bss, 16),
        ssid: &bss[19..19 + usize::from(bss[18])],
        information_elements: elements,
    })
}

pub(crate) fn unicast_bssid(peer: &[u8; 6]) -> bool {
    peer[0] & 1 == 0 && peer != &[0; 6]
}

pub(crate) fn parse_sae_request(payload: &[u8], ssid: &[u8], peer: &[u8; 6]) -> SaeRequest {
    if payload.len() < 60
        || ssid.is_empty()
        || ssid.len() > 32
        || payload[2..8] != *peer
        || le32(payload, 8) as usize != ssid.len()
        || payload[12..12 + ssid.len()] != *ssid
    {
        return SaeRequest::Invalid;
    }
    match le16(payload, 0) {
        2 => SaeRequest::Abort,
        0 | 1 => SaeRequest::Start,
        _ => SaeRequest::Invalid,
    }
}

pub(crate) fn sae_event_body(payload: &[u8]) -> Option<&[u8]> {
    if !(46..=552).contains(&payload.len())
        || le16(payload, 16) & 0xfc != 0xb0
        || le16(payload, 40) != 3
    {
        return None;
    }
    Some(&payload[40..])
}
