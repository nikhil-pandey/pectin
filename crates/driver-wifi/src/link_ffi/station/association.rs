//! Association and roam checks from cyw43455_link.cpp at e41c679f.
use super::{Active, Worker};
use crate::station::{self, StationBss, copy_field, find_ie, mac_number};
use core::mem::MaybeUninit;
use pectin_kernel_iokit::log_words;

impl Active<'_> {
    fn association<'a>(&mut self, ies: &'a mut [u8; 512]) -> Option<(&'a [u8], &'a [u8])> {
        let count = self.query(262, Some(c"assoc_info"), ies, true, &[])?;
        if count < 8 {
            return None;
        }
        let request = u32::from_le_bytes(*ies.first_chunk()?) as usize;
        let response = u32::from_le_bytes(*ies[4..].first_chunk()?);
        if request == 0 || request > ies.len() {
            return None;
        }
        ies.fill(0);
        let count = self.query(262, Some(c"assoc_req_ies"), ies, true, &[])?;
        let elements = ies.get(..count)?.get(..request)?;
        let rsn = find_ie(elements, 48)?;
        if !station::rsn_personal(rsn, self.events().sae) {
            return None;
        }
        let extension = find_ie(elements, 244)
            .filter(|ie| ie.len() <= 17)
            .unwrap_or_default();
        // SAFETY: Two unsigned lengths followed by the size_t RSN length.
        unsafe {
            log_words(
                c"[pectin:wifi] firmware association RSNE read (request=%u response=%u rsn=%zu)\n",
                &[request as u64, response.into(), rsn.len() as u64],
            )
        }
        Some((rsn, extension))
    }
}

// SAFETY: The worker owns the controller for both queries. The station
// supplies disjoint output storage for two complete IEs and the extension
// length. Use the outputs only after the last synchronous callback.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_association_rsn(
    worker: Worker,
    out: *mut [MaybeUninit<u8>; 257],
    rsnxe: *mut [MaybeUninit<u8>; 17],
    rsnxe_bytes: *mut u32,
) -> u32 {
    // SAFETY: The native worker and output slots satisfy the same exclusive borrow.
    unsafe { association_rsn(&worker, out, rsnxe, rsnxe_bytes) }
}

/// # Safety
/// The active worker owns its radio exclusively. The writable outputs must
/// be disjoint from each other and from the event dispatch context.
pub(super) unsafe fn association_rsn(
    worker: &Worker,
    out: *mut [MaybeUninit<u8>; 257],
    rsnxe: *mut [MaybeUninit<u8>; 17],
    rsnxe_bytes: *mut u32,
) -> u32 {
    let mut ies = [0; 512];
    let Some((rsn, extension)) = Active::new(worker).association(&mut ies) else {
        return 0;
    };
    // SAFETY: A complete IE is at most 257 bytes. The extension was bounded
    // above and all three outputs are exclusive until return.
    unsafe {
        copy_field(&mut *out, rsn);
        copy_field(&mut *rsnxe, extension);
        rsnxe_bytes.write(extension.len() as u32);
    }
    rsn.len() as u32
}

// SAFETY: The station worker lends a live controller, an initialized BSS
// and separate writable storage for a full IE and its length. No borrow of
// these outputs spans a command that can synchronously deliver an event.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_confirm_roam(
    worker: Worker,
    selected: *mut StationBss,
    out: *mut [MaybeUninit<u8>; 257],
    length: *mut u32,
) -> bool {
    // SAFETY: The native worker and output slots satisfy the same exclusive borrow.
    unsafe { confirm_roam(&worker, selected, out, length) }
}

/// # Safety
/// Supply a live worker, a constructed BSS and disjoint output slots.
/// The synchronous event handlers must not borrow these outputs.
pub(super) unsafe fn confirm_roam(
    worker: &Worker,
    selected: *mut StationBss,
    out: *mut [MaybeUninit<u8>; 257],
    length: *mut u32,
) -> bool {
    let mut active = Active::new(worker);
    if active.events().phase != 4 || active.events().sae {
        return false;
    }
    let mut peer = [0; 6];
    if !active.read_bssid(&mut peer) || active.events().association.roam_peer != peer {
        // SAFETY: Literal with no format arguments.
        unsafe { log_words(c"[pectin:wifi] WPA2 roam BSSID readback mismatch\n", &[]) }
        return false;
    }
    let mut response = [0; 2048];
    // WLC_GET_BSS_INFO prefixes the returned BSS with the buffer size.
    let selector = (response.len() as u32).to_le_bytes();
    let count = active
        .query(136, None, &mut response, true, &selector)
        .unwrap_or(0);
    let association = &active.events().association;
    let record = response
        .get(4..count)
        .and_then(|data| station::parse_bss(data, None));
    let Some(current) = record.as_ref().filter(|bss| {
        station::matches_personal_network(
            bss,
            association.ssid(),
            &association.roam_peer,
            Some(&peer),
        )
    }) else {
        // SAFETY: One unsigned response length.
        unsafe {
            log_words(
                c"[pectin:wifi] WPA2 roam BSS information unverified (bytes=%u)\n",
                &[count as u64],
            )
        }
        return false;
    };
    let mut ies = [0; 512];
    let request = active.association(&mut ies).map_or(0, |(rsn, _)| {
        // SAFETY: One bounded IE copied into the worker's separate buffer.
        unsafe { copy_field(&mut *out, rsn) }
        rsn.len() as u32
    });
    // SAFETY: Even a failed association read publishes its zero length here.
    unsafe { length.write(request) }
    if request == 0
        || active.events().phase != 4
        || !active.clear_keys()
        || !active.read_bssid(&mut peer)
        || active.events().association.roam_peer != peer
        || active.events().phase != 4
    {
        // SAFETY: One unsigned RSN length.
        unsafe {
            log_words(
                c"[pectin:wifi] WPA2 roam security handoff failed (request_rsn=%u)\n",
                &[request.into()],
            )
        }
        return false;
    }
    // SAFETY: All queries and callbacks have returned. The station owns
    // this constructed result independently of the firmware packet.
    let selected = unsafe { &mut *selected };
    selected.copy_personal(
        current,
        find_ie(current.information_elements, 48).unwrap_or_default(),
    );
    let state = active.events();
    station::write_field(&mut state.association.bssid, &peer);
    state.phase = 2;
    // SAFETY: The 64-bit MAC precedes three promoted unsigned words.
    unsafe {
        log_words(
            c"[pectin:wifi] WPA2 roam verified (bssid=%012llx channel=%u chanspec=%04x generation=%u)\n",
            &[mac_number(&peer), selected.channel.into(), selected.chanspec.into(), state.association.generation.into()],
        )
    }
    true
}
