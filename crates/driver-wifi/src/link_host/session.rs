//! Radio worker lifetime and traffic model from tests/wifi/test_wifi_link.cpp
//! at 88951d6f. The session owns its selected BSS and all station records.
#![allow(
    unsafe_code,
    reason = "the station worker borrows records through raw pointers"
)]

use super::{BSSID, CHANNEL_100, SSID, radio};
use crate::link_ffi::{Events, Join, Transport, Worker};
use crate::station::StationBss;
use core::cell::Cell;
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr::null_mut;
use std::rc::Rc;
use std::vec::Vec;

pub(crate) struct Target<'a> {
    channels: &'a [u16],
    pub(crate) preferred: Option<bool>,
    reported: Option<&'a mut Vec<u8>>,
}

impl<'a> Target<'a> {
    pub(crate) fn channels(&self) -> &'a [u16] {
        self.channels
    }

    pub(crate) fn rank(&self, bssid: &[u8; 6]) -> u32 {
        match self.preferred {
            None => 0,
            Some(true) if *bssid == BSSID => 0,
            _ => u32::MAX,
        }
    }

    pub(crate) fn report(&mut self, name: &[u8]) {
        if let Some(reported) = &mut self.reported {
            reported.clear();
            reported.extend_from_slice(name);
        }
    }
}

pub(super) fn header(size: u16) -> [u8; 12] {
    #[cfg(native_wifi_reference)]
    use super::reference::frames::pack_header;
    #[cfg(not(native_wifi_reference))]
    use crate::control::pack_header;
    let mut header = [0; 12];
    pack_header(&mut header, size, 0);
    header
}

pub(super) const SENT: u8 = 0;
pub(super) const BLOCKED: u8 = 1;
pub(super) const BEST_EFFORT: u8 = 0;
pub(super) const BACKGROUND: u8 = 1;
pub(super) const VIDEO: u8 = 2;
pub(super) const VOICE: u8 = 3;

#[derive(Default)]
pub(super) struct Traffic {
    pub queued: Cell<u32>,
    pub sent: Cell<u32>,
    pub received: Cell<u32>,
    pub last_sent_us: Cell<u64>,
}

/// # Safety
/// The session keeps any non-null traffic record alive through delivery.
pub(crate) unsafe fn receive(context: *mut c_void) {
    if context.is_null() {
        return;
    }
    // SAFETY: The session retains a stable traffic record through the
    // last call. Only the single radio worker invokes these callbacks.
    let traffic = unsafe { &*context.cast::<Traffic>() };
    traffic.received.set(traffic.received.get() + 1);
}

/// # Safety
/// A non-null context must refer to this station's live traffic record.
pub(crate) unsafe fn send_queued(context: *mut c_void, transport: &mut Transport, phase: u8) -> u8 {
    if context.is_null() {
        return 0;
    }
    // SAFETY: prepare installed this session's live traffic record.
    let traffic = unsafe { &*context.cast::<Traffic>() };
    let frame = [0; 1000];
    while traffic.queued.get() != 0 {
        let result = transport.send(phase, &frame, BEST_EFFORT) as u8;
        if result == BLOCKED {
            return 2; // Retry
        }
        assert_eq!(result, SENT);
        traffic.queued.set(traffic.queued.get() - 1);
        traffic.sent.set(traffic.sent.get() + 1);
        traffic.last_sent_us.set(radio::now());
    }
    0 // Idle
}

pub(super) struct Link {
    transport: Transport,
    events: Events,
    selected: StationBss,
    irq: radio::Interrupt,
    pub traffic: Rc<Traffic>,
}

impl Link {
    pub fn allocate() -> Self {
        radio::renew();
        Self {
            transport: Transport::hosted(),
            events: Events::new(),
            selected: StationBss {
                bssid: [0; 6],
                chanspec: 0,
                rssi: -128,
                rsn_bytes: 0,
                channel: 0,
                sae_h2e: false,
                rsnxe_bytes: 0,
                rsnxe: [MaybeUninit::uninit(); 17],
                rsn: [0; 257],
            },
            irq: radio::Interrupt::default(),
            traffic: Rc::default(),
        }
    }

    // Borrow both records only for one synchronous operation. No worker
    // pointer is retained if the owner moves between calls.
    fn worker(&mut self) -> Worker {
        Worker {
            transport: &raw mut self.transport,
            events: &raw mut self.events,
        }
    }

    fn join(&mut self, target: Option<Target<'_>>) -> bool {
        let open = target.is_none();
        // SAFETY: The session owns a live controller and independent
        // selected BSS through the synchronous scan and join.
        unsafe {
            self.worker().join(Join {
                ssid: &SSID,
                rsn: Some(&[]),
                wanted: &[0; 6],
                selected: &raw mut self.selected,
                sae: false,
                open,
                has_pmk: !open,
                target,
            })
        }
    }

    pub fn candidates(&mut self, channels: &[u16]) -> bool {
        let joined = self.join(Some(Target {
            channels,
            preferred: None,
            reported: None,
        }));
        assert!(!joined || self.selected.bssid == BSSID);
        joined
    }

    pub fn hidden(&mut self, preferred: Option<bool>) -> bool {
        let mut reported = Vec::new();
        let joined = self.join(Some(Target {
            channels: &[CHANNEL_100],
            preferred,
            reported: Some(&mut reported),
        }));
        assert!(!joined || reported == SSID);
        joined
    }

    pub fn connect(&mut self, queued: u32) {
        self.traffic.queued.set(queued);
        // SAFETY: The Rc keeps the traffic allocation stable through the
        // last synchronous operation. An empty receiver needs no context.
        unsafe {
            if queued != 0 {
                let context = Rc::as_ptr(&self.traffic).cast_mut().cast();
                assert!(self.worker().prepare(context));
            } else {
                assert!(self.worker().prepare(null_mut()));
            }
        }
        assert!(self.join(None));
        assert!(self.service() && self.events.phase == 3);
    }

    pub fn service(&mut self) -> bool {
        // SAFETY: The session retains the link for this call.
        unsafe { self.worker().service() }
    }

    pub fn start(&self) -> bool {
        self.irq.start()
    }

    pub fn scan(&mut self) -> bool {
        // SAFETY: The session owns its interrupt state and its live worker
        // through the synchronous passive scan.
        unsafe { self.worker().passive_scan(&self.irq) }
    }

    pub fn read_noise(&mut self) -> bool {
        // SAFETY: The session owns the link and the output is local.
        unsafe { self.worker().read_noise() }.is_some()
    }

    pub fn read_rssi(&mut self) {
        // SAFETY: The session owns the link and the output is local.
        let _ = unsafe { self.worker().read_rssi() };
    }

    pub fn send(&mut self, packet: &[u8], category: u8) -> u8 {
        self.transport.send(self.events.phase, packet, category) as u8
    }

    pub fn blocked(&self, category: u8) -> bool {
        self.transport.blocked(category)
    }
}
