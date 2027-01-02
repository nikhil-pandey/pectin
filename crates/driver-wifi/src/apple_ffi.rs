//! Synchronous WCL and Skywalk adapters for native/apple_*.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage and borrowed WCL wire records and output buffers"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::slice;

use crate::apple::{
    self, Authentication, FIRMWARE_CHANNELS, FirmwareChannel, Inventory, JoinResult,
    SUPPORTED_BYTES,
};
use crate::skywalk::{self, Cursor};
use crate::station::{self, MAX_SSIDS, StationBss, copy_field};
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
    assert!(size_of::<ScanRequest>() == 72 && align_of::<ScanRequest>() == 8);
    assert!(
        offset_of!(ScanRequest, private_address) == 0 && offset_of!(ScanRequest, scan_type) == 4
    );
    assert!(offset_of!(ScanRequest, bssid) == 8 && offset_of!(ScanRequest, channel_count) == 16);
    assert!(offset_of!(ScanRequest, ssid_count) == 20 && offset_of!(ScanRequest, name) == 24);
    assert!(offset_of!(ScanRequest, channels) == 40 && offset_of!(ScanRequest, ssids) == 56);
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
/// Supply the immutable four-byte firmware code and three requested bytes or null.
// SAFETY: The station lock protects the country while the ioctl is handled.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_channel_country_matches(
    country: &[u8; 4],
    requested: Option<&[u8; 3]>,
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
/// Supply a stable initialized message and distinct, exclusively writable
/// aligned result. Retain the message while using any returned view.
// SAFETY: The native scan worker and registry retain each borrowed request.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_read_wcl_scan_request(
    wire: ByteView,
    out: &mut MaybeUninit<ScanRequest>,
) -> bool {
    if wire.count != apple::SCAN_BYTES {
        return false;
    }
    // SAFETY: The complete WCL message is held by the native caller.
    let Some(request) = unsafe { wire.as_slice() }.and_then(apple::scan_request) else {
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
    // SAFETY: The worker holds both views into the immutable request.
    let (name, records) = unsafe {
        (
            request.name.as_slice().unwrap_or_default(),
            request.ssids.as_slice().unwrap_or_default(),
        )
    };
    let success = plan.names(name, records, request.ssid_count, |index, ssid| {
        // scan_target already checked the protocol limit on the record count.
        if let Some(slot) = ssids.get_mut(index) {
            slot.write(ssid.into());
        }
    });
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

// SAFETY: apple_wcl.hpp supplies the firmware status by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_wcl_scan_status(status: u32) -> u32 {
    apple::scan_status(status)
}

// Worker-local state from wifi_native_join_worker.cpp at e15c9aa1. Only
// the views borrow the immutable WCL message. The station owns the beacon.
#[repr(C)]
pub struct JoinPlan {
    ssid: ByteView,
    rsn: ByteView,
    candidates: ByteView,
    candidate_count: u32,
    channel_count: u32,
    channels: [u16; 10],
    open: bool,
    sae: bool,
    first_bssid: [u8; 6],
    beacon_len: usize,
    beacon: [MaybeUninit<u8>; apple::BEACON_HEADER + apple::BEACON_IE_MAX],
}

const _: () = {
    assert!(size_of::<JoinPlan>() == 2216 && align_of::<JoinPlan>() == 8);
    assert!(offset_of!(JoinPlan, ssid) == 0 && offset_of!(JoinPlan, rsn) == 16);
    assert!(offset_of!(JoinPlan, candidates) == 32 && offset_of!(JoinPlan, candidate_count) == 48);
    assert!(offset_of!(JoinPlan, channel_count) == 52 && offset_of!(JoinPlan, channels) == 56);
    assert!(offset_of!(JoinPlan, open) == 76 && offset_of!(JoinPlan, sae) == 77);
    assert!(offset_of!(JoinPlan, first_bssid) == 78);
    assert!(offset_of!(JoinPlan, beacon_len) == 88 && offset_of!(JoinPlan, beacon) == 96);
};

/// # Safety
/// Lend the association message through the last scan and a separate initialized
/// plan. Beacon storage can be uninitialized until a candidate is selected.
// SAFETY: The worker keeps both allocations live throughout the synchronous join.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_prepare_wcl_join(wire: ByteView, plan: &mut JoinPlan) -> bool {
    plan.first_bssid = [0; 6];
    plan.beacon_len = 0;
    if wire.count != apple::JOIN_BYTES {
        return false;
    }
    // SAFETY: The worker holds the complete request, including candidate records.
    let Some(bytes) = (unsafe { wire.as_slice() }) else {
        return false;
    };
    let Ok(request) = apple::join_request(bytes) else {
        return false;
    };
    let Some(first) = apple::candidate_at(request.candidates, 0) else {
        return false;
    };
    station::write_field(&mut plan.first_bssid, &first.bssid);
    plan.ssid = request.ssid.into();
    plan.candidates = request.candidates.into();
    plan.candidate_count = request.candidate_count;
    plan.channel_count = apple::candidate_channels(request.candidates, &mut plan.channels);
    plan.open = matches!(request.authentication, Authentication::Open);
    plan.sae = matches!(request.authentication, Authentication::Wpa3Sae);
    plan.rsn = if plan.open {
        None
    } else {
        station::find_ie(request.association_ies, 48)
    }
    .map(ByteView::from)
    .unwrap_or(ByteView::new(core::ptr::null(), 0));
    true
}

/// # Safety
/// Retain the prepared plan's borrowed request and the firmware record.
/// Exclusively lend separate station and plan outputs during selection.
// SAFETY: The worker never retains scan views beyond this synchronous step.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_select_wcl_join(
    plan: &mut JoinPlan,
    bss: &ScanBss,
    previous: u32,
    selected: &mut StationBss,
) -> u32 {
    // SAFETY: Both views refer to the original association request, and
    // the firmware result remains live until the scan callback returns.
    let (Some(ssid), Some(candidates), Some(ref mut record)) = (
        unsafe { plan.ssid.as_slice() },
        unsafe { plan.candidates.as_slice() },
        unsafe { bss.as_bss() },
    ) else {
        return u32::MAX;
    };
    // Only an AP selected by macOS may supply a missing beacon name.
    if station::hidden_ssid(record.ssid) {
        record.ssid = ssid;
    }
    if !station::matches_personal_network(record, ssid, &[0; 6], None) {
        return u32::MAX;
    }
    let rank = apple::candidate_rank(
        candidates,
        plan.candidate_count,
        record.bssid,
        record.chanspec,
    );
    if !selected.select_personal(
        record,
        rank,
        (previous != u32::MAX).then_some(previous),
        plan.open,
        plan.sae,
    ) {
        return u32::MAX;
    }
    plan.beacon_len = apple::write_beacon(record, &mut plan.beacon);
    rank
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
    if wire.count != apple::JOIN_BYTES {
        return JoinResult::Invalid;
    }
    // SAFETY: The caller holds all message bytes through this synchronous parse.
    let Some(data) = (unsafe { wire.as_slice() }) else {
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
