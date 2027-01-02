//! CYW43455 channels, 26B131 WCL requests and Skywalk frame limits.
#![forbid(unsafe_code)]

use core::mem::MaybeUninit;

#[cfg(any(test, target_os = "none"))]
use crate::station::copy_field;
use crate::station::{MAX_CHANNELS, MAX_SSIDS, ScanBss, matches_bssid, unicast_bssid, valid_ies};

const MHZ20: u16 = 0x02;
const MHZ40: u16 = 0x04;
const GHZ2: u16 = 0x08;
const GHZ5: u16 = 0x10;
#[cfg(any(test, target_os = "none"))]
pub(crate) const ACTIVE: u16 = 0x80;
#[cfg(any(test, target_os = "none"))]
pub(crate) const DFS: u16 = 0x100;
const EXTENSION_ABOVE: u16 = 0x200;
const MHZ80: u16 = 0x400;

pub const FIRMWARE_CHANNELS: usize = 14 + (196 - 34 + 1);
pub const SUPPORTED_BYTES: usize = 0x12d8;
pub const SCAN_BYTES: usize = 0x1550;
pub const JOIN_BYTES: usize = 0x6fc;
const INCLUDE_OFFSET: usize = 0x12c8;
const CHANNEL_STRIDE: usize = 12;
const SSID_STRIDE: usize = 56;
const CANDIDATE_STRIDE: usize = 18;
pub const BEACON_HEADER: usize = 0x44;
pub const BEACON_IE_MAX: usize = 2048;

#[repr(C)]
#[derive(Clone, Copy)]
pub struct FirmwareChannel {
    pub chanspec: u16,
    pub flags: u16,
    pub widths: u16,
}

#[repr(C)]
pub struct Inventory {
    pub count: u32,
    pub country: [u8; 4],
    pub entries: [FirmwareChannel; FIRMWARE_CHANNELS],
}

impl Inventory {
    fn channels(&self) -> &[FirmwareChannel] {
        self.entries.get(..self.count as usize).unwrap_or_default()
    }
}

fn le32(bytes: &[u8]) -> Option<u32> {
    Some(u32::from_le_bytes(*bytes.first_chunk()?))
}

fn put(destination: &mut [MaybeUninit<u8>], bytes: &[u8]) {
    for (out, byte) in destination.iter_mut().zip(bytes) {
        out.write(*byte);
    }
}

// Firmware API >= 2 and the Apple 26B131 reader share this 2.4/5 GHz encoding.
pub fn primary_channel(chanspec: u16) -> u32 {
    let band = chanspec & 0xc000;
    let width = (chanspec >> 11) & 7;
    let sideband = (chanspec >> 8) & 7;
    if !matches!(band, 0 | 0xc000) || !(2..=5).contains(&width) || (band == 0 && width > 3) {
        return 0;
    }
    let subchannels = 1 << (width - 2);
    if sideband >= subchannels {
        return 0;
    }
    let center = chanspec & 0xff;
    let primary = (center + 4 * sideband) as i32 - 2 * i32::from(subchannels - 1);
    match (band, primary) {
        (0, 1..=14) | (0xc000, 15..=196) => primary as u32,
        _ => 0,
    }
}

pub fn primary_scan_chanspec(number: u32, flags: u32) -> u16 {
    match (flags as u16 & (GHZ2 | GHZ5), number) {
        (GHZ2, 1..=14) => 0x1000 | number as u16,
        (GHZ5, 34..=196) => 0xd000 | number as u16,
        _ => 0,
    }
}

fn scan_channel(chanspec: u16) -> u16 {
    let band = if chanspec & 0xc000 == 0xc000 {
        GHZ5
    } else {
        GHZ2
    };
    primary_scan_chanspec(primary_channel(chanspec), band.into())
}

#[cfg(any(test, target_os = "none"))]
pub fn wide_channel_flag(spec: u32) -> u16 {
    match (spec >> 11) & 7 {
        3 if spec & 0x700 != 0 => MHZ40,
        3 => EXTENSION_ABOVE,
        4 => MHZ80,
        _ => 0,
    }
}

// The firmware list may put wider channels before the corresponding primary.
#[cfg(any(test, target_os = "none"))]
pub fn parse_channels(wire: &[u8], out: &mut Inventory) -> bool {
    out.count = 0;
    let Some((count, records)) = wire.split_first_chunk::<4>() else {
        return false;
    };
    let count = u32::from_le_bytes(*count) as usize;
    let (specs, _) = records.as_chunks::<4>();
    let Some(specs) = specs.get(..count) else {
        return false;
    };
    let mut seen = [0u64; 4];
    for &record in specs {
        let spec = u32::from_le_bytes(record);
        let number = spec & 0xff;
        let band = if spec & 0xc000 == 0 { GHZ2 } else { GHZ5 };
        let primary = primary_scan_chanspec(number, band.into());
        let word = &mut seen[(number >> 6) as usize];
        let bit = 1u64 << (number & 63);
        if primary == 0 || spec != u32::from(primary) || *word & bit != 0 {
            continue;
        }
        *word |= bit;
        let Some(entry) = out.entries.get_mut(out.count as usize) else {
            break;
        };
        *entry = FirmwareChannel {
            chanspec: primary,
            flags: band | MHZ20,
            widths: 0,
        };
        out.count += 1;
    }
    for &record in specs {
        let spec = u32::from_le_bytes(record);
        let Ok(chanspec) = u16::try_from(spec) else {
            continue;
        };
        let primary = primary_channel(chanspec);
        let width = wide_channel_flag(spec);
        if primary == 0 || width == 0 {
            continue;
        }
        for channel in out.entries.iter_mut().take(out.count as usize) {
            if u32::from(channel.chanspec & 0xff) == primary {
                channel.widths |= width;
            }
        }
    }
    out.count != 0
}

#[cfg(any(test, target_os = "none"))]
pub fn firmware_scan_flags(mut flags: u16, info: u32) -> u16 {
    const VALID: u32 = 3; // per_chan_info hardware and software validity
    const RADAR: u32 = 1 << 3;
    const TX_RESTRICTED: u32 = RADAR | (1 << 4) | (1 << 5) | (1 << 6);
    if info & VALID != VALID {
        return 0;
    }
    if info & RADAR != 0 {
        flags |= DFS;
    }
    if info & TX_RESTRICTED == 0 {
        flags |= ACTIVE;
    }
    flags
}

#[cfg(any(test, target_os = "none"))]
pub fn firmware_country(data: &[u8]) -> Option<[u8; 4]> {
    let &[a, b, c, end] = data.first_chunk()?;
    let valid = |byte: u8| byte.is_ascii_uppercase() || byte.is_ascii_digit();
    (valid(a) && valid(b) && (c == 0 || valid(c)) && end == 0).then_some([a, b, c, end])
}

pub fn country_matches(country: &[u8; 4], requested: Option<&[u8; 3]>) -> bool {
    requested.is_none_or(|code| country[0] != 0 && country[..3] == *code)
}

pub fn supported_channels(
    inventory: &Inventory,
    mut include: u32,
    exclude: u32,
    reply: &mut [MaybeUninit<u8>; SUPPORTED_BYTES],
) -> u32 {
    if include == 0 && exclude == 0 {
        include = u32::MAX;
        put(&mut reply[INCLUDE_OFFSET..], &include.to_le_bytes());
    }
    let mut count = 0u32;
    let mut records = reply[8..INCLUDE_OFFSET]
        .as_chunks_mut::<CHANNEL_STRIDE>()
        .0
        .iter_mut();
    for channel in inventory.channels() {
        let common = channel.flags & !MHZ20;
        // Apple reports one record for each supported width and sideband.
        let widths = [
            (0, channel.flags),
            (MHZ40, common | MHZ40),
            (EXTENSION_ABOVE, common | MHZ40 | EXTENSION_ABOVE),
            (MHZ80, common | MHZ80),
        ];
        for (required, flags) in widths {
            let flags = u32::from(flags);
            if channel.widths & required != required || flags & include == 0 || flags & exclude != 0
            {
                continue;
            }
            let Some(record) = records.next() else {
                break;
            };
            put(record, &1u32.to_le_bytes());
            put(
                &mut record[4..],
                &u32::from(channel.chanspec & 0xff).to_le_bytes(),
            );
            put(&mut record[8..], &flags.to_le_bytes());
            count += 1;
        }
    }
    put(reply, &1u32.to_le_bytes());
    put(&mut reply[4..], &count.to_le_bytes());
    count
}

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

// wifi_native_boot.cpp filters the result against the original SSID list.
// A single directed name influences probing only, even when the list is empty.
pub fn matches_scan(wanted: &[u8; 6], ssids: &[u8], channels: &[u16], bss: &ScanBss<'_>) -> bool {
    let wanted = if *wanted == [0xff; 6] {
        &[0; 6]
    } else {
        wanted
    };
    if !matches_bssid(wanted, bss.bssid) || !channels.contains(&scan_channel(bss.chanspec)) {
        return false;
    }
    ssids.is_empty()
        || ssids.as_chunks::<SSID_STRIDE>().0.iter().any(|record| {
            ssid_at(record, 0).is_some_and(|name| name.is_empty() || name == bss.ssid)
        })
}

#[cfg(any(test, target_os = "none"))]
pub fn write_beacon(bss: &ScanBss<'_>, out: &mut [MaybeUninit<u8>]) -> usize {
    let channel = primary_channel(bss.chanspec);
    if channel == 0
        || (bss.control_channel != 0 && u32::from(bss.control_channel) != channel)
        || !unicast_bssid(bss.bssid)
        || bss.ssid.len() > 32
        || !(-127..=-1).contains(&bss.rssi)
        || bss.information_elements.len() > BEACON_IE_MAX
        || out.len() < BEACON_HEADER + bss.information_elements.len()
        || !valid_ies(bss.information_elements)
    {
        return 0;
    }
    let Some((header, payload)) = out.split_first_chunk_mut::<BEACON_HEADER>() else {
        return 0;
    };
    header.fill(MaybeUninit::new(0));
    put(
        header,
        &(bss.information_elements.len() as u32).to_le_bytes(),
    );
    put(&mut header[4..], &bss.chanspec.to_le_bytes());
    copy_field(&mut header[6..], bss.ssid);
    header[0x26].write(bss.ssid.len() as u8);
    header[0x27].write(channel as u8);
    copy_field(&mut header[0x29..], bss.bssid);
    put(&mut header[0x30..], &i32::from(bss.rssi).to_le_bytes());
    put(&mut header[0x34..], &i16::from(bss.phy_noise).to_le_bytes());
    put(&mut header[0x36..], &bss.snr.to_le_bytes());
    put(&mut header[0x38..], &bss.beacon_interval.to_le_bytes());
    put(&mut header[0x3a..], &bss.capability.to_le_bytes());
    // Version 109 reports the absence of an RSSI measurement. WCL needs the opposite polarity.
    let mut flags = 0x3002 | (u32::from(bss.firmware_flags & 4) << 4);
    if bss.firmware_flags & 0x10 == 0 {
        flags |= 0x4000;
    }
    put(&mut header[0x40..], &flags.to_le_bytes());
    copy_field(payload, bss.information_elements);
    BEACON_HEADER + bss.information_elements.len()
}

pub fn scan_status(status: u32) -> u32 {
    match status {
        0 => 0,
        1..=255 => 0xe0820400 | status,
        _ => 0xe3ff8100,
    }
}

// A zero byte count suppresses the post. The worker lends one buffer for
// the entire scan and WCL copies each published prefix synchronously.
#[cfg(any(test, target_os = "none"))]
#[derive(Default)]
pub struct ScanEvent {
    pub kind: u32,
    pub bytes: u32,
}

#[cfg(any(test, target_os = "none"))]
pub fn scan_event(
    completed: &mut bool,
    bss: Option<&ScanBss<'_>>,
    status: u32,
    storage: &mut [MaybeUninit<u8>; BEACON_HEADER + BEACON_IE_MAX],
) -> ScanEvent {
    if *completed {
        return ScanEvent::default();
    }
    if let Some(bss) = bss {
        ScanEvent {
            kind: 0xc9,
            bytes: write_beacon(bss, storage) as u32,
        }
    } else {
        *completed = true;
        put(storage, &status.to_le_bytes());
        ScanEvent {
            kind: 0xed,
            bytes: 4,
        }
    }
}

pub struct Candidate {
    pub bssid: [u8; 6],
    pub chanspec: u16,
}

pub fn candidate_at(records: &[u8], index: u32) -> Option<Candidate> {
    let record = records
        .as_chunks::<CANDIDATE_STRIDE>()
        .0
        .get(index as usize)?;
    let bssid = *record[4..].first_chunk()?;
    if !unicast_bssid(&bssid) {
        return None;
    }
    Some(Candidate {
        bssid,
        chanspec: u16::from_le_bytes(*record[16..].first_chunk()?),
    })
}

// Scan unique primary channels in candidate order.
pub fn candidate_channels(records: &[u8], channels: &mut [u16; 10]) -> u32 {
    let mut count = 0;
    for record in records.as_chunks::<CANDIDATE_STRIDE>().0.iter().take(10) {
        let Some(candidate) = candidate_at(record, 0) else {
            continue;
        };
        let channel = scan_channel(candidate.chanspec);
        let Some((seen, [next, ..])) = channels.split_at_mut_checked(count) else {
            break;
        };
        if channel != 0 && !seen.contains(&channel) {
            *next = channel;
            count += 1;
        }
    }
    count as u32
}

#[cfg(any(target_os = "none", test))]
pub fn candidate_rank(records: &[u8], count: u32, bssid: &[u8; 6], chanspec: u16) -> u32 {
    let primary = primary_channel(chanspec);
    if primary == 0 {
        return u32::MAX;
    }
    let count = (count as usize).min(records.len() / CANDIDATE_STRIDE);
    for index in 0..count as u32 {
        let Some(candidate) = candidate_at(records, index) else {
            continue;
        };
        if candidate.bssid == *bssid {
            let channel = primary_channel(candidate.chanspec);
            // A known BSSID on a changed channel follows exact matches.
            return if channel == 0 || channel == primary {
                index
            } else {
                index.wrapping_add(16)
            };
        }
    }
    u32::MAX
}

#[repr(u32)]
pub enum Authentication {
    Open,
    Wpa2Psk,
    Wpa3Sae,
}

#[repr(u32)]
pub enum JoinResult {
    Valid,
    Invalid,
    UnsupportedAuthentication,
}

pub struct JoinRequest<'a> {
    pub authentication: Authentication,
    pub ssid: &'a [u8],
    pub candidate_count: u32,
    pub candidates: &'a [u8],
    pub association_ies: &'a [u8],
}

pub fn join_request(wire: &[u8]) -> Result<JoinRequest<'_>, JoinResult> {
    use JoinResult::Invalid;
    let wire: &[u8; JOIN_BYTES] = wire.try_into().map_err(|_| Invalid)?;
    let ssid_bytes = le32(&wire[0x1c..]).ok_or(Invalid)?;
    let candidate_count = le32(&wire[0x214..]).ok_or(Invalid)?;
    let ie_bytes = u16::from_le_bytes([wire[0xd4], wire[0xd5]]);
    if !(1..=32).contains(&ssid_bytes) || candidate_count > 10 {
        return Err(Invalid);
    }
    let association_ies = wire[0xd6..0x214]
        .get(..usize::from(ie_bytes))
        .ok_or(Invalid)?;
    if !valid_ies(association_ies) {
        return Err(Invalid);
    }
    // 26B131 mapAppleUpperAuthToBcomWpaAuth checks the PSK bits before SAE.
    let authentication = match le32(&wire[0x14..]).ok_or(Invalid)? {
        0 | 1 => Authentication::Open,
        auth if auth & 0x18a != 0 => Authentication::Wpa2Psk,
        auth if auth & 0x1000 != 0 => Authentication::Wpa3Sae,
        _ => return Err(JoinResult::UnsupportedAuthentication),
    };
    let candidates = wire[0x218..]
        .get(..candidate_count as usize * CANDIDATE_STRIDE)
        .ok_or(Invalid)?;
    for index in 0..candidate_count {
        candidate_at(candidates, index).ok_or(Invalid)?;
    }
    Ok(JoinRequest {
        authentication,
        ssid: wire[0x20..].get(..ssid_bytes as usize).ok_or(Invalid)?,
        candidate_count,
        candidates,
        association_ies,
    })
}
