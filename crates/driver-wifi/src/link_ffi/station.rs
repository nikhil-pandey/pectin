//! Radio worker callbacks and station setup from cyw43455_link.cpp at 1924529e.

use super::{Active, Worker};
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};

#[cfg(target_os = "none")]
mod association;
#[cfg(all(target_os = "none", feature = "debug-station"))]
pub(super) mod debug;
#[cfg(target_os = "none")]
pub(super) mod endpoint;
mod events;
pub(super) mod join;
mod keys;
mod metrics;
#[cfg(target_os = "none")]
mod settings;

type Context = *mut c_void;
#[cfg(target_os = "none")]
type Service = crate::skywalk_ffi::Service;
#[cfg(native_wifi_link)]
type Service = c_void;

#[repr(C)]
pub(super) struct Scan {
    pub(super) id: u16,
    pub(super) pending: bool,
    pub(super) status: u32,
    pub(super) reports: u32,
    pub(super) invalid: u32,
    pub(super) strongest_rssi: i16,
    pub(super) strongest_chanspec: u16,
}

#[repr(C)]
struct Association {
    bssid: [u8; 6],
    roam_peer: [u8; 6],
    generation: u32,
    sae_started: bool,
    open: bool,
    fw_supplicant: bool,
    deauth: bool,
    reason: u16,
    ssid: [MaybeUninit<u8>; 32],
    pairwise: bool,
    groups: u8,
    ssid_bytes: u32,
    mgmt_id: u32,
}

#[repr(C)]
pub(crate) struct Events {
    pub(crate) service: *const Service,
    pub(super) context: Context,
    pub(crate) phase: u8,
    sae: bool,
    sae_logs: u32,
    pub(super) scan: Scan,
    association: Association,
    rsn: [u8; 257],
    rsn_len: usize,
    failure: u32,
    #[cfg(native_wifi_link)]
    input: bool,
}

const _: () = {
    assert!(size_of::<Events>() == 384 && align_of::<Events>() == 8);
    assert!(offset_of!(Events, rsn) == 108 && offset_of!(Events, rsn_len) == 368);
    assert!(offset_of!(Events, failure) == 376);
    assert!(offset_of!(Events, service) == 0);
    assert!(offset_of!(Events, context) == 8 && offset_of!(Events, phase) == 16);
    assert!(offset_of!(Events, sae) == 17 && offset_of!(Events, sae_logs) == 20);
    assert!(offset_of!(Events, scan) == 24 && offset_of!(Events, association) == 44);
    assert!(size_of::<Association>() == 64 && align_of::<Association>() == 4);
    assert!(offset_of!(Association, bssid) == 0 && offset_of!(Association, roam_peer) == 6);
    assert!(
        offset_of!(Association, generation) == 12 && offset_of!(Association, sae_started) == 16
    );
    assert!(offset_of!(Association, open) == 17 && offset_of!(Association, fw_supplicant) == 18);
    assert!(offset_of!(Association, deauth) == 19 && offset_of!(Association, reason) == 20);
    assert!(offset_of!(Association, ssid) == 22 && offset_of!(Association, ssid_bytes) == 56);
    assert!(offset_of!(Association, mgmt_id) == 60);
    assert!(offset_of!(Association, pairwise) == 54 && offset_of!(Association, groups) == 55);
    assert!(size_of::<Scan>() == 20 && align_of::<Scan>() == 4);
    assert!(offset_of!(Scan, id) == 0 && offset_of!(Scan, pending) == 2);
    assert!(offset_of!(Scan, status) == 4 && offset_of!(Scan, reports) == 8);
    assert!(offset_of!(Scan, invalid) == 12 && offset_of!(Scan, strongest_rssi) == 16);
    assert!(offset_of!(Scan, strongest_chanspec) == 18);
};

impl Events {
    #[inline(always)]
    pub(crate) fn new() -> Self {
        use core::ptr::null_mut;
        Self {
            #[cfg(native_wifi_link)]
            input: false,
            service: core::ptr::null(),
            context: null_mut(),
            phase: 0,
            sae: false,
            sae_logs: 0,
            scan: Scan {
                id: 0x1233,
                pending: false,
                status: 0,
                reports: 0,
                invalid: 0,
                strongest_rssi: -128,
                strongest_chanspec: 0,
            },
            association: Association {
                bssid: [0; 6],
                roam_peer: [0; 6],
                generation: 0,
                sae_started: false,
                open: false,
                fw_supplicant: false,
                deauth: true,
                reason: 0,
                ssid: [MaybeUninit::uninit(); 32],
                pairwise: false,
                groups: 0,
                ssid_bytes: 0,
                mgmt_id: 0,
            },
            rsn: [0; 257],
            rsn_len: 0,
            failure: 0,
        }
    }

    fn debug_receiver(&self) -> bool {
        #[cfg(all(target_os = "none", feature = "debug-station"))]
        {
            !self.context.is_null()
        }
        #[cfg(not(all(target_os = "none", feature = "debug-station")))]
        {
            false
        }
    }

    #[cfg(all(target_os = "none", not(feature = "debug-station")))]
    fn session(&self) -> Option<&endpoint::Session> {
        // SAFETY: Only successful native startup attaches this session.
        // The worker releases its controller before disposing the owner.
        unsafe { self.context.cast::<endpoint::Session>().as_ref() }
    }

    pub(super) fn receiving(&self) -> bool {
        #[cfg(target_os = "none")]
        {
            !self.context.is_null()
        }
        #[cfg(native_wifi_link)]
        {
            self.input
        }
    }
}

impl Active<'_> {
    fn configure(&mut self) -> bool {
        let mut events = [0; 16];
        if !self.set(2, None, &[0; 4]) || !self.get(c"event_msgs", &mut events) {
            return false;
        }
        for (byte, mask) in events.iter_mut().zip(events::STATION_MASK.to_le_bytes()) {
            *byte |= mask;
        }
        if !self.iovar(c"event_msgs", &events)
            || !self.set(20, None, &1u32.to_le_bytes())
            || !self.iovar(c"mpc", &[0; 4])
            || !self.iovar(c"roam_off", &1u32.to_le_bytes())
        {
            return false;
        }
        let _ = self.set(86, None, &[0; 4]);
        let _ = self.iovar(c"allmulti", &1u32.to_le_bytes());
        // Without beacons for eight seconds the firmware disassociates.
        // confirms_peer relies on this timeout when the setting is accepted.
        if !self.iovar(c"bcn_timeout", &8u32.to_le_bytes()) {
            #[cfg(target_os = "none")]
            // SAFETY: The static log string consumes no additional words.
            unsafe {
                pectin_kernel_iokit::log_words(
                    c"[pectin:wifi] firmware keeps its own beacon timeout\n",
                    &[],
                )
            }
        }
        true
    }
}

#[cfg(native_wifi_link)]
impl Worker {
    /// # Safety
    /// The hosted fixture keeps the traffic context alive through shutdown.
    pub(crate) unsafe fn prepare(&self, context: Context) -> bool {
        let mut active = Active::new(self);
        if !active.configure() {
            return false;
        }
        let events = active.events();
        events.input = true;
        events.context = context;
        true
    }
}

impl Active<'_> {
    // Finish dispatch before the reply can start a nested firmware read
    // into the same RX buffer. The pending slot owns all bytes it needs.
    pub(super) fn dispatch(&mut self, body: &[u8], channel: u8) -> bool {
        #[cfg(native_wifi_reference)]
        use crate::link_host::reference::{frames::eapol_frame, scan::parse_bdc};
        #[cfg(not(native_wifi_reference))]
        use crate::station::{eapol_frame, parse_bdc};
        if channel == 1 {
            self.receive_event(body);
            return false;
        }
        let events = self.events();
        if !events.receiving() {
            return false;
        }
        if channel != 2 || matches!(events.phase, 0 | 5) {
            return false;
        }
        let frame = parse_bdc(body);
        let Some(data) = frame
            .as_ref()
            .filter(|data| data.interface == 0 && data.ethernet.len() <= 1514)
        else {
            #[cfg(target_os = "none")]
            // SAFETY: The format consumes a size_t and an unsigned index.
            unsafe {
                pectin_kernel_iokit::log_words(
                    c"[pectin:wifi] invalid or non-primary BDC data (bytes=%zu ifidx=%u)\n",
                    &[
                        body.len() as u64,
                        frame.map_or(0, |data| data.interface.into()),
                    ],
                )
            }
            return false;
        };
        let eapol = eapol_frame(data.ethernet);
        if events.phase != 3 && !eapol {
            return false;
        }
        #[cfg(all(target_os = "none", not(feature = "debug-station")))]
        return events
            .session()
            .is_some_and(|session| session.receive(events.phase, data.ethernet, eapol));

        #[cfg(all(target_os = "none", feature = "debug-station"))]
        {
            let expected = if events.phase == 4 {
                &events.association.roam_peer
            } else {
                &events.association.bssid
            };
            // SAFETY: The active diagnostic receiver owns this live inbox.
            unsafe { debug::inbox(&mut events.context).input(data.ethernet, expected) };
            false
        }
        #[cfg(native_wifi_link)]
        {
            // SAFETY: The hosted session retains its traffic record through dispatch.
            unsafe { crate::link_host::session::receive(events.context) };
            false
        }
    }

    #[cfg(all(target_os = "none", not(feature = "debug-station")))]
    pub(super) fn flush_reply(&mut self) {
        let context = self.events().context;
        // SAFETY: The worker pins the attached station through every
        // synchronous command. No borrow of Events crosses this send.
        if let Some(session) = unsafe { context.cast::<endpoint::Session>().as_ref() } {
            session.flush(self);
        }
    }
}
