//! Station joins from cyw43455_link.cpp at e41c679f. All scan selection is
//! local to the radio worker and ends before association submission.
use super::{Active, Worker};
#[cfg(target_os = "none")]
use crate::apple_ffi::JoinPlan;
#[cfg(native_wifi_reference)]
use crate::link_host::reference::join as profile;
#[cfg(not(native_wifi_reference))]
use crate::station as profile;
use crate::station::ScanBss;
use crate::station::{StationBss, copy_field, write_field};
#[cfg(target_os = "none")]
use crate::station_ffi::ByteView;
use core::mem::MaybeUninit;
#[cfg(target_os = "none")]
use pectin_kernel_iokit::log_words;

mod sae;

const DEFAULT_WPA2_RSN: &[u8] = &[
    48, 20, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 4, 1, 0, 0, 15, 172, 2, 0, 0,
];

#[cfg(target_os = "none")]
type Target<'a> = &'a mut JoinPlan;
#[cfg(native_wifi_link)]
use crate::link_host::session::Target;

pub(crate) struct Join<'a> {
    pub(crate) ssid: &'a [u8],
    pub(crate) rsn: Option<&'a [u8]>,
    pub(crate) wanted: &'a [u8; 6],
    pub(crate) selected: *mut StationBss,
    pub(crate) sae: bool,
    pub(crate) open: bool,
    pub(crate) has_pmk: bool,
    pub(crate) target: Option<Target<'a>>,
}

pub(in crate::link_ffi) struct Selection<'a> {
    ssid: &'a [u8],
    wanted: &'a [u8; 6],
    selected: *mut StationBss,
    sae: bool,
    open: bool,
    target: Option<Target<'a>>,
    rank: Option<u32>,
}

#[cfg(native_wifi_link)]
impl<'a> Selection<'a> {
    pub(in crate::link_ffi) fn channels(&self) -> &'a [u16] {
        self.target.as_ref().map_or(&[], |target| target.channels())
    }
}

impl Selection<'_> {
    #[cfg(target_os = "none")]
    pub(in crate::link_ffi) fn channels(&self) -> &[u16] {
        self.target.as_ref().map_or(&[], |target| target.channels())
    }

    pub(in crate::link_ffi) fn found(&self) -> bool {
        self.rank.is_some()
    }

    pub(super) fn consider<'a>(&'a mut self, record: &mut ScanBss<'a>) {
        // SAFETY: The worker lends this constructed output for the entire
        // selection. Only this synchronous step writes it during each scan.
        let selected = unsafe { &mut *self.selected };
        #[cfg(target_os = "none")]
        if let Some(plan) = &mut self.target {
            // SAFETY: The WCL worker retains the request and the current
            // scan frame. Neither borrow survives this selection.
            let rank =
                unsafe { crate::apple_ffi::select_wcl_join(plan, record, self.rank, selected) };
            if rank != u32::MAX {
                self.rank = Some(rank);
            }
            return;
        }
        #[cfg(native_wifi_link)]
        if self
            .target
            .as_ref()
            .is_some_and(|target| target.preferred.is_some())
            && profile::hidden_ssid(record.ssid)
        {
            record.ssid = self.ssid;
        }
        #[cfg(native_wifi_reference)]
        let matches = profile::matches(record, self.ssid, self.wanted);
        #[cfg(not(native_wifi_reference))]
        let matches = profile::matches_personal_network(record, self.ssid, self.wanted, None);
        if !matches {
            return;
        }
        #[cfg(native_wifi_link)]
        let rank = self
            .target
            .as_ref()
            .map_or(0, |target| target.rank(record.bssid));
        #[cfg(target_os = "none")]
        let rank = 0;
        #[cfg(native_wifi_reference)]
        let accepted = profile::select(selected, record, rank, self.rank, self.open, self.sae);
        #[cfg(not(native_wifi_reference))]
        let accepted = selected.select_personal(record, rank, self.rank, self.open, self.sae);
        if !accepted {
            return;
        }
        #[cfg(native_wifi_link)]
        if let Some(target) = &mut self.target {
            target.report(record.ssid);
        }
        self.rank = Some(rank);
    }
}

impl Worker {
    /// # Safety
    /// Hold a live controller and initialized, independent selected BSS for
    /// the synchronous join. Keep the WCL request alive through the last
    /// scan, including any callbacks that run during firmware operations.
    pub(crate) unsafe fn join(&self, request: Join<'_>) -> bool {
        let mut active = Active::new(self);
        active.events().failure = 0;
        let result = active.join(request);
        active.events().failure = result.err().unwrap_or(0);
        result.is_ok()
    }
}

impl Active<'_> {
    fn join(&mut self, request: Join<'_>) -> Result<(), u32> {
        let Join {
            ssid,
            rsn,
            wanted,
            selected,
            sae,
            open,
            has_pmk,
            target,
        } = request;
        if ssid.is_empty() || ssid.len() > 32 {
            return Err(1);
        }
        let rsn = match rsn {
            _ if open => &[][..],
            Some([]) if !sae => DEFAULT_WPA2_RSN,
            Some(ie) if profile::rsn_personal(ie, sae) && ie.len() <= 257 => ie,
            _ => return Err(2),
        };
        if self.events().phase != 0 {
            self.disconnect();
        }
        let state = self.events();
        state.sae = !open && sae;
        state.association.open = open;
        state.association.fw_supplicant = !open && !sae && has_pmk;
        state.association.sae_started = false;
        state.sae_logs = 0;
        state.association.reason = 0;
        state.association.deauth = true;
        let selection = Selection {
            ssid,
            wanted,
            selected,
            sae: state.sae,
            open,
            target,
            rank: None,
        };
        let found = self.scan_for_join(selection);

        // SAFETY: The station owns this initialized result. Borrow it only
        // between commands so no event dispatch overlaps an output borrow.
        let bss = unsafe { &*selected };
        let chanspec = profile::station_join_chanspec(bss.chanspec, bss.channel);
        if !found || chanspec == 0 {
            #[cfg(target_os = "none")]
            {
                let label = if open {
                    c"Open"
                } else if sae {
                    c"WPA3-SAE"
                } else {
                    c"WPA2-PSK"
                };
                // SAFETY: Static label and one 64-bit MAC address.
                unsafe {
                    log_words(
                        c"[pectin:wifi] no matching BSS for %s (requested=%012llx)\n",
                        &[label.as_ptr() as u64, crate::station::mac_number(wanted)],
                    )
                }
            }
            return Err(if found { 4 } else { 3 });
        }
        if self.events().sae && (bss.channel == 0 || !self.enable_sae_events()) {
            return Err(9);
        }
        self.configure_join(rsn)?;
        // SAFETY: The synchronous setup commands and callbacks have returned.
        let bss = unsafe { &*selected };
        let mut storage = MaybeUninit::uninit();
        let command =
            profile::pack_station_join(&mut storage, ssid, &bss.bssid, bss.chanspec, bss.channel);
        let state = self.events();
        state.association.ssid_bytes = ssid.len() as u32;
        copy_field(&mut state.association.ssid, ssid);
        write_field(&mut state.association.bssid, &bss.bssid);
        state.association.generation = state.association.generation.wrapping_add(1);
        state.phase = 1;
        if !self.iovar(c"join", command) {
            self.events().phase = 5;
            return Err(8);
        }
        #[cfg(target_os = "none")]
        {
            let state = self.events();
            let label = if state.association.open {
                c"Open"
            } else if state.sae {
                c"WPA3"
            } else {
                c"WPA2"
            };
            // SAFETY: The selected record is live after the join command.
            // The static label and MAC precede the channel, two chanspecs,
            // a promoted signed signal value and the supplicant flag.
            unsafe {
                let bss = &*selected;
                log_words(
                    c"[pectin:wifi] %s association submitted (bssid=%012llx channel=%u scan_chanspec=%04x join_chanspec=%04x rssi=%d fw_sup=%u)\n",
                    &[label.as_ptr() as u64, crate::station::mac_number(&bss.bssid), bss.channel.into(),
                      bss.chanspec.into(), chanspec.into(), bss.rssi as i32 as u64, state.association.fw_supplicant.into()],
                )
            }
        }
        Ok(())
    }

    fn configure_join(&mut self, rsn: &[u8]) -> Result<(), u32> {
        // CYW43455 firmware 7.45.265 lacks sup_wpa and wsec_pmk. Keep
        // EAPOL delivery on the host through the key exchange.
        let state = self.events();
        state.rsn_len = 0;
        let open = state.association.open;
        let sae = state.sae;
        if !open {
            write_field(&mut state.rsn, rsn);
            state.rsn_len = rsn.len();
            if !self.iovar(c"wpaie", rsn) {
                return Err(6);
            }
        }
        let auth: u32 = if sae { 3 } else { 0 };
        let wsec: u32 = if open { 0 } else { 4 };
        let mfp: u32 = if sae { 2 } else { 0 };
        let wpa: u32 = if open {
            0
        } else if sae {
            0x40000
        } else {
            0x80
        };
        if !self.iovar(c"auth", &auth.to_le_bytes())
            || !self.iovar(c"wsec", &wsec.to_le_bytes())
            || !self.iovar(c"mfp", &mfp.to_le_bytes())
            || !self.iovar(c"wpa_auth", &wpa.to_le_bytes())
        {
            return Err(if open { 5 } else { 7 });
        }
        if sae {
            self.log_sae_configuration();
        }
        Ok(())
    }
}

// SAFETY: Native workers retain the borrowed SSID, RSN, peer, constructed
// BSS and optional WCL plan for this synchronous call.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_join(
    worker: Worker,
    ssid: ByteView,
    rsn: ByteView,
    wanted: &[u8; 6],
    selected: *mut StationBss,
    sae: bool,
    open: bool,
    has_pmk: bool,
    target: Option<&mut JoinPlan>,
) -> bool {
    // SAFETY: The station owns the active worker and the request views.
    // No worker operation retains these buffers after return.
    unsafe {
        worker.join(Join {
            ssid: ssid.as_slice().unwrap_or_default(),
            rsn: rsn.as_slice(),
            wanted,
            selected,
            sae,
            open,
            has_pmk,
            target,
        })
    }
}
