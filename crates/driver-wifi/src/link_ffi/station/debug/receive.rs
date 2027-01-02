//! Worker-only event delivery. A receive callback never dispatches
//! another SDIO command. Peer verification runs on the following pass.
use super::{abi::*, layout::Request};
use crate::station::{copy_field, dhcp_frame, eapol_frame, mac_number, write_field};
use core::ffi::CStr;
use core::ptr::null_mut;
use pectin_kernel_iokit::log_words;

struct Frame<const N: usize> {
    event: u8,
    len: u32,
    data: [u8; N],
}
struct Ring<const N: usize> {
    slots: [Frame<N>; 8],
    head: usize,
    queued: usize,
}

impl<const N: usize> Ring<N> {
    fn clear(&mut self) {
        self.head = 0;
        self.queued = 0;
    }
    fn push(&mut self, event: u8, data: &[u8]) -> bool {
        if self.queued >= 8 || data.len() > N {
            return false;
        }
        let frame = &mut self.slots[self.head.wrapping_add(self.queued) % 8];
        frame.event = event;
        frame.len = data.len() as u32;
        write_field(&mut frame.data, data);
        self.queued += 1;
        true
    }
    fn pop(&mut self, request: &mut Request, auth: bool) -> bool {
        request.data_bytes = 0;
        if auth {
            request.auth_event = 0;
        }
        if self.queued == 0 {
            return false;
        }
        let frame = &self.slots[self.head % 8];
        if auth {
            request.auth_event = frame.event;
        }
        request.data_bytes = frame.len;
        write_field(
            &mut request.data,
            frame.data.get(..frame.len as usize).unwrap_or_default(),
        );
        self.head = (self.head + 1) % 8;
        self.queued -= 1;
        true
    }
}

pub(in crate::link_ffi::station) struct Inbox {
    pub interface: Object,
    pub mac: [u8; 6],
    pub owner: u32,
    pub sae: bool,
    pub peer_check: bool,
    eapol: Ring<1514>,
    auth: Ring<512>,
    rx: u32,
    dropped: u32,
    taken: u32,
    tx: u32,
    dhcp_rx: u32,
    pub dhcp_tx: u32,
}

fn key_info(data: &[u8]) -> u16 {
    if let Some(header) = data.first_chunk::<21>()
        && header[15] == 3
    {
        u16::from_be_bytes([header[19], header[20]])
    } else {
        0
    }
}

fn log_eapol(lane: &CStr, data: &[u8], count: u32) {
    if count > 12 {
        return;
    }
    let Some(header) = data.first_chunk::<16>() else {
        return;
    };
    // SAFETY: The lane string stays live through this synchronous log.
    // The remaining arguments are four promoted words and a size_t.
    unsafe {
        log_words(
            c"[pectin:wifi] EAPOL %s #%u (v=%u type=%u key_info=%04x bytes=%zu)\n",
            &[
                lane.as_ptr() as u64,
                count.into(),
                header[14].into(),
                header[15].into(),
                key_info(data).into(),
                data.len() as u64,
            ],
        )
    }
}

impl Inbox {
    pub(super) fn begin(&mut self, request: &Request) {
        self.owner = request.token;
        self.sae = request.sae != 0;
        self.rx = 0;
        self.dropped = 0;
        self.taken = 0;
        self.tx = 0;
        self.dhcp_rx = 0;
        self.dhcp_tx = 0;
    }

    pub(super) fn disconnect(&mut self) {
        if self.owner != 0 {
            // SAFETY: Six promoted traffic counters.
            unsafe {
                log_words(c"[pectin:wifi] station traffic (eapol_rx=%u delivered=%u drop=%u tx=%u dhcp_rx=%u tx=%u)\n",
                &[self.rx.into(),self.taken.into(),self.dropped.into(),self.tx.into(),self.dhcp_rx.into(),self.dhcp_tx.into()])
            }
        }
        self.owner = 0;
        self.roam();
        self.auth.clear();
    }

    pub(super) fn dequeue(&mut self, request: &mut Request, auth: bool) {
        if auth {
            self.auth.pop(request, true);
        } else if self.eapol.pop(request, false) {
            self.taken = self.taken.wrapping_add(1);
        }
    }

    pub(super) fn sent(&mut self, data: &[u8]) {
        self.tx = self.tx.wrapping_add(1);
        log_eapol(c"TX", data, self.tx);
    }

    pub(in crate::link_ffi::station) fn roam(&mut self) {
        self.eapol.clear();
        self.peer_check = false;
    }

    pub(in crate::link_ffi::station) fn authenticate(&mut self, event: u8, data: &[u8]) {
        if self.owner != 0 && self.sae && data.len() <= 512 && !self.auth.push(event, data) {
            // SAFETY: Literal message.
            unsafe { log_words(c"[pectin:wifi] SAE RX queue full\n", &[]) }
        }
    }

    pub(in crate::link_ffi::station) fn input(&mut self, packet: &[u8], expected: &[u8; 6]) {
        let Some(header) = packet.first_chunk::<14>() else {
            return;
        };
        if eapol_frame(packet) {
            let receiver = header[..6] == self.mac;
            let source = [
                header[6], header[7], header[8], header[9], header[10], header[11],
            ];
            let peer = source == *expected;
            if self.owner != 0 && receiver && peer && self.eapol.push(0, packet) {
                self.rx = self.rx.wrapping_add(1);
                log_eapol(c"RX", packet, self.rx);
            } else {
                self.dropped = self.dropped.wrapping_add(1);
                if self.dropped <= 4 {
                    // SAFETY: Three booleans, the queue depth, two 48-bit
                    // addresses and one promoted 16-bit word in format order.
                    unsafe {
                        log_words(c"[pectin:wifi] EAPOL RX dropped (owner=%u receiver=%u peer=%u queued=%u src=%012llx expected=%012llx key_info=%04x)\n",
                        &[(self.owner!=0).into(),receiver.into(),peer.into(),self.eapol.queued as u64,mac_number(&source),mac_number(expected),key_info(packet).into()])
                    }
                    if self.owner != 0 && receiver && !peer {
                        self.peer_check = true;
                    }
                }
            }
            return;
        }
        let mut mbuf = null_mut();
        let mut chunks = 1;
        // SAFETY: The attached interface owns the input queue. Request
        // one contiguous packet, releasing it on any setup error. Input
        // takes ownership even when the stack returns an error.
        unsafe {
            if kpi_ifnet_flags(self.interface) & 1 == 0
                || kpi_mbuf_allocpacket(1, packet.len(), &mut chunks, &mut mbuf) != 0
                || mbuf.is_null()
            {
                return;
            }
            let frame = kpi_mbuf_data(mbuf);
            if frame.is_null() {
                kpi_mbuf_freem(mbuf);
                return;
            }
            copy_field(
                core::slice::from_raw_parts_mut(frame.cast(), packet.len()),
                packet,
            );
            kpi_mbuf_pkthdr_setheader(mbuf, frame);
            if kpi_mbuf_setdata(mbuf, frame.byte_add(14), packet.len() - 14) != 0
                || kpi_mbuf_pkthdr_setrcvif(mbuf, self.interface) != 0
            {
                kpi_mbuf_freem(mbuf);
                return;
            }
            kpi_mbuf_pkthdr_setlen(mbuf, packet.len() - 14);
            let stats = Statistics {
                packets_in: 1,
                bytes_in: packet.len() as u32,
                other: [0; 6],
            };
            let dhcp = dhcp_frame(packet);
            let error = kpi_ifnet_input_extended(self.interface, mbuf, mbuf, &stats);
            if dhcp {
                self.dhcp_rx = self.dhcp_rx.wrapping_add(1);
                if self.dhcp_rx <= 8 {
                    log_words(
                        c"[pectin:wifi] DHCP RX #%u (bytes=%zu ifnet=%d)\n",
                        &[self.dhcp_rx.into(), packet.len() as u64, error as u64],
                    );
                }
            }
        }
    }
}
