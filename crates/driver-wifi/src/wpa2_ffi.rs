//! Only the native radio worker and the platform AES block operation use this ABI.
#![allow(
    unsafe_code,
    reason = "Synchronous station storage, borrowed views and the AES callback"
)]

use crate::station_ffi::ByteView;
use crate::wpa2::{Action, Response, Supplicant};
use crate::wpa2_auth::Block;
use core::mem::offset_of;

const _: () = {
    assert!(size_of::<Supplicant>() == 444 && align_of::<Supplicant>() == 4);
    assert!(offset_of!(Supplicant, armed) == 0);
    assert!(size_of::<Response>() == 432 && align_of::<Response>() == 8);
    assert!(offset_of!(Response, action) == 0 && offset_of!(Response, reply) == 1);
    assert!(offset_of!(Response, len) == 376 && offset_of!(Response, tk) == 384);
    assert!(offset_of!(Response, gtk) == 400 && offset_of!(Response, rsc) == 416);
    assert!(offset_of!(Response, gtk_index) == 424 && offset_of!(Response, have_gtk) == 425);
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

// SAFETY: The worker lends distinct, initialized state and response records.
// The RSN element lives in the completed firmware association reply.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_wpa2_associated(
    state: &mut Supplicant,
    rsn: ByteView,
    out: &mut Response,
) {
    // SAFETY: The association bytes remain stable throughout this call.
    let Some(rsn) = (unsafe { rsn.as_slice() }) else {
        out.action = Action::None;
        return;
    };
    state.set_association(rsn, out);
}

type Decrypt = unsafe extern "C" fn(*const u8, *const u8, *mut u8) -> bool;

// SAFETY: The worker lends distinct, initialized state and response records
// and retains the entire received frame. The AES operation is synchronous.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_wpa2_receive(
    state: &mut Supplicant,
    frame: ByteView,
    decrypt: Option<Decrypt>,
    out: &mut Response,
) {
    // SAFETY: The receive buffer is stable until the dispatch callback returns.
    let frame = unsafe { frame.as_slice() }.unwrap_or_default();
    let mut block = |key: &Block, input: &Block, result: &mut Block| {
        // SAFETY: The platform reads two complete blocks and exclusively
        // writes one independent result. No pointer escapes the operation.
        decrypt.is_some_and(|decrypt| unsafe {
            decrypt(key.as_ptr(), input.as_ptr(), result.as_mut_ptr())
        })
    };
    state.receive(frame, &mut block, out);
}
