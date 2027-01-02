//! Remaining native WPA2 setup calls from the radio worker.
#![allow(
    unsafe_code,
    reason = "Synchronous station storage and borrowed association views"
)]

use crate::station_ffi::ByteView;
use crate::wpa2::Supplicant;
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Supplicant>() == 444 && align_of::<Supplicant>() == 4);
    assert!(offset_of!(Supplicant, armed) == 0);
};

// SAFETY: The station exclusively lends its zero-initialized or previously armed state.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_wpa2_reset(state: &mut Supplicant) {
    state.reset();
}

// SAFETY: The worker holds separate station and key storage and retains all
// input arrays and the association request until this call returns.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_wpa2_arm(
    state: &mut Supplicant,
    pmk: Option<&[u8; 32]>,
    peer: Option<&[u8; 6]>,
    station: Option<&[u8; 6]>,
    rsn: ByteView,
    seed: u64,
) -> bool {
    // SAFETY: The bytes belong to the current join or roam request.
    let rsn = unsafe { rsn.as_slice() };
    if let (Some(pmk), Some(peer), Some(station), Some(rsn)) = (pmk, peer, station, rsn) {
        state.arm(pmk, peer, station, rsn, seed)
    } else {
        state.reset();
        false
    }
}
