//! Synchronous borrows for native/station_scan.hpp and native/station.hpp.
//! The radio worker owns each received frame through the last scan callback.
//! Returned views point into that same buffer. No pointers are retained here.
#![allow(
    unsafe_code,
    reason = "Wi-Fi C linkage and borrowed frame and command buffers"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::{ptr, slice};

use crate::station::{self, StationBss};

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ByteView {
    pub bytes: *const u8,
    pub count: usize,
}

impl ByteView {
    const EMPTY: Self = Self {
        bytes: ptr::null(),
        count: 0,
    };

    pub fn new(bytes: *const u8, count: usize) -> Self {
        Self { bytes, count }
    }

    /// # Safety
    /// A non-null pointer must name count initialized bytes in one immutable
    /// allocation for the duration of the borrow of this view.
    pub unsafe fn as_slice(&self) -> Option<&[u8]> {
        if self.count == 0 {
            return Some(&[]);
        }
        if self.bytes.is_null() || self.count > isize::MAX as usize {
            return None;
        }
        // SAFETY: The caller holds the initialized range while the view is borrowed.
        // The length fits isize and the required alignment is one.
        Some(unsafe { slice::from_raw_parts(self.bytes, self.count) })
    }
}

impl From<&[u8]> for ByteView {
    fn from(data: &[u8]) -> Self {
        Self::new(data.as_ptr(), data.len())
    }
}

#[repr(C)]
pub struct BdcFrame {
    ethernet: ByteView,
    interface: u8,
    priority: u8,
}

#[repr(C)]
pub struct FirmwareEvent {
    kind: u32,
    status: u32,
    reason: u32,
    flags: u16,
    interface: u8,
    bsscfg: u8,
    peer: *const u8,
    payload: ByteView,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct EscanTarget {
    pub active: bool,
    pub channels: *const u16,
    pub channel_count: u32,
    pub ssids: *const ByteView,
    pub ssid_count: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct ScanBss {
    pub bssid: [u8; 6],
    pub chanspec: u16,
    pub control_channel: u8,
    pub rssi: i16,
    pub phy_noise: i8,
    pub snr: i16,
    pub firmware_flags: u8,
    pub beacon_interval: u16,
    pub capability: u16,
    pub ssid: ByteView,
    pub information_elements: ByteView,
}

impl ScanBss {
    /// # Safety
    /// Lend the SSID and information elements immutably in their original
    /// initialized allocations for as long as the returned record is used.
    pub unsafe fn as_bss(&self) -> Option<station::ScanBss<'_>> {
        Some(station::ScanBss {
            bssid: &self.bssid,
            chanspec: self.chanspec,
            control_channel: self.control_channel,
            rssi: self.rssi,
            phy_noise: self.phy_noise,
            snr: self.snr,
            firmware_flags: self.firmware_flags,
            beacon_interval: self.beacon_interval,
            capability: self.capability,
            // SAFETY: The caller keeps the record and both views live and unchanged.
            ssid: unsafe { self.ssid.as_slice() }?,
            // SAFETY: Same borrow as the SSID, possibly in the same allocation.
            information_elements: unsafe { self.information_elements.as_slice() }?,
        })
    }
}

const _: () = {
    assert!(size_of::<ByteView>() == 16 && align_of::<ByteView>() == 8);
    assert!(offset_of!(ByteView, bytes) == 0 && offset_of!(ByteView, count) == 8);
    assert!(size_of::<BdcFrame>() == 24 && align_of::<BdcFrame>() == 8);
    assert!(offset_of!(BdcFrame, ethernet) == 0 && offset_of!(BdcFrame, interface) == 16);
    assert!(offset_of!(BdcFrame, priority) == 17);
    assert!(size_of::<FirmwareEvent>() == 40 && align_of::<FirmwareEvent>() == 8);
    assert!(offset_of!(FirmwareEvent, kind) == 0 && offset_of!(FirmwareEvent, status) == 4);
    assert!(offset_of!(FirmwareEvent, reason) == 8 && offset_of!(FirmwareEvent, flags) == 12);
    assert!(offset_of!(FirmwareEvent, interface) == 14 && offset_of!(FirmwareEvent, bsscfg) == 15);
    assert!(offset_of!(FirmwareEvent, peer) == 16 && offset_of!(FirmwareEvent, payload) == 24);
    assert!(size_of::<EscanTarget>() == 40 && align_of::<EscanTarget>() == 8);
    assert!(offset_of!(EscanTarget, active) == 0 && offset_of!(EscanTarget, channels) == 8);
    assert!(offset_of!(EscanTarget, channel_count) == 16 && offset_of!(EscanTarget, ssids) == 24);
    assert!(offset_of!(EscanTarget, ssid_count) == 32);
    assert!(size_of::<ScanBss>() == 56 && align_of::<ScanBss>() == 8);
    assert!(offset_of!(ScanBss, bssid) == 0 && offset_of!(ScanBss, chanspec) == 6);
    assert!(offset_of!(ScanBss, control_channel) == 8 && offset_of!(ScanBss, rssi) == 10);
    assert!(offset_of!(ScanBss, phy_noise) == 12 && offset_of!(ScanBss, snr) == 14);
    assert!(
        offset_of!(ScanBss, firmware_flags) == 16 && offset_of!(ScanBss, beacon_interval) == 18
    );
    assert!(offset_of!(ScanBss, capability) == 20 && offset_of!(ScanBss, ssid) == 24);
    assert!(offset_of!(ScanBss, information_elements) == 40);
    assert!(size_of::<StationBss>() == 290 && align_of::<StationBss>() == 2);
    assert!(offset_of!(StationBss, bssid) == 0 && offset_of!(StationBss, chanspec) == 6);
    assert!(offset_of!(StationBss, rssi) == 8 && offset_of!(StationBss, rsn_bytes) == 10);
    assert!(offset_of!(StationBss, channel) == 12 && offset_of!(StationBss, sae_h2e) == 13);
    assert!(offset_of!(StationBss, rsnxe_bytes) == 14 && offset_of!(StationBss, rsnxe) == 15);
    assert!(offset_of!(StationBss, rsn) == 32);
};

/// # Safety
/// Supply a readable frame and a disjoint, aligned output slot. Consume the
/// Ethernet view before releasing or reusing the input frame.
// SAFETY: ControlLink decodes one received frame into a local BdcFrame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_parse_bdc(
    frame: ByteView,
    out: &mut MaybeUninit<BdcFrame>,
) -> bool {
    // SAFETY: The worker holds this frame through parsing and delivery.
    let Some(bdc) = (unsafe { frame.as_slice() }).and_then(station::parse_bdc) else {
        return false;
    };
    out.write(BdcFrame {
        ethernet: bdc.ethernet.into(),
        interface: bdc.interface,
        priority: bdc.priority,
    });
    true
}

/// # Safety
/// Supply a readable Ethernet frame and a separate aligned output. Both
/// successful pointer results borrow that frame until the next receive.
// SAFETY: ControlLink dispatches the event synchronously from its receive buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_parse_firmware_event(
    frame: ByteView,
    out: &mut MaybeUninit<FirmwareEvent>,
) -> bool {
    // SAFETY: The data is the worker's immutable BDC payload for this call.
    let Some(event) = (unsafe { frame.as_slice() }).and_then(station::parse_firmware_event) else {
        return false;
    };
    out.write(FirmwareEvent {
        kind: event.kind,
        status: event.status,
        reason: event.reason,
        flags: event.flags,
        interface: event.interface,
        bsscfg: event.bsscfg,
        peer: event.peer.as_ptr(),
        payload: event.payload.into(),
    });
    true
}

/// # Safety
/// Supply a readable record and a separate aligned output. Keep the record
/// alive while using its SSID and information element views.
// SAFETY: The caller finishes the report before reusing the firmware buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_parse_bss(
    record: ByteView,
    escan: bool,
    sync_id: u16,
    out: &mut MaybeUninit<ScanBss>,
) -> bool {
    // SAFETY: Both the scan callback and the roam query lend initialized data.
    let Some(data) = (unsafe { record.as_slice() }) else {
        return false;
    };
    let Some(bss) = station::parse_bss(data, escan.then_some(sync_id)) else {
        return false;
    };
    let out = out.write(ScanBss {
        bssid: [0; 6],
        chanspec: bss.chanspec,
        control_channel: bss.control_channel,
        rssi: bss.rssi,
        phy_noise: bss.phy_noise,
        snr: bss.snr,
        firmware_flags: bss.firmware_flags,
        beacon_interval: bss.beacon_interval,
        capability: bss.capability,
        ssid: bss.ssid.into(),
        information_elements: bss.information_elements.into(),
    });
    station::write_field(&mut out.bssid, bss.bssid);
    true
}

/// # Safety
/// Lend a separate writable request of 80 bytes for a null target, 1240
/// otherwise. A target and its counted arrays must be aligned and initialized.
/// Lend the arrays and each nonempty name immutably for this call.
// SAFETY: The C++ overloads require a matching fixed-size request by reference.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_pack_escan(
    request: *mut MaybeUninit<u8>,
    version2: bool,
    sync_id: u16,
    target: Option<&EscanTarget>,
) -> u32 {
    // SAFETY: Native callers lend the fixed buffer and any target views.
    unsafe { pack_escan(request, version2, sync_id, target) }
}

/// # Safety
/// Lend PASSIVE_BYTES output slots without a target, or TARGETED_BYTES otherwise.
/// For counts within the protocol limits, non-null arrays and names must be
/// readable through the call and disjoint from the output.
pub(super) unsafe fn pack_escan(
    request: *mut MaybeUninit<u8>,
    version2: bool,
    sync_id: u16,
    target: Option<&EscanTarget>,
) -> u32 {
    let Some(target) = target else {
        // SAFETY: passive_escan always passes the whole v2-sized array.
        let out = unsafe { slice::from_raw_parts_mut(request, station::PASSIVE_BYTES) };
        // The v1 form also clears the unused end of this fixed-size buffer.
        out.fill(MaybeUninit::new(0));
        return station::pack_escan(out, version2, sync_id, false, &[], core::iter::empty())
            .unwrap_or(0);
    };
    let channels = target.channel_count as usize;
    let names = target.ssid_count as usize;
    if channels > station::MAX_CHANNELS
        || names > station::MAX_SSIDS
        || (channels != 0 && (target.channels.is_null() || !target.channels.is_aligned()))
        || (names != 0 && (target.ssids.is_null() || !target.ssids.is_aligned()))
    {
        return 0;
    }
    let channels = if channels == 0 {
        &[]
    } else {
        // SAFETY: The caller lends the checked, aligned prefix of its channel list.
        unsafe { slice::from_raw_parts(target.channels, channels) }
    };
    let names = if names == 0 {
        &[]
    } else {
        // SAFETY: Only these initialized entries of the SSID array are borrowed.
        unsafe { slice::from_raw_parts(target.ssids, names) }
    };
    let ssids = names.iter().map(|name| {
        if name.count > 32 {
            return None;
        }
        // SAFETY: The SSID storage belongs to the live scan request.
        unsafe { name.as_slice() }
    });
    // SAFETY: targeted_escan supplies a separate full-size local command.
    let out = unsafe { slice::from_raw_parts_mut(request, station::TARGETED_BYTES) };
    station::pack_escan(out, version2, sync_id, target.active, channels, ssids).unwrap_or(0)
}

/// # Safety
/// Lend two readable six-byte addresses. They may coincide.
// SAFETY: Both arguments are immutable byte arrays of the advertised size.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_matches_bssid(wanted: &[u8; 6], reported: &[u8; 6]) -> bool {
    station::matches_bssid(wanted, reported)
}

/// # Safety
/// Lend 29 writable bytes exclusively and a separate readable 16-byte mask.
// SAFETY: pack_sae_events checks both array lengths in its C++ signature.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_pack_sae_events(
    request: &mut MaybeUninit<[u8; 29]>,
    legacy: &[u8; 16],
) {
    station::pack_sae_events(request.write([0; 29]), legacy)
}

/// # Safety
/// Lend one readable six-byte address.
// SAFETY: The worker passes its own address or the six-byte firmware peer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_mac_number(mac: &[u8; 6]) -> u64 {
    station::mac_number(mac)
}

/// # Safety
/// Supply immutable initialized payload, SSID and six-byte BSSID for this call.
// SAFETY: ControlLink holds both the received frame and its station information.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_parse_sae_request(
    payload: ByteView,
    ssid: ByteView,
    bssid: &[u8; 6],
) -> u32 {
    // SAFETY: The payload and SSID remain live through the request check.
    let (Some(payload), Some(ssid)) = (unsafe { payload.as_slice() }, unsafe { ssid.as_slice() })
    else {
        return station::SaeRequest::Invalid as u32;
    };
    station::parse_sae_request(payload, ssid, bssid) as u32
}

/// # Safety
/// Lend an initialized packet immutably for this call.
// SAFETY: The worker retains the frame while deciding whether to deliver it.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_eapol_frame(frame: ByteView) -> bool {
    // SAFETY: The packet stays live through classification.
    unsafe { frame.as_slice() }.is_some_and(station::eapol_frame)
}

/// # Safety
/// Supply a readable list. Consume the result before releasing or mutating it.
// SAFETY: The returned view references only the supplied element bytes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_find_ie(ies: ByteView, id: u8) -> ByteView {
    // SAFETY: The caller holds the information element list through lookup.
    unsafe { ies.as_slice() }
        .and_then(|bytes| station::find_ie(bytes, id))
        .map_or(ByteView::EMPTY, ByteView::from)
}

/// # Safety
/// Supply a readable list and three separate, exclusively writable code bytes.
// SAFETY: router_country passes its own char[3] and the beacon information.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_router_country(
    ies: ByteView,
    code: &mut MaybeUninit<[u8; 3]>,
) -> bool {
    // SAFETY: The caller holds the beacon through extraction.
    let Some(country) = (unsafe { ies.as_slice() }).and_then(station::router_country) else {
        return false;
    };
    code.write(country);
    true
}

/// # Safety
/// Supply an initialized, immutable packet for this call.
// SAFETY: Debug input and output retain the packet during classification.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_dhcp_frame(frame: ByteView) -> bool {
    // SAFETY: The caller lends the live Ethernet packet.
    unsafe { frame.as_slice() }.is_some_and(station::dhcp_frame)
}

/// # Safety
/// Lend a readable RSN information element for this call.
// SAFETY: The input is part of the caller's association request or scan result.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_rsn_personal(element: ByteView, sae: bool) -> bool {
    // SAFETY: The caller keeps the element live during suite validation.
    unsafe { element.as_slice() }.is_some_and(|bytes| station::rsn_personal(bytes, sae))
}

/// # Safety
/// Supply a fully initialized scan record, its two views, the requested SSID
/// and six-byte addresses immutably. A null firmware peer means initial join.
// SAFETY: The worker holds the request and received record during selection.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_matches_personal_network(
    bss: &ScanBss,
    ssid: ByteView,
    peer: &[u8; 6],
    firmware_peer: Option<&[u8; 6]>,
) -> bool {
    // SAFETY: All embedded views borrow the scan or association request.
    let (Some(record), Some(ssid)) = (unsafe { bss.as_bss() }, unsafe { ssid.as_slice() }) else {
        return false;
    };
    station::matches_personal_network(&record, ssid, peer, firmware_peer)
}

/// # Safety
/// Lend an initialized SSID for this call.
// SAFETY: The worker holds the scan record while checking for a hidden SSID.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_hidden_ssid(ssid: ByteView) -> bool {
    // SAFETY: The caller holds the scan record during this borrow.
    unsafe { ssid.as_slice() }.is_some_and(station::hidden_ssid)
}

/// # Safety
/// Lend the scan record, its two views and the RSN element immutably.
/// Exclusively lend a separate, constructed StationBss. Its extension bytes
/// may be uninitialized and only the populated prefixes are overwritten.
// SAFETY: confirm_wpa2_roam holds the query response and a separate output.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_copy_personal_bss(
    bss: &ScanBss,
    rsn: ByteView,
    selected: &mut StationBss,
) {
    // SAFETY: Both views and the element borrow the live firmware response.
    if let (Some(record), Some(rsn)) = (unsafe { bss.as_bss() }, unsafe { rsn.as_slice() }) {
        selected.copy_personal(&record, rsn);
    }
}

/// # Safety
/// Lend the scan record and its views immutably. Exclusively lend a separate
/// constructed StationBss. Its extension bytes may be uninitialized.
// SAFETY: The scan worker owns both records between the native callbacks.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_select_personal_bss(
    bss: &ScanBss,
    rank: u32,
    found: bool,
    selected_rank: u32,
    open: bool,
    sae: bool,
    selected: &mut StationBss,
) -> bool {
    // Borrow in place. Moving this record pulls in memcpy, which uses XNU's x18.
    // SAFETY: The worker retains the scan buffer throughout selection.
    let Some(ref record) = (unsafe { bss.as_bss() }) else {
        return false;
    };
    selected.select_personal(record, rank, found.then_some(selected_rank), open, sae)
}

// SAFETY: The native adapter passes both station fields by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_station_join_chanspec(chanspec: u16, channel: u8) -> u16 {
    station::station_join_chanspec(chanspec, channel)
}

/// # Safety
/// Lend a private 70-byte output, a separate readable SSID and six-byte BSSID.
// SAFETY: pack_station_join passes a fixed-size request and individual BSS fields.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_pack_station_join(
    join: &mut MaybeUninit<[u8; 70]>,
    ssid: ByteView,
    bssid: &[u8; 6],
    chanspec: u16,
    channel: u8,
) {
    // SAFETY: The SSID belongs to the live join request.
    if let Some(name) = unsafe { ssid.as_slice() } {
        station::pack_station_join(join, name, bssid, chanspec, channel);
    }
}

/// # Safety
/// Supply an immutable event. Its storage must outlive use of the returned body.
// SAFETY: The caller dispatches the body before releasing the event.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_sae_event_body(payload: ByteView) -> ByteView {
    // SAFETY: The payload is held throughout event processing.
    unsafe { payload.as_slice() }
        .and_then(station::sae_event_body)
        .map_or(ByteView::EMPTY, ByteView::from)
}

/// # Safety
/// Supply immutable body bytes and a six-byte BSSID. Lend a disjoint writable
/// allocation of 32 + body.count bytes exclusively for this call.
// SAFETY: ControlLink bounds the body against the command capacity before packing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_pack_sae_tx(
    command: *mut MaybeUninit<u8>,
    body: ByteView,
    bssid: &[u8; 6],
    channel: u8,
    id: u32,
) {
    if body.count > isize::MAX as usize - 32 {
        return;
    }
    // SAFETY: The caller keeps the authentication frame live for this copy.
    let Some(data) = (unsafe { body.as_slice() }) else {
        return;
    };
    // SAFETY: The checked size fits in one native command and the output
    // permits uninitialized bytes until the header and body are written.
    let command = unsafe { slice::from_raw_parts_mut(command, 32 + data.len()) };
    station::pack_sae_tx(command, data, bssid, channel, id)
}

/// # Safety
/// Lend a private 60-byte command and separate readable SSID, six-byte
/// BSSID and optional 16-byte PMKID for this call.
// SAFETY: The link worker owns the command and retains all station buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_pack_sae_result(
    command: &mut MaybeUninit<[u8; 60]>,
    ssid: ByteView,
    bssid: &[u8; 6],
    pmkid: Option<&[u8; 16]>,
) {
    // SAFETY: The worker holds the station SSID for this call.
    if let Some(name) = unsafe { ssid.as_slice() } {
        station::pack_sae_result(command, name, bssid, pmkid);
    }
}

/// # Safety
/// Lend a private 164-byte output and separate readable optional six-byte
/// BSSID, 16-byte key and six-byte receive sequence counter.
// SAFETY: ControlLink owns this temporary command and erases it after use.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_pack_ccmp_key(
    out: &mut MaybeUninit<[u8; 164]>,
    bssid: Option<&[u8; 6]>,
    index: u32,
    key: Option<&[u8; 16]>,
    rsc: Option<&[u8; 6]>,
) {
    station::pack_ccmp_key(out, bssid, index, key, rsc);
}

// SAFETY: Flow control and access category are passed as ordinary bytes.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_flow_stopped(flow: u8, category: u8) -> bool {
    station::flow_stopped(flow, category)
}

/// # Safety
/// Lend the first 16 bytes of the transmit buffer exclusively for this call.
// SAFETY: The worker reserves a complete SDPCM and BDC header before the data.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_pack_station_data(
    frame: &mut MaybeUninit<[u8; 16]>,
    size: u16,
    sequence: u8,
    category: u8,
) {
    station::pack_station_data(frame.write([0; 16]), size, sequence, category)
}
