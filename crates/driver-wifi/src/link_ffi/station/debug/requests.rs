//! Serialized debug requests. Firmware events may run synchronously on
//! any command and update the associated peer and generation.
use super::super::{join::Join, keys};
use super::{
    Active, CONNECTED, FAILED, IDLE, JOIN_US, JOINING, OWNER_US, ROAMING, Runtime, layout::*, now,
};
use crate::link::Tx;
use crate::station::{eapol_frame, unicast_bssid, write_field};
use crate::wipe;
use core::mem::MaybeUninit;
use pectin_kernel_iokit::log_words;

const STALE: i32 = 70;

/// # Safety
/// A successful firmware reader must have initialized the first count bytes.
unsafe fn element(bytes: &[MaybeUninit<u8>], count: usize) -> &[u8] {
    let data = bytes.get(..count).unwrap_or_default();
    // SAFETY: The BSS and association readers publish each count only
    // after writing the corresponding prefix.
    unsafe { data.assume_init_ref() }
}

impl Runtime<'_> {
    fn generation(&self) -> u32 {
        // SAFETY: Only the active worker changes association state.
        unsafe { (*self.worker.events).association.generation }
    }

    pub(super) fn disconnect(&mut self) -> bool {
        self.inbox().disconnect();
        self.connection.owner_until = 0;
        let down = Active::new(&self.worker).disconnect();
        self.shared.publish(if down { IDLE } else { FAILED });
        self.drain(false);
        down
    }

    fn status(&mut self, request: &mut Request) {
        request.sae = self.inbox().sae.into();
        let state = self.shared.state();
        if state == CONNECTED && now() >= self.connection.next_rssi {
            // SAFETY: The worker owns the initialized link and inbox.
            self.connection.rssi = unsafe { self.worker.read_rssi() }.unwrap_or(0);
            self.connection.next_rssi = now().wrapping_add(1_000_000);
        }
        request.state = if self.phase() == 4 { ROAMING } else { state };
        request.association_generation = self.generation();
        request.link_rssi_dbm = if state == CONNECTED {
            self.connection.rssi
        } else {
            0
        };
        let owner = self.inbox().owner;
        if owner != 0 {
            request.chanspec = self.connection.bss.chanspec;
            request.bssid = self.connection.bss.bssid;
        }
        if owner == 0 || request.token != owner {
            request.data_bytes = 0;
            return;
        }
        let connection = &mut self.connection;
        connection.owner_until = now().wrapping_add(OWNER_US);
        let bss = &connection.bss;
        request.data_bytes = bss.rsn_bytes.into();
        request.wire_rsn_bytes = connection.rsn_bytes as u16;
        request.ap_rsnxe_bytes = bss.rsnxe_bytes;
        request.wire_rsnxe_bytes = connection.extension_bytes as u8;
        let mut output = request.data.as_mut_slice();
        // SAFETY: Every count starts at zero. The association readers and
        // BSS parser initialize complete prefixes before publishing lengths.
        let elements = unsafe {
            [
                bss.rsn.get(..bss.rsn_bytes as usize).unwrap_or_default(),
                element(&connection.rsn, connection.rsn_bytes as usize),
                element(&bss.rsnxe, bss.rsnxe_bytes as usize),
                element(&connection.extension, connection.extension_bytes as usize),
            ]
        };
        for item in elements {
            write_field(output, item);
            output = output.get_mut(item.len()..).unwrap_or_default();
        }
        request.sae_h2e = bss.sae_h2e.into();
        request.scan_rssi_dbm = bss.rssi;
        request.mac = self.inbox().mac;
    }

    fn connect(&mut self, request: &Request, data: &[u8], admin_up: bool) -> i32 {
        if !admin_up {
            return 50;
        }
        if self.inbox().owner != 0 {
            return 16;
        }
        let Some(ssid) = request.ssid.get(..request.ssid_bytes as usize) else {
            return 22;
        };
        if request.token == 0
            || ssid.is_empty()
            || data.len() > 257
            || request.sae > 1
            || (!unicast_bssid(&request.bssid) && request.bssid != [0; 6])
        {
            return 22;
        }
        self.inbox().begin(request);
        let connection = &mut self.connection;
        connection.rssi = 0;
        connection.next_rssi = 0;
        connection.rsn_bytes = 0;
        connection.extension_bytes = 0;
        // SAFETY: StationBss contains only integer fields, byte arrays,
        // a boolean and an optional uninitialized byte prefix.
        connection.bss = unsafe { core::mem::zeroed() };
        self.shared.publish(JOINING);
        let join = Join {
            ssid,
            rsn: Some(data),
            wanted: &request.bssid,
            selected: &raw mut connection.bss,
            sae: request.sae != 0,
            open: false,
            has_pmk: false,
            target: None,
        };
        // SAFETY: The request, output and event inbox are disjoint and
        // pinned until the last synchronous command returns.
        if !unsafe { self.worker.join(join) } {
            self.disconnect();
            self.shared.publish(FAILED);
            return 5;
        }
        connection.owner_until = now().wrapping_add(OWNER_US);
        connection.join_until = now().wrapping_add(JOIN_US);
        0
    }

    fn transmit(&mut self, data: &[u8], generation: u32) -> i32 {
        if !eapol_frame(data)
            || !data.starts_with(&self.connection.bss.bssid)
            || data.get(6..12) != Some(&self.inbox().mac[..])
        {
            return 22;
        }
        let end = now().wrapping_add(150_000);
        loop {
            match self.send(data) {
                Tx::Sent => {
                    self.inbox().sent(data);
                    return 0;
                }
                Tx::Failed => return 5,
                Tx::Blocked => {}
            }
            // SAFETY: The thread holds neither lock while waiting on credits.
            unsafe { crate::sdio_ffi::kpi_IOSleep(1) };
            if !self.service() {
                return 5;
            }
            if generation != self.generation() {
                return STALE;
            }
            if now() >= end {
                return 60;
            }
        }
    }

    fn install(&mut self, request: &mut Request) -> i32 {
        let pairwise = request.pairwise != 0;
        let last = if pairwise {
            0
        } else if self.inbox().sae {
            5
        } else {
            3
        };
        if request.pairwise > 1
            || request.has_rsc > 1
            || request.data_bytes != 16
            || request.key_index > last
        {
            return 22;
        }
        let Some(key) = request.data.first_chunk_mut::<16>() else {
            return 22;
        };
        let installed = Active::new(&self.worker).install_key(
            pairwise,
            request.key_index.into(),
            Some(key),
            (request.has_rsc != 0).then_some(&request.rsc),
        );
        wipe::bytes(key);
        if request.association_generation != self.generation() {
            return STALE;
        }
        let kind = if pairwise { c"pairwise" } else { c"group" };
        let result = if installed { c"accepted" } else { c"error" };
        // SAFETY: Both strings are static. The index is promoted to unsigned.
        unsafe {
            log_words(
                c"[pectin:wifi] CCMP %s key index=%u (result=%s)\n",
                &[
                    kind.as_ptr() as u64,
                    request.key_index.into(),
                    result.as_ptr() as u64,
                ],
            )
        }
        if installed { 0 } else { 5 }
    }

    pub(super) fn process(&mut self, request: &mut Request, up: bool) -> i32 {
        let data = request
            .data
            .get(..request.data_bytes as usize)
            .unwrap_or_default();
        match request.operation {
            STATUS => {
                self.status(request);
                return 0;
            }
            DISCONNECT => {
                let owner = self.inbox().owner;
                if owner == 0 {
                    return 0;
                }
                if request.token != 0 && request.token != owner {
                    return 1;
                }
                return if self.disconnect() { 0 } else { 5 };
            }
            CONNECT => return self.connect(request, data, up),
            _ => {}
        }
        let owner = self.inbox().owner;
        if owner == 0 || owner != request.token {
            return 1;
        }
        self.connection.owner_until = now().wrapping_add(OWNER_US);
        if request.operation >= RX_SAE {
            if !self.inbox().sae || self.phase() != 1 {
                return 57;
            }
            let ok = match request.operation {
                RX_SAE => {
                    self.inbox().dequeue(request, true);
                    return 0;
                }
                TX_SAE => keys::send_sae(&self.worker, data, &self.connection.bss),
                FINISH_SAE => {
                    if !matches!(data.len(), 0 | 16) {
                        return 22;
                    }
                    Active::new(&self.worker).finish_sae(data.first_chunk::<16>())
                }
                _ => return 22,
            };
            return if ok { 0 } else { 5 };
        }
        if self.phase() == 4 || request.association_generation != self.generation() {
            return STALE;
        }
        if !matches!(self.phase(), 2 | 3) {
            return 57;
        }
        match request.operation {
            RX_EAPOL => {
                self.inbox().dequeue(request, false);
                0
            }
            TX_EAPOL => self.transmit(data, request.association_generation),
            SET_CCMP => self.install(request),
            AUTHORIZE => {
                if !keys::authorize(Active::new(&self.worker).events()) {
                    return 22;
                }
                self.shared.publish(CONNECTED);
                0
            }
            _ => 22,
        }
    }
}
