//! WCL scan request validation, channel selection and firmware result matching.
use super::{
    CHANNEL_STRIDE, FIRMWARE_CHANNELS, Inventory, SCAN_BYTES, le32, primary_scan_chanspec,
};
use crate::station::{MAX_CHANNELS, MAX_SSIDS};
#[cfg(target_os = "none")]
use crate::station::{ScanBss, matches_bssid};
use core::mem::MaybeUninit;

const SSID_STRIDE: usize = 56;

pub struct Channel {
    #[cfg(test)]
    pub version: u32,
    pub number: u32,
    pub flags: u32,
}

pub fn channel_at(records: &[u8], index: u32) -> Option<Channel> {
    let record = records
        .as_chunks::<CHANNEL_STRIDE>()
        .0
        .get(index as usize)?;
    Some(Channel {
        #[cfg(test)]
        version: le32(record)?,
        number: le32(&record[4..])?,
        flags: le32(&record[8..])?,
    })
}

pub fn ssid_at(records: &[u8], index: u32) -> Option<&[u8]> {
    let record = records.as_chunks::<SSID_STRIDE>().0.get(index as usize)?;
    let length = le32(&record[4..])? as usize;
    record[8..40].get(..length)
}

pub struct ScanRequest<'a> {
    pub private_address: bool,
    pub scan_type: u32,
    pub bssid: &'a [u8; 6],
    pub channel_count: u32,
    pub ssid_count: u32,
    pub name: &'a [u8],
    pub channels: &'a [u8],
    pub ssids: &'a [u8],
}

pub fn scan_request(wire: &[u8]) -> Option<ScanRequest<'_>> {
    let wire: &[u8; SCAN_BYTES] = wire.try_into().ok()?;
    let channel_count = le32(&wire[0x54..])?;
    let ssid_count = le32(&wire[0x1318..])?;
    let name_length = le32(&wire[0x1c..])?;
    if channel_count as usize > MAX_CHANNELS || ssid_count as usize > MAX_SSIDS {
        return None;
    }
    let ssids = wire[0x131c..].get(..ssid_count as usize * SSID_STRIDE)?;
    for index in 0..ssid_count {
        ssid_at(ssids, index)?;
    }
    Some(ScanRequest {
        private_address: wire[4] != 0,
        scan_type: le32(&wire[0x40..])?,
        bssid: wire[0x14..].first_chunk()?,
        channel_count,
        ssid_count,
        name: wire[0x20..0x40].get(..name_length as usize)?,
        channels: wire[0x58..0x1318].get(..channel_count as usize * CHANNEL_STRIDE)?,
        ssids,
    })
}

pub struct Target {
    pub active: bool,
    pub single: bool,
    pub channel_count: u32,
}

impl Target {
    // An explicit list takes precedence over the optional directed name.
    // Empty records in that list are wildcard entries.
    pub fn names<'a>(
        &self,
        name: &'a [u8],
        records: &'a [u8],
        count: u32,
        mut emit: impl FnMut(usize, &'a [u8]),
    ) -> bool {
        if self.channel_count == 0 {
            return false;
        }
        if self.single {
            emit(0, name);
        } else {
            for index in 0..count {
                let Some(ssid) = ssid_at(records, index) else {
                    return false;
                };
                emit(index as usize, ssid);
            }
        }
        true
    }
}

pub fn scan_target(
    scan_type: u32,
    has_name: bool,
    channel_count: u32,
    ssid_count: u32,
    requested: &[u8],
    allowed: &Inventory,
    channels: &mut [MaybeUninit<u16>; FIRMWARE_CHANNELS],
) -> Option<Target> {
    if channel_count as usize > MAX_CHANNELS || ssid_count as usize > MAX_SSIDS {
        return None;
    }
    // Directed scans can reveal hidden network names. Only type 1 requests
    // with a name or list are active, and the list replaces a single name.
    let active = scan_type == 1 && (has_name || ssid_count != 0);
    let mut selected = 0;
    let mut slots = channels.iter_mut();
    for allowed in allowed.channels() {
        if channel_count != 0
            && !(0..channel_count).any(|i| {
                channel_at(requested, i).is_some_and(|channel| {
                    primary_scan_chanspec(channel.number, channel.flags) == allowed.chanspec
                })
            })
        {
            continue;
        }
        if let Some(slot) = slots.next() {
            slot.write(allowed.chanspec);
            selected += 1;
        }
    }
    Some(Target {
        active,
        single: active && ssid_count == 0,
        channel_count: selected,
    })
}

// Filter the result against the original SSID list.
// A single directed name influences probing only, even when the list is empty.
#[cfg(target_os = "none")]
pub fn matches_scan(wanted: &[u8; 6], ssids: &[u8], channels: &[u16], bss: &ScanBss<'_>) -> bool {
    let wanted = if *wanted == [0xff; 6] {
        &[0; 6]
    } else {
        wanted
    };
    if !matches_bssid(wanted, bss.bssid) || !channels.contains(&super::scan_channel(bss.chanspec)) {
        return false;
    }
    ssids.is_empty()
        || ssids.as_chunks::<SSID_STRIDE>().0.iter().any(|record| {
            ssid_at(record, 0).is_some_and(|name| name.is_empty() || name == bss.ssid)
        })
}

pub fn scan_status(status: u32) -> u32 {
    match status {
        0 => 0,
        1..=255 => 0xe0820400 | status,
        _ => 0xe3ff8100,
    }
}
