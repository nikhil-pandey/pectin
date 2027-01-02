//! Synchronous WCL and Skywalk adapters for native/apple_*.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage and borrowed WCL wire records and output buffers"
)]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::apple::{self, Authentication, FirmwareChannel, Inventory, JoinResult, SUPPORTED_BYTES};
use crate::station;
#[cfg(target_os = "none")]
use crate::station::StationBss;
use crate::station_ffi::ByteView;
use crate::worker::{self, FailedJoin, Failure, JoinSource, WorkerSchedule};

#[cfg(all(target_os = "none", not(feature = "debug-station")))]
#[repr(C)]
pub struct ScanRequest {
    private_address: bool,
    scan_type: u32,
}

#[cfg(all(target_os = "none", not(feature = "debug-station")))]
const _: () = {
    assert!(size_of::<ScanRequest>() == 8 && align_of::<ScanRequest>() == 4);
    assert!(
        offset_of!(ScanRequest, private_address) == 0 && offset_of!(ScanRequest, scan_type) == 4
    );
};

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
/// aligned result. The registry retains only the type and privacy flag.
// SAFETY: The WCL registry keeps the input alive until validation returns.
#[cfg(all(target_os = "none", not(feature = "debug-station")))]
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
    out.write(ScanRequest {
        private_address: request.private_address,
        scan_type: request.scan_type,
    });
    true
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

#[cfg(target_os = "none")]
impl JoinPlan {
    pub(crate) fn channels(&self) -> &[u16] {
        self.channels
            .get(..self.channel_count as usize)
            .unwrap_or_default()
    }
}

/// # Safety
/// Retain the prepared plan's borrowed request and the firmware record.
/// Exclusively lend separate station and plan outputs during selection.
#[cfg(target_os = "none")]
pub(crate) unsafe fn select_wcl_join<'a>(
    plan: &'a mut JoinPlan,
    record: &mut station::ScanBss<'a>,
    previous: Option<u32>,
    selected: &mut StationBss,
) -> u32 {
    // SAFETY: Both views refer to the original association request, and
    // the station holds it throughout the synchronous selection.
    let (Some(ssid), Some(candidates)) = (unsafe { plan.ssid.as_slice() }, unsafe {
        plan.candidates.as_slice()
    }) else {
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
    if !selected.select_personal(record, rank, previous, plan.open, plan.sae) {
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
