//! Firmware event delivery, association and roaming from cyw43455_link.cpp at 0b6a3ac8.
use super::{Active, Association, Events};
#[cfg(native_wifi_reference)]
use crate::link_host::reference::scan as profile;
#[cfg(not(native_wifi_reference))]
use crate::station as profile;
#[cfg(target_os = "none")]
use crate::station::mac_number;
use crate::station::{FirmwareEvent, SaeRequest};
use crate::station_ffi::ScanBss;
use core::mem::MaybeUninit;
#[cfg(target_os = "none")]
use pectin_kernel_iokit::log_words;

const IDLE: u8 = 0;
const JOINING: u8 = 1;
const ASSOCIATED: u8 = 2;
const CONNECTED: u8 = 3;
const ROAMING: u8 = 4;
const FAILED: u8 = 5;

const SET_SSID: u32 = 0;
const DEAUTH: u32 = 5;
const DEAUTH_IND: u32 = 6;
const DISASSOC_IND: u32 = 12;
const LINK: u32 = 16;
const ROAM: u32 = 19;
const PSK_SUP: u32 = 46;
const ESCAN: u32 = 69;
const PARTIAL: u32 = 8;
const AUTH_REQUEST: u32 = 187;
const AUTH_FRAME: u32 = 188;
const AUTH_TX_STATUS: u32 = 189;

pub(super) const STATION_MASK: u64 = (1 << SET_SSID)
    | (1 << DEAUTH)
    | (1 << DEAUTH_IND)
    | (1 << DISASSOC_IND)
    | (1 << LINK)
    | (1 << ROAM)
    | (1 << PSK_SUP);

impl Association {
    pub(super) fn ssid(&self) -> &[u8] {
        let bytes = self
            .ssid
            .get(..self.ssid_bytes as usize)
            .unwrap_or_default();
        // SAFETY: The initial count is zero. The join path copies the
        // selected name before publishing a joining station to the worker.
        unsafe { bytes.assume_init_ref() }
    }
}

impl Events {
    fn authenticate(&mut self, _operation: u8, _packet: &[u8]) {
        #[cfg(all(target_os = "none", feature = "debug-station"))]
        // SAFETY: external_auth established that the worker installed its
        // pinned inbox. It copies the supplied packet before returning.
        unsafe {
            super::debug::inbox(&mut self.context).authenticate(_operation, _packet);
        }
    }

    fn note_sae_event(&mut self) -> bool {
        if self.sae && self.phase == JOINING && self.sae_logs < 16 {
            self.sae_logs += 1;
            return true;
        }
        false
    }
}

impl Active<'_> {
    pub(super) fn receive_event(&mut self, body: &[u8]) {
        let state = self.events();
        if !state.scan.pending && !state.receiving() {
            return;
        }
        let parsed = profile::parse_bdc(body).and_then(|frame| {
            Some((
                frame.interface,
                profile::parse_firmware_event(frame.ethernet)?,
            ))
        });
        let Some((interface, event)) = parsed else {
            if state.scan.pending {
                state.scan.invalid = state.scan.invalid.wrapping_add(1);
            }
            if state.note_sae_event() {
                #[cfg(target_os = "none")]
                // SAFETY: The format takes one size_t.
                unsafe {
                    log_words(
                        c"[pectin:wifi] SAE event channel frame rejected (bytes=%zu)\n",
                        &[body.len() as u64],
                    )
                }
            }
            return;
        };
        if state.note_sae_event() {
            #[cfg(target_os = "none")]
            // SAFETY: The format consumes nine numeric words, with flags
            // and byte indexes promoted to unsigned and a 64-bit peer.
            unsafe {
                log_words(
                    c"[pectin:wifi] SAE firmware event=%u status=%u reason=%u flags=%04x bytes=%zu peer=%012llx bdc=%u ifidx=%u bsscfg=%u\n",
                    &[event.kind.into(), event.status.into(), event.reason.into(), event.flags.into(),
                      event.payload.len() as u64, mac_number(event.peer), interface.into(),
                      event.interface.into(), event.bsscfg.into()],
                )
            }
        }
        if interface != 0 || event.interface != 0 || event.bsscfg != 0 {
            return;
        }
        if state.receiving() {
            self.station_event(&event);
        }
        let scan = &mut self.events().scan;
        if !scan.pending || event.kind != ESCAN {
            return;
        }
        if let Some(header) = event.payload.first_chunk::<12>()
            && u16::from_le_bytes([header[8], header[9]]) != scan.id
        {
            return;
        }
        if event.status != PARTIAL {
            scan.status = event.status;
            scan.pending = false;
            return;
        }
        let mut output = MaybeUninit::uninit();
        let parsed = profile::parse_bss(event.payload, Some(scan.id))
            .map(|bss| ScanBss::write(&mut output, bss));
        let Some(bss) = parsed else {
            scan.invalid = scan.invalid.wrapping_add(1);
            return;
        };
        if scan.reports == 0 || bss.rssi > scan.strongest_rssi {
            scan.strongest_rssi = bss.rssi;
            scan.strongest_chanspec = bss.chanspec;
        }
        scan.reports = scan.reports.wrapping_add(1);
        let report = scan.report;
        let context = scan.context;
        if let Some(selection) = &mut self.selection {
            selection.consider(bss);
        } else if let Some(report) = report {
            // SAFETY: The scanner keeps its native report context alive
            // until it clears this callback. Both views borrow this event.
            unsafe { report(context, bss) }
        }
    }

    fn station_event(&mut self, event: &FirmwareEvent<'_>) {
        let state = self.events();
        if matches!(state.phase, IDLE | FAILED) {
            return;
        }
        match event.kind {
            ROAM => self.roam(event),
            AUTH_REQUEST | AUTH_FRAME | AUTH_TX_STATUS if state.sae && state.phase == JOINING => {
                self.external_auth(event)
            }
            PSK_SUP => self.supplicant(event),
            DEAUTH | DEAUTH_IND | DISASSOC_IND | LINK | SET_SSID => {
                if matches!(event.kind, DEAUTH | DEAUTH_IND | DISASSOC_IND)
                    || (event.kind == LINK && event.flags & 1 == 0)
                    || (event.kind == SET_SSID && event.status != 0)
                {
                    #[cfg(target_os = "none")]
                    // SAFETY: Three unsigned fields followed by a 64-bit peer.
                    unsafe {
                        log_words(c"[pectin:wifi] station link failed (event=%u status=%u reason=%u peer=%012llx)\n",
                            &[event.kind.into(), event.status.into(), event.reason.into(), mac_number(event.peer)])
                    }
                    state.association.reason = event.reason.max(1) as u16;
                    state.association.deauth = event.kind != DISASSOC_IND;
                    state.phase = FAILED;
                } else if state.phase == JOINING
                    && event.kind == SET_SSID
                    && *event.peer == state.association.bssid
                {
                    state.phase = if state.association.open {
                        CONNECTED
                    } else {
                        ASSOCIATED
                    };
                    #[cfg(target_os = "none")]
                    {
                        let explanation = if state.association.open {
                            c"open -> connected"
                        } else if state.association.fw_supplicant {
                            c"awaiting firmware PSK_SUP"
                        } else if state.sae {
                            c"awaiting host WPA3 handshake"
                        } else {
                            c"awaiting host WPA2 handshake"
                        };
                        // SAFETY: The selected static label remains live.
                        unsafe {
                            log_words(
                                c"[pectin:wifi] station associated (%s)\n",
                                &[explanation.as_ptr() as u64],
                            )
                        }
                    }
                }
            }
            _ => {}
        }
    }

    fn roam(&mut self, event: &FirmwareEvent<'_>) {
        let state = self.events();
        let debug = state.debug_receiver();
        let current = &mut state.association;
        #[cfg(target_os = "none")]
        // SAFETY: Two unsigned words followed by two 64-bit peer addresses.
        unsafe {
            log_words(c"[pectin:wifi] firmware roam (status=%u reason=%u peer=%012llx expected=%012llx)\n",
                &[event.status.into(), event.reason.into(), mac_number(event.peer), mac_number(&current.bssid)])
        }
        let peer = if state.phase == ROAMING {
            &current.roam_peer
        } else {
            &current.bssid
        };
        if event.status != 0 || event.peer == peer {
            return;
        }
        if state.phase == CONNECTED
            && !state.sae
            && profile::unicast_bssid(event.peer)
            && (state.roam.is_some() || debug)
        {
            crate::station::write_field(&mut current.roam_peer, event.peer);
            current.generation = current.generation.wrapping_add(1);
            state.phase = ROAMING;
            let context = state.context;
            if let Some(roam) = state.roam {
                // SAFETY: The native station only marks a pending roam.
                unsafe { roam(context) }
            }
            #[cfg(all(target_os = "none", feature = "debug-station"))]
            if debug {
                // SAFETY: This worker lent its inbox exclusively during dispatch.
                unsafe { super::debug::inbox(&mut state.context).roam() }
            }
        } else if matches!(state.phase, CONNECTED | ASSOCIATED | ROAMING) {
            #[cfg(target_os = "none")]
            // SAFETY: This static format consumes no additional words.
            unsafe {
                log_words(
                    c"[pectin:wifi] firmware peer change requires a new association\n",
                    &[],
                )
            }
            state.phase = FAILED;
        }
    }

    fn external_auth(&mut self, event: &FirmwareEvent<'_>) {
        let state = self.events();
        if !state.debug_receiver() {
            return;
        }
        let current = &mut state.association;
        match event.kind {
            AUTH_REQUEST => {
                let request =
                    profile::parse_sae_request(event.payload, current.ssid(), &current.bssid);
                if matches!(request, SaeRequest::Invalid) {
                    #[cfg(target_os = "none")]
                    // SAFETY: One size_t word for the payload length.
                    unsafe {
                        log_words(
                            c"[pectin:wifi] SAE external auth payload rejected (bytes=%zu)\n",
                            &[event.payload.len() as u64],
                        );
                    }
                    return;
                }
                current.sae_started = matches!(request, SaeRequest::Start);
                let operation = if current.sae_started { 1 } else { 3 };
                state.authenticate(operation, &[]);
                #[cfg(target_os = "none")]
                if let Some(&flags) = event.payload.first_chunk() {
                    // SAFETY: One unsigned word from the accepted payload.
                    unsafe {
                        log_words(
                            c"[pectin:wifi] SAE external auth (flags=%u)\n",
                            &[u16::from_le_bytes(flags).into()],
                        );
                    }
                }
            }
            AUTH_FRAME if current.sae_started && current.bssid == *event.peer => {
                if let Some(frame) = profile::sae_event_body(event.payload) {
                    state.authenticate(2, frame);
                }
            }
            AUTH_TX_STATUS
                if event
                    .payload
                    .first_chunk()
                    .is_some_and(|&id| u32::from_le_bytes(id) == current.mgmt_id) =>
            {
                #[cfg(target_os = "none")]
                // SAFETY: One unsigned status word.
                unsafe {
                    log_words(
                        c"[pectin:wifi] SAE TX completion (status=%u)\n",
                        &[event.status.into()],
                    )
                }
            }
            _ => {}
        }
    }

    fn supplicant(&mut self, event: &FirmwareEvent<'_>) {
        let state = self.events();
        #[cfg(target_os = "none")]
        // SAFETY: Status, reason, 64-bit address and promoted boolean.
        unsafe {
            log_words(
                c"[pectin:wifi] firmware PSK_SUP status=%u reason=%u peer=%012llx fw_sup=%u\n",
                &[
                    event.status.into(),
                    event.reason.into(),
                    mac_number(event.peer),
                    state.association.fw_supplicant.into(),
                ],
            )
        }
        if !state.association.fw_supplicant {
            return;
        }
        if event.status == 6 && matches!(state.phase, ASSOCIATED | JOINING | CONNECTED) {
            state.phase = CONNECTED;
            #[cfg(target_os = "none")]
            // SAFETY: This static format consumes no additional words.
            unsafe {
                log_words(
                    c"[pectin:wifi] firmware supplicant keyed; station connected\n",
                    &[],
                )
            }
        } else if event.reason != 0 {
            state.association.reason = event.reason as u16;
            state.association.deauth = true;
            state.phase = FAILED;
        }
    }
}
