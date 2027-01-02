//! Existing connection setup and teardown commands from cyw43455_link.cpp at 6384fd56.
use super::Active;
#[cfg(target_os = "none")]
use super::{Events, Worker};
#[cfg(native_wifi_reference)]
use crate::link_host::reference as profile;
#[cfg(not(native_wifi_reference))]
use crate::station as profile;
#[cfg(target_os = "none")]
use crate::{station::StationBss, station_ffi::ByteView};
use core::mem::MaybeUninit;

impl Active<'_> {
    fn install_key(
        &mut self,
        pairwise: bool,
        index: u32,
        key: Option<&[u8; 16]>,
        rsc: Option<&[u8; 6]>,
    ) -> bool {
        let events = self.events();
        let last = if pairwise {
            0
        } else if events.sae {
            5
        } else {
            3
        };
        if index > last {
            return false;
        }
        let mut storage = MaybeUninit::uninit();
        let peer = pairwise.then_some(&events.association.bssid);
        let command = profile::pack_ccmp_key(&mut storage, peer, index, key, rsc);
        let written = self.iovar(c"wsec_key", command);
        crate::wipe::bytes(command);
        if written {
            let current = &mut self.events().association;
            if pairwise {
                current.pairwise = key.is_some();
            } else if key.is_some() {
                current.groups |= 1 << index;
            } else {
                current.groups &= !(1 << index);
            }
        }
        written
    }

    pub(super) fn clear_keys(&mut self) -> bool {
        let mut cleared =
            !self.events().association.pairwise || self.install_key(true, 0, None, None);
        for index in 0..6 {
            if self.events().association.groups & (1 << index) != 0
                && !self.install_key(false, index, None, None)
            {
                cleared = false;
            }
        }
        cleared
    }

    fn finish_sae(&mut self, id: Option<&[u8; 16]>) -> bool {
        let current = &mut self.events().association;
        if !current.sae_started {
            return false;
        }
        current.sae_started = false;
        let mut storage = MaybeUninit::uninit();
        let command = profile::pack_sae_result(&mut storage, current.ssid(), &current.bssid, id);
        let accepted = self.iovar(c"auth_status", command);
        #[cfg(target_os = "none")]
        // SAFETY: Both booleans are promoted to unsigned stack words.
        unsafe {
            pectin_kernel_iokit::log_words(
                c"[pectin:wifi] SAE auth_status (success=%u accepted=%u)\n",
                &[id.is_some().into(), accepted.into()],
            )
        }
        accepted
    }

    pub(super) fn disconnect(&mut self) -> bool {
        let started = self.events().phase != 0;
        if self.events().association.sae_started {
            self.finish_sae(None);
        }
        self.events().phase = 0;
        let down = !started || self.set(52, None, &[]);
        let cleared = self.clear_keys();
        down && cleared
    }
}

// SAFETY: The single worker holds its initialized station through this
// operation. Optional inputs borrow the caller's key and sequence arrays.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_set_ccmp_key(
    worker: Worker,
    pairwise: bool,
    index: u32,
    key: Option<&[u8; 16]>,
    rsc: Option<&[u8; 6]>,
) -> bool {
    Active::new(&worker).install_key(pairwise, index, key, rsc)
}

// SAFETY: Called synchronously with the active station on its worker.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_clear_keys(worker: Worker) -> bool {
    Active::new(&worker).clear_keys()
}

// SAFETY: Only the worker can update the current station phase. The
// caller has completed all preceding synchronous key operations.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
extern "C" fn pectin_wifi_link_authorize(events: &mut Events) -> bool {
    let current = &events.association;
    if !matches!(events.phase, 1..=3)
        || !current.pairwise
        || current.groups & 0x0f == 0
        || (events.sae && current.groups & 0x30 == 0)
    {
        return false;
    }
    events.phase = 3;
    true
}

// SAFETY: The caller owns the controller and its active callback context
// through disassociation and the final clear command, including on failure.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_disconnect(worker: Worker) -> bool {
    Active::new(&worker).disconnect()
}

// SAFETY: The diagnostic worker lends its initialized station, current BSS
// and frame through command submission. No frame view escapes.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_send_sae(
    worker: Worker,
    frame: ByteView,
    bss: &StationBss,
) -> bool {
    let mut active = Active::new(&worker);
    let events = active.events();
    if !events.association.sae_started || events.phase != 1 || !(6..=512).contains(&frame.count) {
        return false;
    }
    // SAFETY: The caller owns the checked frame prefix until submission.
    let Some(body) = (unsafe { frame.as_slice() }) else {
        return false;
    };
    let Some(header) = body.first_chunk::<6>() else {
        return false;
    };
    if header[..2] != [3, 0] {
        return false;
    }
    let mut storage = [MaybeUninit::uninit(); 544];
    let Some(command) = storage.get_mut(..32 + body.len()) else {
        return false;
    };
    let id = events.association.mgmt_id.wrapping_add(1);
    events.association.mgmt_id = id;
    profile::pack_sae_tx(command, body, &bss.bssid, bss.channel, id);
    // SAFETY: Exactly the 32-byte header and body were filled above.
    let accepted = active.iovar(c"mgmt_frame", unsafe { command.assume_init_ref() });
    // SAFETY: Two 16-bit fields and one boolean are promoted to unsigned.
    unsafe {
        pectin_kernel_iokit::log_words(
            c"[pectin:wifi] SAE TX (transaction=%u status=%u submitted=%u)\n",
            &[
                u16::from_le_bytes([header[2], header[3]]).into(),
                u16::from_le_bytes([header[4], header[5]]).into(),
                accepted.into(),
            ],
        )
    }
    accepted
}

// SAFETY: The worker owns the station and lends an optional complete ID.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_finish_sae(worker: Worker, id: Option<&[u8; 16]>) -> bool {
    Active::new(&worker).finish_sae(id)
}
