//! Hosted station lifetime and direct worker calls.
#![allow(
    unsafe_code,
    reason = "C++ session ownership and borrowed worker state"
)]

use super::{BSSID, CHANNEL_100, SSID, radio};
use crate::link_ffi::Events;
use crate::station::StationBss;
#[cfg(native_wifi_cpp)]
use crate::station_ffi::ByteView;
use core::cell::Cell;
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr::null_mut;
use std::boxed::Box;
use std::vec::Vec;

type Ptr = *mut c_void;
#[repr(C)]
struct Handles {
    owner: Ptr,
    selected: *mut StationBss,
    worker: crate::link_ffi::Worker,
}

pub(crate) struct Target<'a> {
    channels: &'a [u16],
    pub(crate) preferred: Option<bool>,
    reported: Option<&'a mut Vec<u8>>,
}

impl Target<'_> {
    pub(crate) fn channels(&self) -> &[u16] {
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

const _: () = {
    assert!(size_of::<Handles>() == 32 && align_of::<Handles>() == 8);
    assert!(offset_of!(Handles, owner) == 0 && offset_of!(Handles, selected) == 8);
    assert!(offset_of!(Handles, worker) == 16);
};

// SAFETY: tests/wifi/test_wifi_link.cpp checks the session handle layout.
unsafe extern "C" {
    fn pectin_link_open() -> Handles;
    fn pectin_link_close(session: Ptr);
    #[cfg(native_wifi_cpp)]
    static pectin_link_eapol: unsafe extern "C" fn(ByteView) -> bool;
    #[cfg(native_wifi_cpp)]
    static pectin_link_priority: unsafe extern "C" fn(u8, u8) -> bool;
    #[cfg(native_wifi_cpp)]
    static pectin_link_data: unsafe extern "C" fn(*mut u8, u16, u8, u8);
}

#[cfg(native_wifi_cpp)]
pub(crate) fn eapol_frame(packet: &[u8]) -> bool {
    // SAFETY: The reference examines only the borrowed Ethernet packet.
    unsafe { pectin_link_eapol(packet.into()) }
}

#[cfg(native_wifi_cpp)]
pub(crate) fn flow_stopped(flow: u8, category: u8) -> bool {
    assert!(category < 4);
    // SAFETY: C++ checks the codes and the category indexes the four-entry table.
    unsafe { pectin_link_priority(flow, category) }
}

#[cfg(native_wifi_cpp)]
pub(crate) fn pack_station_data(frame: &mut [u8; 16], size: u16, sequence: u8, category: u8) {
    assert!(category < 4);
    // SAFETY: The reference writes one complete SDPCM/BDC header and
    // the access category indexes the four-entry priority table.
    unsafe { pectin_link_data(frame.as_mut_ptr(), size, sequence, category) }
}

pub(super) fn header(size: u16) -> [u8; 12] {
    #[cfg(native_wifi_cpp)]
    use super::frames::pack_header;
    #[cfg(not(native_wifi_cpp))]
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

pub(super) struct Traffic {
    transport: *mut crate::link_ffi::Transport,
    events: *mut Events,
    pub queued: Cell<u32>,
    pub sent: Cell<u32>,
    pub received: Cell<u32>,
    pub last_sent_us: Cell<u64>,
}

/// # Safety
/// The session keeps any non-null traffic record alive through delivery.
pub(crate) unsafe fn receive(context: Ptr) {
    if context.is_null() {
        return;
    }
    // SAFETY: The session retains a stable traffic record until native
    // destruction. Only the single radio worker invokes these callbacks.
    let traffic = unsafe { &*context.cast::<Traffic>() };
    traffic.received.set(traffic.received.get() + 1);
}

/// # Safety
/// A non-null context must refer to this station's live traffic record.
pub(crate) unsafe fn send_queued(context: Ptr) -> u8 {
    if context.is_null() {
        return 0;
    }
    // SAFETY: prepare installed this session's live traffic record.
    let traffic = unsafe { &*context.cast::<Traffic>() };
    let frame = [0; 1000];
    while traffic.queued.get() != 0 {
        // SAFETY: ControlLink services this callback in its scan loop and
        // copies the packet synchronously. The native object is still live.
        let result = unsafe {
            let station = (*traffic.events).phase;
            (*traffic.transport).send(station, &frame, BEST_EFFORT) as u8
        };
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
    handles: Handles,
    irq: radio::Interrupt,
    pub traffic: Box<Traffic>,
}

impl Link {
    pub fn allocate() -> Self {
        // SAFETY: C++ creates all objects in their required lifetime order.
        // ready allocates the buffers. The simulation has no ready mailbox.
        let handles = unsafe { pectin_link_open() };
        radio::renew();
        // SAFETY: The new link owns its bus and host through destruction.
        unsafe { (*handles.worker.transport).ready(0) };
        let traffic = Box::new(Traffic {
            events: handles.worker.events,
            transport: handles.worker.transport,
            queued: Cell::new(0),
            sent: Cell::new(0),
            received: Cell::new(0),
            last_sent_us: Cell::new(0),
        });
        Self {
            handles,
            traffic,
            irq: radio::Interrupt::default(),
        }
    }

    fn join(&self, target: Option<Target<'_>>) -> bool {
        let open = target.is_none();
        // SAFETY: The session owns a live controller and independent
        // selected BSS through the synchronous scan and join.
        unsafe {
            self.handles.worker.join(crate::link_ffi::Join {
                ssid: &SSID,
                rsn: Some(&[]),
                wanted: &[0; 6],
                selected: self.handles.selected,
                sae: false,
                open,
                has_pmk: !open,
                target,
            })
        }
    }

    pub fn candidates(&self, channels: &[u16]) -> bool {
        let joined = self.join(Some(Target {
            channels,
            preferred: None,
            reported: None,
        }));
        // SAFETY: The selected BSSID is initialized for this session.
        assert!(!joined || unsafe { (*self.handles.selected).bssid } == BSSID);
        joined
    }

    pub fn hidden(&self, preferred: Option<bool>) -> bool {
        let mut reported = Vec::new();
        let joined = self.join(Some(Target {
            channels: &[CHANNEL_100],
            preferred,
            reported: Some(&mut reported),
        }));
        assert!(!joined || reported == SSID);
        joined
    }

    pub fn connect(&self, queued: u32) {
        self.traffic.queued.set(queued);
        // SAFETY: The callbacks use only this session's pinned heap record.
        // It outlives the C++ destructor. The empty receiver needs no context.
        unsafe {
            if queued != 0 {
                let context = core::ptr::from_ref(self.traffic.as_ref()).cast_mut().cast();
                assert!(self.handles.worker.prepare(context));
            } else {
                assert!(self.handles.worker.prepare(null_mut()));
            }
        }
        assert!(self.join(None));
        // SAFETY: Same live link, queried synchronously after service.
        assert!(self.service() && unsafe { (*self.handles.worker.events).phase } == 3);
    }

    pub fn service(&self) -> bool {
        // SAFETY: The native session retains the link for this call.
        unsafe { self.handles.worker.service() }
    }

    pub fn start(&self) -> bool {
        self.irq.start()
    }

    pub fn scan(&self) -> bool {
        // SAFETY: The session owns its interrupt state and its live worker
        // through the synchronous passive scan.
        unsafe { self.handles.worker.passive_scan(&self.irq) }
    }

    pub fn read_noise(&self) -> bool {
        // SAFETY: The native session owns the link and the output is local.
        unsafe { self.handles.worker.read_noise() }.is_some()
    }

    pub fn read_rssi(&self) {
        // SAFETY: The native session owns the link and the output is local.
        let _ = unsafe { self.handles.worker.read_rssi() };
    }

    pub fn send(&self, packet: &[u8], category: u8) -> u8 {
        // SAFETY: The link copies the whole borrowed packet before return.
        unsafe {
            let station = (*self.handles.worker.events).phase;
            (*self.handles.worker.transport).send(station, packet, category) as u8
        }
    }

    pub fn blocked(&self, category: u8) -> bool {
        // SAFETY: The live link reads only its current flow-control state.
        unsafe { (*self.handles.worker.transport).blocked(category) }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // SAFETY: This unique owner closes the session before the callback
        // record is released. All native transmissions have returned.
        unsafe { pectin_link_close(self.handles.owner) };
    }
}
