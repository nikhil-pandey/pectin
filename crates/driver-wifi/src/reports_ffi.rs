//! C ABI for native/reports.hpp. Output records may be uninitialized.
#![allow(unsafe_code, reason = "C linkage for borrowed Apple80211 records")]

use core::mem::{MaybeUninit, align_of, offset_of, size_of};

use crate::apple::BEACON_HEADER;
use crate::reports::{self, Quality, Rate};
use crate::station_ffi::ByteView;

const _: () = {
    assert!(size_of::<Rate>() == 8 && align_of::<Rate>() == 2);
    assert!(offset_of!(Rate, kind) == 0 && offset_of!(Rate, mcs) == 1);
    assert!(offset_of!(Rate, streams) == 2 && offset_of!(Rate, width_mhz) == 4);
    assert!(offset_of!(Rate, guard_ns) == 6);
    assert!(size_of::<Quality>() == 12 && align_of::<Quality>() == 4);
    assert!(offset_of!(Quality, rssi) == 0 && offset_of!(Quality, noise) == 2);
    assert!(offset_of!(Quality, tx_packets) == 4 && offset_of!(Quality, rx_packets) == 8);
};

fn zero<const N: usize>(record: &mut MaybeUninit<[u8; N]>) -> &mut [u8; N] {
    record.write([0; N])
}

/// # Safety
/// Supply the two initialized request bytes and two separate writable bytes.
// SAFETY: The controller lends the country field and a stack result before locking.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_regulatory_country(
    code: &[u8; 2],
    out: &mut MaybeUninit<[u8; 2]>,
) -> bool {
    let Some(country) = reports::regulatory_country(code) else {
        return false;
    };
    out.write(country);
    true
}

/// # Safety
/// Exclusively lend a full beacon reply and a separate immutable station cache
/// with its reported prefix initialized when the length is in range.
// SAFETY: The registry holds the station lock through the copy into the caller's reply.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_bss_info(
    out: &mut MaybeUninit<[u8; reports::BEACON_BYTES]>,
    beacon: *const u8,
    len: usize,
    rssi: i16,
    noise: i16,
) -> bool {
    if !(BEACON_HEADER..=reports::BEACON_BYTES).contains(&len) {
        return false;
    }
    let view = ByteView::new(beacon, len);
    // SAFETY: Only the initialized prefix within active_beacon is borrowed.
    let Some(beacon) = (unsafe { view.as_slice() }) else {
        return false;
    };
    reports::bss_info(zero(out), beacon, rssi, noise);
    true
}

/// # Safety
/// Exclusively lend the 56-byte traffic reply.
// SAFETY: The registry supplies the full caller buffer and snapshots by value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_traffic_counters(
    out: &mut MaybeUninit<[u8; 56]>,
    tx: u64,
    rx: u64,
    now_usec: u64,
) {
    reports::traffic_counters(zero(out), tx, rx, now_usec);
}

/// # Safety
/// Exclusively lend the 548-byte reply and a separate immutable station cache
/// with its reported prefix initialized when the length is in range.
// SAFETY: The registry holds the station lock until the reply is complete.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_extended_bss_info(
    out: &mut MaybeUninit<[u8; 548]>,
    chanspec: u16,
    rsn: *const u8,
    len: usize,
) {
    let view = ByteView::new(rsn, len);
    let element = if len <= reports::ACTIVE_RSN_BYTES {
        // SAFETY: The length fits active_rsn and the lock protects the reported bytes.
        unsafe { view.as_slice() }.unwrap_or_default()
    } else {
        &[]
    };
    reports::extended_bss_info(zero(out), chanspec, element);
}

/// # Safety
/// A non-null pointer must exclusively lend the indicated writable prefix
/// for the returned lifetime. No caller needs more than one report.
unsafe fn output<'a>(
    out: *mut MaybeUninit<u8>,
    capacity: usize,
    size: usize,
) -> Option<&'a mut [MaybeUninit<u8>]> {
    let prefix = core::ptr::slice_from_raw_parts_mut(out, capacity.min(size));
    // SAFETY: The prefix is bounded by the supplied allocation and report size.
    // Null indicates a missing destination, and no bytes need initialization.
    unsafe { prefix.as_mut() }
}

/// # Safety
/// Pass null or exclusively lend up to 28 writable bytes within capacity.
// SAFETY: The driver passes the buffer together with its caller's capacity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_card_capabilities(
    out: *mut MaybeUninit<u8>,
    capacity: usize,
) -> bool {
    // SAFETY: Only the reported prefix of the reply is borrowed.
    reports::capabilities(unsafe { output(out, capacity, 28) })
}

/// # Safety
/// Exclusively lend an association record and any separate six-byte peer read-only.
// SAFETY: The boot adapter passes a stack event and a nullable station BSSID.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_assoc_event(
    out: &mut MaybeUninit<[u8; 28]>,
    status: u16,
    reason: u16,
    assoc: bool,
    peer: Option<&[u8; 6]>,
) {
    reports::association(zero(out), status, reason, assoc, peer.unwrap_or(&[0; 6]));
}

/// # Safety
/// Exclusively lend an SSID event and any separate six-byte peer read-only.
// SAFETY: The boot adapter supplies a stack event and a nullable station BSSID.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_set_ssid_event(
    out: &mut MaybeUninit<[u8; 20]>,
    status: u16,
    reason: u16,
    peer: Option<&[u8; 6]>,
) {
    reports::set_ssid(zero(out), status, reason, peer.unwrap_or(&[0; 6]));
}

/// # Safety
/// Exclusively lend a connection record and any separate six-byte peer read-only.
// SAFETY: The boot adapter passes a stack event and a nullable station BSSID.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_connect_event(
    out: &mut MaybeUninit<[u8; 164]>,
    status: u16,
    reason: u16,
    peer: Option<&[u8; 6]>,
) {
    reports::connect(zero(out), status, reason, peer.unwrap_or(&[0; 6]));
}

/// # Safety
/// Exclusively lend a link record and any separate six-byte peer read-only.
// SAFETY: The boot adapter supplies a stack event and a nullable station BSSID.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_link_status(
    out: &mut MaybeUninit<[u8; 16]>,
    peer: Option<&[u8; 6]>,
    up: bool,
    reason: u32,
) {
    reports::link_status(zero(out), peer.unwrap_or(&[0; 6]), up, reason);
}

/// # Safety
/// Exclusively lend a deauthentication event and any separate six-byte peer read-only.
// SAFETY: The boot adapter supplies a stack event and a nullable station BSSID.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_deauth_event(
    out: &mut MaybeUninit<[u8; 20]>,
    reason: u16,
    peer: Option<&[u8; 6]>,
    deauth: bool,
) {
    reports::deauth(zero(out), reason, peer.unwrap_or(&[0; 6]), deauth);
}

/// # Safety
/// Exclusively lend a complete channel record.
// SAFETY: The adapter checks non-null and capacity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_channel_data(
    out: &mut MaybeUninit<[u8; 16]>,
    channel: u32,
    flags: u32,
) -> bool {
    if channel == 0 {
        return false;
    }
    reports::channel(zero(out), channel, flags);
    true
}

/// # Safety
/// Exclusively lend a complete rate record.
// SAFETY: The adapter checks non-null and capacity.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_rate_data(out: &mut MaybeUninit<[u8; 24]>, mbps: u32) {
    reports::rate(zero(out), mbps);
}

// SAFETY: Native and Rust check the layout of this by-value record.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_decode_nrate(word: u32) -> Rate {
    reports::decode(word)
}

/// # Safety
/// Exclusively lend an MCS record and a separate, aligned, initialized rate read-only.
// SAFETY: The registry adapter supplies the caller buffer and its local rate.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_mcs(out: &mut MaybeUninit<[u8; 8]>, rate: &Rate) {
    reports::mcs(zero(out), rate);
}

/// # Safety
/// Exclusively lend a VHT record and a separate, aligned, initialized rate read-only.
// SAFETY: The registry adapter supplies the caller buffer and its local rate.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_vht_mcs(out: &mut MaybeUninit<[u8; 20]>, rate: &Rate) {
    reports::vht_mcs(zero(out), rate);
}

/// # Safety
/// Exclusively lend a complete availability record.
// SAFETY: The registry adapter supplies the entire local event.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_availability(
    out: &mut MaybeUninit<[u8; 248]>,
    available: bool,
    reason: u32,
) {
    reports::availability(out, available, reason);
}

/// # Safety
/// Pass null or exclusively lend up to 52 writable bytes within capacity.
// SAFETY: The registry passes the reply capacity and a snapshot of the RSSI.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_rssi(
    out: *mut MaybeUninit<u8>,
    capacity: usize,
    dbm: i16,
) -> bool {
    // SAFETY: Only the reported prefix of the reply is borrowed.
    reports::rssi(unsafe { output(out, capacity, 52) }, dbm)
}

/// # Safety
/// Exclusively lend a complete report and a separate, aligned, initialized link read-only.
// SAFETY: The boot adapter retains both records until this call returns.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_link_quality(
    out: &mut MaybeUninit<[u8; 592]>,
    link: &Quality,
) -> bool {
    reports::quality(out, link)
}
