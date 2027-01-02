//! CYW43455 scan records, station policy and firmware requests.
//! Ported from drivers/wifi/cyw43455_{scan,station}.hpp at fa7c578.
//! Personal BSS selection and copying follow cyw43455_link.cpp at fb64a6e.
#![forbid(unsafe_code)]

use core::mem::MaybeUninit;

#[cfg(any(test, target_os = "none", native_wifi_link))]
pub struct BdcFrame<'a> {
    pub ethernet: &'a [u8],
    pub interface: u8,
    #[cfg(test)]
    pub priority: u8,
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn parse_bdc(frame: &[u8]) -> Option<BdcFrame<'_>> {
    let header = frame.first_chunk::<4>()?;
    let ethernet = frame.get(4 + 4 * usize::from(header[3])..)?;
    if header[0] >> 4 != 2 || ethernet.len() < 14 {
        return None;
    }
    Some(BdcFrame {
        ethernet,
        interface: header[2] & 15,
        #[cfg(test)]
        priority: header[1] & 7,
    })
}

#[cfg(any(test, target_os = "none", native_wifi_link))]
#[cfg_attr(
    test,
    expect(
        dead_code,
        reason = "The frame fixture decodes complete events but inspects only scan fields"
    )
)]
pub struct FirmwareEvent<'a> {
    pub kind: u32,
    pub status: u32,
    pub reason: u32,
    pub flags: u16,
    pub interface: u8,
    pub bsscfg: u8,
    pub peer: &'a [u8; 6],
    pub payload: &'a [u8],
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn parse_firmware_event(frame: &[u8]) -> Option<FirmwareEvent<'_>> {
    let (vendor, rest) = frame.split_first_chunk::<24>()?;
    if vendor[12..16] != [0x88, 0x6c, 0x80, 1] || vendor[19..24] != [0, 0x10, 0x18, 0, 1] {
        return None;
    }
    let (msg, data) = rest.split_first_chunk::<48>()?;
    let length = u32::from_be_bytes(*msg[20..].first_chunk()?) as usize;
    Some(FirmwareEvent {
        kind: u32::from_be_bytes(*msg[4..].first_chunk()?),
        status: u32::from_be_bytes(*msg[8..].first_chunk()?),
        reason: u32::from_be_bytes(*msg[12..].first_chunk()?),
        flags: u16::from_be_bytes([msg[2], msg[3]]),
        interface: msg[46],
        bsscfg: msg[47],
        peer: msg[24..].first_chunk()?,
        payload: data.get(..length)?,
    })
}

#[cfg(any(test, target_os = "none", native_wifi_link))]
pub const MAX_CHANNELS: usize = 400;
#[cfg(any(test, target_os = "none", native_wifi_link))]
pub const MAX_SSIDS: usize = 10;
#[cfg(any(test, target_os = "none", native_wifi_link))]
const SSID_BYTES: usize = 36;
#[cfg(any(test, target_os = "none", native_wifi_link))]
pub const PASSIVE_BYTES: usize = 80;
#[cfg(any(test, target_os = "none", native_wifi_link))]
pub const TARGETED_BYTES: usize = PASSIVE_BYTES + 2 * MAX_CHANNELS + SSID_BYTES * MAX_SSIDS;

#[cfg(any(test, target_os = "none", native_wifi_link))]
const _: () = {
    assert!(PASSIVE_BYTES == 80 && TARGETED_BYTES == 1240);
    assert!(MAX_CHANNELS == 400 && MAX_SSIDS == 10 && SSID_BYTES == 36);
};

// A dynamic copy_from_slice can pull in the freestanding memcpy, which uses
// XNU's reserved x18. Use the same bounded byte loop for all variable fields.
#[cfg(any(test, target_os = "none", native_wifi_link))]
pub(crate) fn copy_field(destination: &mut [MaybeUninit<u8>], source: &[u8]) {
    put_bytes(&mut destination.iter_mut(), source, MaybeUninit::new);
}

pub(crate) fn write_field(destination: &mut [u8], source: &[u8]) {
    put_bytes(&mut destination.iter_mut(), source, core::convert::identity);
}

#[inline(never)]
fn put_bytes<T>(slots: &mut core::slice::IterMut<'_, T>, source: &[u8], byte: impl Fn(u8) -> T) {
    for (&value, slot) in source.iter().take(slots.len()).zip(slots) {
        *slot = byte(value);
    }
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn pack_escan<'a>(
    request: &mut [MaybeUninit<u8>],
    version2: bool,
    sync_id: u16,
    active: bool,
    channels: &[u16],
    ssids: impl ExactSizeIterator<Item = Option<&'a [u8]>>,
) -> Option<u32> {
    if channels.len() > MAX_CHANNELS || ssids.len() > MAX_SSIDS {
        return None;
    }
    // An active scan with no named targets carries one wildcard SSID.
    let count = ssids.len().max(usize::from(active));
    let fixed = if version2 { PASSIVE_BYTES } else { 72 };
    let channel_bytes = (2 * channels.len() + 3) & !3;
    let size = fixed + channel_bytes + SSID_BYTES * count;
    let request = request.get_mut(..size)?;
    let (header, tail) = request.split_at_mut_checked(fixed)?;
    let (channel_list, names) = tail.split_at_mut_checked(channel_bytes)?;

    let mut params = [0u8; PASSIVE_BYTES];
    params[0] = if version2 { 2 } else { 1 };
    params[4] = 1; // WL_ESCAN_ACTION_START
    params[6..8].copy_from_slice(&sync_id.to_le_bytes());
    if version2 {
        params[8] = 2;
        params[10..12].copy_from_slice(&((size - 8) as u16).to_le_bytes());
    }
    let bssid = if version2 { 48 } else { 44 };
    params[bssid..bssid + 6].fill(0xff);
    params[bssid + 6] = 2; // Any BSS
    params[if version2 { 56 } else { 51 }] = u8::from(!active);
    params[fixed - 20..fixed - 4].fill(0xff); // Firmware dwell and probe defaults
    params[fixed - 4..fixed - 2].copy_from_slice(&(channels.len() as u16).to_le_bytes());
    params[fixed - 2..fixed].copy_from_slice(&(count as u16).to_le_bytes());
    copy_field(header, &params);

    channel_list.fill(MaybeUninit::new(0));
    let encoded = channels.iter().flat_map(|channel| channel.to_le_bytes());
    for (slot, byte) in channel_list.iter_mut().zip(encoded) {
        slot.write(byte);
    }
    // Match the partial request on a malformed name, including zeroed later slots.
    names.fill(MaybeUninit::new(0));
    for (entry, name) in names.as_chunks_mut::<SSID_BYTES>().0.iter_mut().zip(ssids) {
        let name = name?;
        if name.len() > 32 {
            return None;
        }
        entry[0].write(name.len() as u8);
        copy_field(&mut entry[4..], name);
    }
    Some(size as u32)
}

#[cfg_attr(
    not(any(target_os = "none", test)),
    expect(
        dead_code,
        reason = "Only WCL beacon encoding consumes all scan metadata"
    )
)]
pub struct ScanBss<'a> {
    pub bssid: &'a [u8; 6],
    pub chanspec: u16,
    pub control_channel: u8,
    pub rssi: i16,
    pub phy_noise: i8,
    pub snr: i16,
    pub firmware_flags: u8,
    pub beacon_interval: u16,
    pub capability: u16,
    pub ssid: &'a [u8],
    pub information_elements: &'a [u8],
}

fn next_ie(ies: &[u8]) -> Option<(&[u8], &[u8])> {
    ies.split_at_checked(2 + usize::from(*ies.get(1)?))
}

pub fn valid_ies(mut ies: &[u8]) -> bool {
    while let Some((_, remaining)) = next_ie(ies) {
        ies = remaining;
    }
    ies.is_empty()
}

pub fn find_ie(mut ies: &[u8], id: u8) -> Option<&[u8]> {
    while let Some((element, remaining)) = next_ie(ies) {
        if element.first() == Some(&id) {
            return Some(element);
        }
        ies = remaining;
    }
    None
}

/// An escan event must contain exactly one complete record. A standalone
/// WLC_GET_BSS_INFO response may have trailing bytes after the record.
#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn parse_bss(payload: &[u8], sync_id: Option<u16>) -> Option<ScanBss<'_>> {
    let record = if let Some(id) = sync_id {
        let header = payload.first_chunk::<12>()?;
        let length = u32::from_le_bytes(*header.first_chunk()?) as usize;
        if u16::from_le_bytes([header[8], header[9]]) != id || header[10..12] != [1, 0] {
            return None;
        }
        payload.get(12..length)?
    } else {
        payload
    };

    let bss = record.first_chunk::<128>()?;
    let length = u32::from_le_bytes(*bss[4..].first_chunk()?) as usize;
    if u32::from_le_bytes(*bss.first_chunk()?) != 109
        || (sync_id.is_some() && length != record.len())
        || length < bss.len()
        || bss[18] > 32
        || u32::from_le_bytes(*bss[52..].first_chunk()?) > 16
    {
        return None;
    }
    let offset = usize::from(u16::from_le_bytes([bss[116], bss[117]]));
    let size = u32::from_le_bytes(*bss[120..].first_chunk()?) as usize;
    let ies = record.get(offset..length)?.get(..size)?;
    if (!ies.is_empty() && offset < bss.len()) || !valid_ies(ies) {
        return None;
    }
    Some(ScanBss {
        bssid: bss[8..].first_chunk()?,
        chanspec: u16::from_le_bytes([bss[72], bss[73]]),
        control_channel: bss[88],
        rssi: i16::from_le_bytes([bss[78], bss[79]]),
        phy_noise: bss[80] as i8,
        snr: i16::from_le_bytes([bss[124], bss[125]]),
        firmware_flags: bss[96],
        beacon_interval: u16::from_le_bytes([bss[14], bss[15]]),
        capability: u16::from_le_bytes([bss[16], bss[17]]),
        ssid: bss[19..].get(..usize::from(bss[18]))?,
        information_elements: ies,
    })
}

pub fn unicast_bssid(bssid: &[u8; 6]) -> bool {
    bssid[0] & 1 == 0 && *bssid != [0; 6]
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn matches_bssid(wanted: &[u8; 6], reported: &[u8; 6]) -> bool {
    unicast_bssid(reported) && (*wanted == [0; 6] || wanted == reported)
}

pub fn mac_number(mac: &[u8; 6]) -> u64 {
    let [a, b, c, d, e, f] = *mac;
    u64::from_be_bytes([0, 0, a, b, c, d, e, f])
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn pack_sae_events(request: &mut [u8; 29], legacy: &[u8; 16]) {
    request[..4].copy_from_slice(&[1, 3, 25, 0]); // EVENTMSGS_VER, SET_MASK, length
    write_field(&mut request[4..20], legacy);
    request[4 + 23] = 0x38; // Extended authentication events 187, 188 and 189.
}

#[cfg(any(test, target_os = "none", native_wifi_link))]
#[repr(u32)]
pub enum SaeRequest {
    Invalid,
    Start,
    Abort,
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn parse_sae_request(payload: &[u8], ssid: &[u8], bssid: &[u8; 6]) -> SaeRequest {
    let Some(auth) = payload.first_chunk::<60>() else {
        return SaeRequest::Invalid;
    };
    if ssid.is_empty()
        || ssid.len() > 32
        || auth[2..8] != *bssid
        || auth[8..12] != (ssid.len() as u32).to_le_bytes()
        || !auth[12..].starts_with(ssid)
    {
        return SaeRequest::Invalid;
    }
    // The external-auth event itself requests START, including with zero flags.
    match u16::from_le_bytes([auth[0], auth[1]]) {
        0 | 1 => SaeRequest::Start,
        2 => SaeRequest::Abort,
        _ => SaeRequest::Invalid,
    }
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn eapol_frame(frame: &[u8]) -> bool {
    let Some((header, body)) = frame.split_first_chunk::<18>() else {
        return false;
    };
    header[12..14] == [0x88, 0x8e]
        && usize::from(u16::from_be_bytes([header[16], header[17]])) <= body.len()
}

pub fn router_country(ies: &[u8]) -> Option<[u8; 3]> {
    let element = find_ie(ies, 7)?.first_chunk::<5>()?;
    let (first, second) = (element[2], element[3]);
    // 802.11d X codes are placeholders except for Kosovo.
    if !first.is_ascii_uppercase()
        || !second.is_ascii_uppercase()
        || (first == b'X' && second != b'K')
    {
        return None;
    }
    Some([first, second, 0])
}

#[cfg(any(test, all(target_os = "none", feature = "debug-station")))]
pub fn dhcp_frame(frame: &[u8]) -> bool {
    let Some((ethernet, ip)) = frame.split_first_chunk::<14>() else {
        return false;
    };
    let Some(header) = ip.first_chunk::<20>() else {
        return false;
    };
    if ethernet[12..14] != [8, 0]
        || header[0] >> 4 != 4
        || header[9] != 17
        || u16::from_be_bytes([header[6], header[7]]) & 0x3fff != 0
    {
        return false;
    }
    let offset = usize::from(header[0] & 15) * 4;
    let length = usize::from(u16::from_be_bytes([header[2], header[3]]));
    let Some(udp) = ip.get(offset..length) else {
        return false;
    };
    offset >= 20 && udp.len() >= 8 && matches!(udp, [0, 67, 0, 68, ..] | [0, 68, 0, 67, ..])
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
fn after_suite_list(data: &[u8], suite: u8) -> Option<&[u8]> {
    let (count, rest) = data.split_first_chunk::<2>()?;
    let (suites, remaining) = rest.split_at_checked(4 * usize::from(u16::from_le_bytes(*count)))?;
    suites
        .as_chunks::<4>()
        .0
        .contains(&[0, 0x0f, 0xac, suite])
        .then_some(remaining)
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn rsn_personal(element: &[u8], sae: bool) -> bool {
    let [48, length, 1, 0, 0, 0x0f, 0xac, 4, suites @ ..] = element else {
        return false;
    };
    if usize::from(*length) + 2 != element.len() {
        return false;
    }
    let Some(akms) = after_suite_list(suites, 4) else {
        return false;
    };
    let Some(capabilities) = after_suite_list(akms, if sae { 8 } else { 2 }) else {
        return false;
    };
    let Some((flags, tail)) = capabilities.split_first_chunk::<2>() else {
        return !sae && capabilities.is_empty();
    };
    if !sae {
        return flags[0] & (1 << 6) == 0;
    }
    if flags[0] & (1 << 7) == 0 {
        return false; // WPA3 requires protected management frames.
    }
    let Some((count, pmkids)) = tail.split_first_chunk::<2>() else {
        return tail.is_empty(); // Default group management cipher is BIP-CMAC-128.
    };
    let end = 16 * usize::from(u16::from_le_bytes(*count));
    matches!(pmkids.get(end..), Some([] | [0, 0x0f, 0xac, 6]))
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn matches_personal_network(
    bss: &ScanBss<'_>,
    ssid: &[u8],
    peer: &[u8; 6],
    roaming_peer: Option<&[u8; 6]>,
) -> bool {
    if bss.chanspec == 0 || bss.ssid != ssid || !matches_bssid(peer, bss.bssid) {
        return false;
    }
    roaming_peer.is_none_or(|firmware| {
        unicast_bssid(peer)
            && peer == firmware
            && find_ie(bss.information_elements, 48).is_some_and(|rsn| rsn_personal(rsn, false))
    })
}

#[cfg(any(target_os = "none", all(native_wifi_link, not(native_wifi_reference))))]
pub fn hidden_ssid(ssid: &[u8]) -> bool {
    ssid.iter().all(|&byte| byte == 0)
}

// The station honors a reported control channel. Unlike WCL channel validation,
// derivation here accepts any band and any primary in the range 1..=196.
#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
fn control_channel(chanspec: u16, channel: u8) -> u8 {
    let width = (chanspec >> 11) & 7;
    if channel != 0 || !(2..=5).contains(&width) {
        return channel;
    }
    let center = chanspec & 0xff;
    let sideband = (chanspec >> 8) & 7;
    let subchannels = 1 << (width - 2);
    if sideband >= subchannels {
        return 0;
    }
    let primary = (center + 4 * sideband).saturating_sub(2 * (subchannels - 1));
    if primary <= 196 { primary as u8 } else { 0 }
}

#[repr(C)]
pub struct StationBss {
    pub bssid: [u8; 6],
    pub chanspec: u16,
    pub rssi: i16,
    pub rsn_bytes: u16,
    pub channel: u8,
    pub sae_h2e: bool,
    pub rsnxe_bytes: u8,
    // A default-constructed StationBss leaves the extension storage uninitialized.
    pub rsnxe: [MaybeUninit<u8>; 17],
    pub rsn: [u8; 257],
}

#[cfg(any(target_os = "none", all(native_wifi_link, not(native_wifi_reference))))]
impl StationBss {
    pub fn copy_personal(&mut self, bss: &ScanBss<'_>, rsn: &[u8]) {
        // Each IE contains a two-byte header and at most 255 payload bytes.
        if rsn.len() > self.rsn.len() {
            return;
        }
        write_field(&mut self.bssid, bss.bssid);
        self.chanspec = bss.chanspec;
        self.rssi = bss.rssi;
        self.channel = control_channel(bss.chanspec, bss.control_channel);
        let extension = find_ie(bss.information_elements, 244).unwrap_or_default();
        // Even an extension too large to retain can advertise SAE hash-to-element.
        self.sae_h2e = extension.get(2).is_some_and(|flags| flags & (1 << 5) != 0);
        self.rsnxe_bytes = 0;
        if extension.len() <= self.rsnxe.len() {
            self.rsnxe_bytes = extension.len() as u8;
            copy_field(&mut self.rsnxe, extension);
        }
        self.rsn_bytes = rsn.len() as u16;
        write_field(&mut self.rsn, rsn);
    }

    pub fn select_personal(
        &mut self,
        bss: &ScanBss<'_>,
        rank: u32,
        selected_rank: Option<u32>,
        open: bool,
        sae: bool,
    ) -> bool {
        if rank == u32::MAX
            || selected_rank.is_some_and(|old| rank > old || (rank == old && bss.rssi <= self.rssi))
        {
            return false;
        }
        let rsn = find_ie(bss.information_elements, 48).unwrap_or_default();
        if !open && !rsn_personal(rsn, sae) {
            return false;
        }
        self.copy_personal(bss, if open { &[] } else { rsn });
        true
    }
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn station_join_chanspec(chanspec: u16, channel: u8) -> u16 {
    if (chanspec >> 11) & 7 == 2 {
        return chanspec; // Already 20 MHz.
    }
    let primary = control_channel(chanspec, channel);
    if primary == 0 {
        0
    } else {
        (chanspec & 0xc000) | 0x1000 | u16::from(primary)
    }
}

// All fixed-size commands arrive zeroed by the adapter. Like the original,
// write the reported SSID length and copy at most 32 bytes.
#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
fn write_name(field: &mut [u8; 36], ssid: &[u8]) {
    field[..4].copy_from_slice(&(ssid.len() as u32).to_le_bytes());
    write_field(&mut field[4..], ssid);
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn pack_station_join<'a>(
    output: &'a mut MaybeUninit<[u8; 70]>,
    ssid: &[u8],
    bssid: &[u8; 6],
    chanspec: u16,
    channel: u8,
) -> &'a mut [u8; 70] {
    let join = output.write([0; 70]);
    if let Some(field) = join.first_chunk_mut() {
        write_name(field, ssid);
    }
    join[36] = 0xff; // Default scan type
    join[40..56].fill(0xff);
    write_field(&mut join[56..62], bssid);
    join[64] = 1;
    join[68..70].copy_from_slice(&station_join_chanspec(chanspec, channel).to_le_bytes());
    join
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn sae_event_body(payload: &[u8]) -> Option<&[u8]> {
    let (frame, body) = payload.split_first_chunk::<40>()?; // 16-byte metadata, 24-byte management frame
    if !(6..=512).contains(&body.len()) || frame[16] & 0xfc != 0xb0 || !body.starts_with(&[3, 0]) {
        return None;
    }
    Some(body)
}

#[cfg(any(test, all(target_os = "none", feature = "debug-station")))]
pub fn pack_sae_tx(
    command: &mut [MaybeUninit<u8>],
    body: &[u8],
    bssid: &[u8; 6],
    channel: u8,
    id: u32,
) {
    let Some((header, data)) = command.split_first_chunk_mut::<32>() else {
        return;
    };
    let h = header.write_copy_of_slice(&[0; 32]);
    h[4..8].copy_from_slice(&4000u32.to_le_bytes()); // MGMT_AUTH_FRAME_DWELL_TIME, ms
    h[8..10].copy_from_slice(&(body.len() as u16).to_le_bytes());
    h[10] = 0xb0;
    h[12] = channel;
    write_field(&mut h[14..20], bssid);
    write_field(&mut h[20..26], bssid);
    h[28..32].copy_from_slice(&id.to_le_bytes());
    copy_field(data, body);
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn pack_sae_result<'a>(
    output: &'a mut MaybeUninit<[u8; 60]>,
    ssid: &[u8],
    bssid: &[u8; 6],
    pmkid: Option<&[u8; 16]>,
) -> &'a mut [u8; 60] {
    let command = output.write([0; 60]);
    command[0] = if pmkid.is_some() { 4 } else { 3 };
    write_field(&mut command[2..8], bssid);
    if let Some(field) = command[8..].first_chunk_mut() {
        write_name(field, ssid);
    }
    if let Some(pmkid) = pmkid {
        write_field(&mut command[44..60], pmkid);
    }
    command
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn pack_ccmp_key<'a>(
    output: &'a mut MaybeUninit<[u8; 164]>,
    bssid: Option<&[u8; 6]>,
    index: u32,
    key: Option<&[u8; 16]>,
    rsc: Option<&[u8; 6]>,
) -> &'a mut [u8; 164] {
    let out = output.write([0; 164]);
    out[..4].copy_from_slice(&index.to_le_bytes());
    if let Some(bssid) = bssid {
        write_field(&mut out[156..162], bssid);
    } else {
        out[116] = 1 << 1; // BRCMF_PRIMARY_KEY for default/group slots
    }
    if let Some(key) = key {
        out[4] = 16;
        write_field(&mut out[8..24], key);
        out[112] = 4; // CRYPTO_ALGO_AES_CCM
    }
    if let Some(rsc) = rsc {
        out[132] = 1;
        out[140..144].copy_from_slice(&rsc[2..]);
        out[144..146].copy_from_slice(&rsc[..2]);
    }
    out
}

// macOS queues are ordered Best Effort, Background, Video, Voice.
// Firmware precedence mapping from brcmf_map_prio_to_prec in Linux:
// https://github.com/raspberrypi/linux/blob/73f9ff1d14b6117a23b9e089aa1481598ac8eb66/drivers/net/wireless/broadcom/brcm80211/brcmfmac/cfg80211.c
#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn flow_stopped(flow: u8, category: u8) -> bool {
    let precedence = match category {
        0 => 2,
        1 => 0,
        2 => 5,
        3 => 6,
        _ => return false,
    };
    flow & (1 << precedence) != 0
}

#[cfg(any(
    test,
    target_os = "none",
    all(native_wifi_link, not(native_wifi_reference))
))]
pub fn pack_station_data(frame: &mut [u8; 16], size: u16, sequence: u8, category: u8) {
    if let Some(header) = frame.first_chunk_mut() {
        crate::control::pack_header(header, size, sequence);
    }
    frame[5] = 2; // SDPCM data
    frame[12] = 0x20; // BDC version 2, no checksum offload
    frame[13] = match category {
        1 => 1,
        2 => 5,
        3 => 6,
        _ => 0,
    };
}
