//! Radio worker callbacks and station setup from cyw43455_link.cpp at 1924529e.

use super::{Active, Worker};
#[cfg(target_os = "none")]
use crate::station_ffi::ByteView;
use crate::station_ffi::ScanBss;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};

#[cfg(target_os = "none")]
mod association;
#[cfg(all(target_os = "none", feature = "debug-station"))]
pub(super) mod debug;
#[cfg(target_os = "none")]
mod endpoint;
mod events;
pub(super) mod join;
mod keys;
mod metrics;
#[cfg(target_os = "none")]
mod settings;

type Context = *mut c_void;
#[cfg(target_os = "none")]
type Receive = unsafe extern "C" fn(Context, ByteView);
type Roam = unsafe extern "C" fn(Context);
#[cfg(target_os = "none")]
type Service = crate::skywalk_ffi::Service;
#[cfg(native_wifi_link)]
type Service = c_void;
pub(super) type Report = unsafe extern "C" fn(Context, &ScanBss);

#[repr(C)]
pub(super) struct Scan {
    pub(super) report: Option<Report>,
    pub(super) context: Context,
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
    #[cfg(target_os = "none")]
    input: Option<Receive>,
    #[cfg(native_wifi_link)]
    input: bool,
    roam: Option<Roam>,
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
}

const _: () = {
    assert!(size_of::<Events>() == 424 && align_of::<Events>() == 8);
    assert!(offset_of!(Events, rsn) == 144 && offset_of!(Events, rsn_len) == 408);
    assert!(offset_of!(Events, failure) == 416);
    assert!(offset_of!(Events, input) == 0);
    assert!(offset_of!(Events, roam) == 8 && offset_of!(Events, service) == 16);
    assert!(offset_of!(Events, context) == 24 && offset_of!(Events, phase) == 32);
    assert!(offset_of!(Events, sae) == 33 && offset_of!(Events, sae_logs) == 36);
    assert!(offset_of!(Events, scan) == 40 && offset_of!(Events, association) == 80);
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
    assert!(size_of::<Scan>() == 40 && align_of::<Scan>() == 8);
    assert!(offset_of!(Scan, report) == 0 && offset_of!(Scan, context) == 8);
    assert!(offset_of!(Scan, id) == 16 && offset_of!(Scan, pending) == 18);
    assert!(offset_of!(Scan, status) == 20 && offset_of!(Scan, reports) == 24);
    assert!(offset_of!(Scan, invalid) == 28 && offset_of!(Scan, strongest_rssi) == 32);
    assert!(offset_of!(Scan, strongest_chanspec) == 34);
};

impl Events {
    #[inline(always)]
    pub(crate) fn new() -> Self {
        use core::ptr::null_mut;
        Self {
            #[cfg(native_wifi_link)]
            input: false,
            #[cfg(target_os = "none")]
            input: None,
            roam: None,
            service: core::ptr::null(),
            context: null_mut(),
            phase: 0,
            sae: false,
            sae_logs: 0,
            scan: Scan {
                report: None,
                context: null_mut(),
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
            self.input.is_none() && !self.context.is_null()
        }
        #[cfg(not(all(target_os = "none", feature = "debug-station")))]
        {
            false
        }
    }

    pub(super) fn receiving(&self) -> bool {
        #[cfg(target_os = "none")]
        {
            self.input.is_some() || self.debug_receiver()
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

impl Worker {
    /// # Safety
    /// Supply the live exclusive controller as for service. Keep all callback
    /// addresses and their shared context valid through controller shutdown.
    pub(crate) unsafe fn prepare(
        &self,
        #[cfg(target_os = "none")] input: Receive,
        #[cfg(target_os = "none")] roam: Option<Roam>,
        context: Context,
    ) -> bool {
        let mut active = Active::new(self);
        if !active.configure() {
            return false;
        }
        // Install the callbacks only after all required commands succeed.
        let events = active.events();
        #[cfg(target_os = "none")]
        {
            events.input = Some(input);
            events.roam = roam;
        }
        #[cfg(native_wifi_link)]
        {
            events.input = true;
        }
        events.context = context;
        true
    }
}

// SAFETY: The native station retains its callback records
// until shutdown, including after a failed station preparation.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_prepare(
    worker: Worker,
    input: Receive,
    roam: Option<Roam>,
    context: Context,
) -> bool {
    // SAFETY: The caller owns the controller and the callbacks as a unit.
    unsafe { worker.prepare(input, roam, context) }
}

impl Active<'_> {
    pub(super) fn dispatch(&mut self, body: &[u8], channel: u8) {
        #[cfg(native_wifi_reference)]
        use crate::link_host::reference::{frames::eapol_frame, scan::parse_bdc};
        #[cfg(not(native_wifi_reference))]
        use crate::station::{eapol_frame, parse_bdc};
        if channel == 1 {
            self.receive_event(body);
            return;
        }
        let events = self.events();
        if !events.receiving() {
            return;
        }
        if channel != 2 || matches!(events.phase, 0 | 5) {
            return;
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
            return;
        };
        if events.phase == 3 || eapol_frame(data.ethernet) {
            let context = events.context;
            // SAFETY: prepare installed the receiver and its live context.
            // The native input borrows the Ethernet frame synchronously.
            unsafe {
                #[cfg(target_os = "none")]
                if let Some(input) = events.input {
                    input(context, data.ethernet.into());
                }
                #[cfg(all(target_os = "none", feature = "debug-station"))]
                if events.debug_receiver() {
                    let expected = if events.phase == 4 {
                        &events.association.roam_peer
                    } else {
                        &events.association.bssid
                    };
                    debug::inbox(&mut events.context).input(data.ethernet, expected);
                }
                #[cfg(native_wifi_link)]
                crate::link_host::session::receive(context);
            }
        }
    }
}
