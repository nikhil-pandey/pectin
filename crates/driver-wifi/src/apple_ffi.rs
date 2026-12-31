//! Synchronous WCL and Skywalk adapters for native/apple_*.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage and borrowed WCL wire records and output buffers"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::slice;

use crate::apple::{
    self, Authentication, Candidate, Channel, FIRMWARE_CHANNELS, FirmwareChannel, Inventory,
    JoinResult, SUPPORTED_BYTES,
};
use crate::skywalk::{self, Cursor};
use crate::station::{MAX_SSIDS, copy_field};
use crate::station_ffi::{ByteView, EscanTarget, ScanBss};
use crate::worker::{self, FailedJoin, Failure, JoinSource, WorkerSchedule};

#[repr(C)]
pub struct ScanRequest {
    private_address: bool,
    scan_type: u32,
    bssid: [MaybeUninit<u8>; 6],
    channel_count: u32,
    ssid_count: u32,
    name: ByteView,
    channels: ByteView,
    ssids: ByteView,
}

#[repr(C)]
pub struct JoinRequest {
    authentication: Authentication,
    ssid: ByteView,
    candidate_count: u32,
    candidates: ByteView,
    association_ies: ByteView,
}

const _: () = {
    assert!(size_of::<FailedJoin>() == 8 && align_of::<FailedJoin>() == 1);
    assert!(
        offset_of!(FailedJoin, connect_complete) == 0 && offset_of!(FailedJoin, associated) == 1
    );
    assert!(offset_of!(FailedJoin, saved) == 2 && offset_of!(FailedJoin, retries) == 3);
    assert!(offset_of!(FailedJoin, radio_up) == 4 && offset_of!(FailedJoin, leave) == 5);
    assert!(offset_of!(FailedJoin, abort) == 6 && offset_of!(FailedJoin, requested) == 7);
    assert!(size_of::<WorkerSchedule>() == 8 && align_of::<WorkerSchedule>() == 4);
    assert!(
        offset_of!(WorkerSchedule, interrupt_ms) == 0
            && offset_of!(WorkerSchedule, poll_up_ms) == 2
    );
    assert!(
        offset_of!(WorkerSchedule, poll_down_ms) == 3
            && offset_of!(WorkerSchedule, telemetry_us) == 4
    );
    assert!(size_of::<FirmwareChannel>() == 6 && align_of::<FirmwareChannel>() == 2);
    assert!(offset_of!(FirmwareChannel, chanspec) == 0 && offset_of!(FirmwareChannel, flags) == 2);
    assert!(offset_of!(FirmwareChannel, widths) == 4);
    assert!(size_of::<Inventory>() == 1072 && align_of::<Inventory>() == 4);
    assert!(offset_of!(Inventory, count) == 0 && offset_of!(Inventory, country) == 4);
    assert!(offset_of!(Inventory, entries) == 8);
    assert!(size_of::<Channel>() == 12 && align_of::<Channel>() == 4);
    assert!(offset_of!(Channel, version) == 0 && offset_of!(Channel, number) == 4);
    assert!(offset_of!(Channel, flags) == 8);
    assert!(size_of::<ScanRequest>() == 72 && align_of::<ScanRequest>() == 8);
    assert!(
        offset_of!(ScanRequest, private_address) == 0 && offset_of!(ScanRequest, scan_type) == 4
    );
    assert!(offset_of!(ScanRequest, bssid) == 8 && offset_of!(ScanRequest, channel_count) == 16);
    assert!(offset_of!(ScanRequest, ssid_count) == 20 && offset_of!(ScanRequest, name) == 24);
    assert!(offset_of!(ScanRequest, channels) == 40 && offset_of!(ScanRequest, ssids) == 56);
    assert!(size_of::<Candidate>() == 8 && align_of::<Candidate>() == 2);
    assert!(offset_of!(Candidate, bssid) == 0 && offset_of!(Candidate, chanspec) == 6);
    assert!(size_of::<JoinRequest>() == 64 && align_of::<JoinRequest>() == 8);
    assert!(offset_of!(JoinRequest, authentication) == 0 && offset_of!(JoinRequest, ssid) == 8);
    assert!(
        offset_of!(JoinRequest, candidate_count) == 24 && offset_of!(JoinRequest, candidates) == 32
    );
    assert!(offset_of!(JoinRequest, association_ies) == 48);
    assert!(size_of::<Authentication>() == 4 && align_of::<Authentication>() == 4);
    assert!(size_of::<JoinResult>() == 4 && align_of::<JoinResult>() == 4);
};

// SAFETY: apple_channels.hpp passes and returns scalar channel fields.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_wcl_primary_channel(chanspec: u16) -> u32 {
    apple::primary_channel(chanspec)
}

// SAFETY: The channel number and flags arrive by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_primary_scan_chanspec(number: u32, flags: u32) -> u16 {
    apple::primary_scan_chanspec(number, flags)
}

/// # Safety
/// Lend the initialized wire bytes immutably and a separate, aligned and
/// initialized inventory exclusively until return.
// SAFETY: read_firmware_channels uses the worker's zeroed inventory and local iovar reply.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_parse_firmware_scan_channels(
    wire: ByteView,
    channels: &mut Inventory,
) -> bool {
    // SAFETY: The worker owns the received length of this reply throughout the call.
    let data = unsafe { wire.as_slice() }.unwrap_or_default();
    apple::parse_channels(data, channels)
}

// SAFETY: apple_channels.hpp supplies only the flag and per_chan_info values.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_firmware_scan_flags(flags: u16, info: u32) -> u16 {
    apple::firmware_scan_flags(flags, info)
}

/// # Safety
/// Lend the first four available country bytes immutably and a distinct
/// writable four-byte code exclusively for this call.
// SAFETY: The worker owns both the country reply and destination inventory.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_read_firmware_country(
    mut country: ByteView,
    code: &mut MaybeUninit<[u8; 4]>,
) -> bool {
    country.count = country.count.min(4);
    // SAFETY: Only the bounded four-byte prefix of the reply can be read.
    let Some(value) = unsafe { country.as_slice() }.and_then(apple::firmware_country) else {
        return false;
    };
    code.write(value);
    true
}

/// # Safety
/// Supply the immutable four-byte firmware code and three requested bytes.
// SAFETY: The station lock protects the country while the ioctl is handled.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_channel_country_matches(
    country: &[u8; 4],
    requested: &[u8; 3],
) -> bool {
    apple::country_matches(country, requested)
}

/// # Safety
/// Lend the initialized inventory immutably and the separate 0x12d8-byte
/// supported-channel ioctl buffer exclusively until return.
// SAFETY: The locked adapter reads the input words before lending the output storage.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_write_supported_channels(
    inventory: &Inventory,
    include: u32,
    exclude: u32,
    reply: &mut [MaybeUninit<u8>; SUPPORTED_BYTES],
) -> u32 {
    apple::supported_channels(inventory, include, exclude, reply)
}

/// # Safety
/// Lend immutable channel records and a separate aligned output slot exclusively.
// SAFETY: WclScanRequest::channel_at retains the request through this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_wcl_channel(
    records: ByteView,
    index: u32,
    out: &mut MaybeUninit<Channel>,
) -> bool {
    // SAFETY: The records are a borrowed range of the initialized scan request.
    let Some(channel) =
        unsafe { records.as_slice() }.and_then(|data| apple::channel_at(data, index))
    else {
        return false;
    };
    out.write(channel);
    true
}

/// # Safety
/// Lend immutable SSID records and a separate aligned output slot exclusively.
/// Retain the request until the returned view is no longer needed.
// SAFETY: WclScanRequest owns only views into the worker's message.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_wcl_ssid(
    records: ByteView,
    index: u32,
    out: &mut MaybeUninit<ByteView>,
) -> bool {
    // SAFETY: The SSID records are a subrange of the live scan request.
    let Some(ssid) = unsafe { records.as_slice() }.and_then(|data| apple::ssid_at(data, index))
    else {
        return false;
    };
    out.write(ssid.into());
    true
}

/// # Safety
/// An exact-length, non-null message must hold N initialized bytes in one
/// allocation that stays immutable while the returned array is borrowed.
unsafe fn message<const N: usize>(wire: &ByteView) -> Option<&[u8; N]> {
    if wire.count != N {
        return None;
    }
    // SAFETY: The length matches the fixed WCL message supplied by the caller.
    unsafe { wire.as_slice() }?.first_chunk()
}

/// # Safety
/// Supply a stable initialized message and distinct, exclusively writable
/// aligned result. Retain the message while using any returned view.
// SAFETY: The native scan worker and registry retain each borrowed request.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_read_wcl_scan_request(
    wire: ByteView,
    out: &mut MaybeUninit<ScanRequest>,
) -> bool {
    // SAFETY: The complete WCL message is held by the native caller.
    let Some(request) = unsafe { message(&wire) }.and_then(apple::scan_request) else {
        return false;
    };
    let out = out.write(ScanRequest {
        private_address: request.private_address,
        scan_type: request.scan_type,
        bssid: [MaybeUninit::uninit(); 6],
        channel_count: request.channel_count,
        ssid_count: request.ssid_count,
        name: request.name.into(),
        channels: request.channels.into(),
        ssids: request.ssids.into(),
    });
    // Use the same bounded field copy as the beacon encoder. A six-byte
    // aggregate copy pulls in the freestanding memcpy that clobbers x18.
    copy_field(&mut out.bssid, request.bssid);
    true
}

/// # Safety
/// Lend the initialized request, its backing bytes and allowed inventory
/// immutably. Lend three disjoint, aligned output objects exclusively. Keep
/// the arrays and request alive for the duration of the targeted scan.
// SAFETY: service_mac80211_scan owns the arrays through the radio call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_build_scan_target(
    request: &ScanRequest,
    allowed: &Inventory,
    target: &mut MaybeUninit<EscanTarget>,
    channels: &mut [MaybeUninit<u16>; FIRMWARE_CHANNELS],
    ssids: &mut [MaybeUninit<ByteView>; MAX_SSIDS],
) -> bool {
    // SAFETY: Both record arrays belong to the live, immutable scan request.
    let requested = unsafe { request.channels.as_slice() }.unwrap_or_default();
    let Some(plan) = apple::scan_target(
        request.scan_type,
        request.name.count != 0,
        request.channel_count,
        request.ssid_count,
        requested,
        allowed,
        channels,
    ) else {
        return false;
    };
    let mut success = plan.channel_count != 0;
    if success && plan.single {
        ssids[0].write(request.name);
    } else if success {
        // SAFETY: The SSID records are held by the worker along with the channel list.
        let records = unsafe { request.ssids.as_slice() }.unwrap_or_default();
        for (index, slot) in ssids
            .iter_mut()
            .take(request.ssid_count as usize)
            .enumerate()
        {
            let Some(name) = apple::ssid_at(records, index as u32) else {
                success = false;
                break;
            };
            slot.write(name.into());
        }
    }
    target.write(EscanTarget {
        active: plan.active,
        channels: channels.as_ptr().cast(),
        channel_count: plan.channel_count,
        ssids: ssids.as_ptr().cast(),
        ssid_count: if plan.single { 1 } else { request.ssid_count },
    });
    success
}

/// # Safety
/// Keep the requested BSSID, SSID records, populated channel list and
/// firmware record with its byte views immutable until return.
// SAFETY: ScanDelivery holds the request and target during each scan callback.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_matches_scan(
    wanted: &[u8; 6],
    ssids: ByteView,
    target: &EscanTarget,
    bss: &ScanBss,
) -> bool {
    let count = target.channel_count as usize;
    if !(1..=FIRMWARE_CHANNELS).contains(&count)
        || target.channels.is_null()
        || !target.channels.is_aligned()
    {
        return false;
    }
    // SAFETY: build_scan_target populated this aligned prefix of the worker's array.
    let channels = unsafe { slice::from_raw_parts(target.channels, count) };
    // SAFETY: The SSID list borrows the worker's WCL request.
    let Some(ssids) = (unsafe { ssids.as_slice() }) else {
        return false;
    };
    // SAFETY: The firmware record remains live through the synchronous callback.
    let Some(ref record) = (unsafe { bss.as_bss() }) else {
        return false;
    };
    apple::matches_scan(wanted, ssids, channels, record)
}

/// # Safety
/// Lend the scan record and its two initialized byte ranges immutably.
/// A non-null destination must exclusively lend capacity writable bytes in
/// one allocation disjoint from the scan record and its views.
// SAFETY: The scan worker and join capture supply their own beacon buffers.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_write_wcl_beacon(
    bss: &ScanBss,
    destination: *mut MaybeUninit<u8>,
    capacity: usize,
) -> usize {
    if destination.is_null()
        || capacity < apple::BEACON_HEADER
        || bss.ssid.count > 32
        || bss.information_elements.count > apple::BEACON_IE_MAX
        || bss.information_elements.count > capacity - apple::BEACON_HEADER
    {
        return 0;
    }
    // SAFETY: The callback holds the firmware record for the entire call.
    let Some(ref record) = (unsafe { bss.as_bss() }) else {
        return 0;
    };
    let length = apple::BEACON_HEADER + record.information_elements.len();
    // SAFETY: The native output is exclusive, byte aligned and large enough
    // for this bounded prefix. No prior contents are required.
    let out = unsafe { slice::from_raw_parts_mut(destination, length) };
    apple::write_beacon(record, out)
}

// SAFETY: apple_wcl.hpp supplies the firmware status by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_wcl_scan_status(status: u32) -> u32 {
    apple::scan_status(status)
}

/// # Safety
/// Exclusively lend a live completion flag and four separate writable bytes.
// SAFETY: ScanEvents::complete posts the payload only after both borrows end.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_scan_complete(
    completed: &mut bool,
    status: u32,
    payload: &mut MaybeUninit<[u8; 4]>,
) -> bool {
    apple::complete(completed, status, payload)
}

/// # Safety
/// Lend immutable candidate bytes and a separate aligned output slot exclusively.
// SAFETY: WclJoinRequest::candidate_at retains its message during this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_wcl_candidate(
    records: ByteView,
    index: u32,
    out: &mut MaybeUninit<Candidate>,
) -> bool {
    // SAFETY: All candidate records occupy a subrange of the live join request.
    let Some(candidate) =
        unsafe { records.as_slice() }.and_then(|data| apple::candidate_at(data, index))
    else {
        return false;
    };
    out.write(candidate);
    true
}

/// # Safety
/// Lend the candidate records immutably and a separate zeroed channel array exclusively.
// SAFETY: begin_wcl_native_join retains the message and owns all ten slots.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_candidate_channels(
    records: ByteView,
    channels: &mut [u16; 10],
) -> u32 {
    // SAFETY: The records occupy the validated prefix of the WCL candidate list.
    let records = unsafe { records.as_slice() }.unwrap_or_default();
    apple::candidate_channels(records, channels)
}

/// # Safety
/// Supply a stable candidate list and the six-byte BSSID from the scan result.
// SAFETY: The radio worker compares the live join message and scan record synchronously.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_wcl_candidate_rank(
    records: ByteView,
    count: u32,
    bssid: &[u8; 6],
    chanspec: u16,
) -> u32 {
    // SAFETY: The candidate records remain in the immutable join message.
    let candidates = unsafe { records.as_slice() }.unwrap_or_default();
    apple::candidate_rank(candidates, count, bssid, chanspec)
}

/// # Safety
/// Supply a stable initialized message and a separate, exclusively writable
/// aligned result. Keep the message alive while using the returned views.
// SAFETY: The worker owns the association message during candidate selection.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_read_wcl_join_request(
    wire: ByteView,
    out: &mut MaybeUninit<JoinRequest>,
) -> JoinResult {
    // SAFETY: The caller holds all message bytes through this synchronous parse.
    let Some(data) = (unsafe { message(&wire) }) else {
        return JoinResult::Invalid;
    };
    let request = match apple::join_request(data) {
        Ok(request) => request,
        Err(result) => return result,
    };
    out.write(JoinRequest {
        authentication: request.authentication,
        ssid: request.ssid.into(),
        candidate_count: request.candidate_count,
        candidates: request.candidates.into(),
        association_ies: request.association_ies.into(),
    });
    JoinResult::Valid
}

// SAFETY: The locked worker passes all request flags by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_join_source(
    requested: bool,
    associated: bool,
    connected: bool,
    pending_retry: bool,
    saved: bool,
    radio_up: bool,
) -> JoinSource {
    worker::join_source(
        requested,
        associated,
        connected,
        pending_retry,
        saved,
        radio_up,
    )
}

// SAFETY: The worker copies the checked eight-byte record while holding the endpoint lock.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_join_failure(join: FailedJoin) -> Failure {
    join.action()
}

// SAFETY: The worker supplies byte-valued states and receives a pointer-free schedule.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_worker_schedule(
    station: u8,
    tx: u8,
    rx_more: bool,
    retry_pending: bool,
) -> WorkerSchedule {
    worker::schedule(station, tx, rx_more, retry_pending)
}

// SAFETY: Skywalk passes a frame length by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_skywalk_frame(bytes: usize) -> bool {
    apple::skywalk_frame(bytes)
}

// SAFETY: The adapter reads these scalar dimensions before mapping a packet buffer.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_skywalk_fragment(
    length: u32,
    offset: u32,
    capacity: u32,
    copied: u32,
) -> bool {
    apple::skywalk_fragment(length, offset, capacity, copied)
}

#[repr(C)]
pub struct RingStep {
    slot: u32,
    next: u32,
}

#[repr(C)]
pub struct RingCursors {
    rings: [Cursor; skywalk::CATEGORIES],
}

const _: () = {
    assert!(size_of::<Cursor>() == 8 && align_of::<Cursor>() == 4);
    assert!(offset_of!(Cursor, head) == 0 && offset_of!(Cursor, tail) == 4);
    assert!(size_of::<RingStep>() == 8 && align_of::<RingStep>() == 4);
    assert!(offset_of!(RingStep, slot) == 0 && offset_of!(RingStep, next) == 4);
    assert!(size_of::<RingCursors>() == 32 && align_of::<RingCursors>() == 4);
    assert!(offset_of!(RingCursors, rings) == 0);
};

// SAFETY: apple_skywalk.hpp supplies only copied queue indices and a direction.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_skywalk_step(mut cursor: Cursor, push: bool) -> RingStep {
    let (slot, next) = if push {
        (cursor.push(), cursor.tail)
    } else {
        (cursor.pop(), cursor.head)
    };
    RingStep {
        slot: slot.unwrap_or(skywalk::SLOTS),
        next,
    }
}

// SAFETY: Only a by-value snapshot and scalar selection inputs cross the ABI.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_skywalk_category(
    cursors: RingCursors,
    transmit: bool,
    skipped: u32,
) -> u32 {
    skywalk::select(&cursors.rings, transmit, skipped).unwrap_or(skywalk::CATEGORIES) as u32
}
