//! Radio worker callbacks and station setup from cyw43455_link.cpp at 1924529e.

use super::{Active, ByteView, Worker};
use crate::station_ffi::ScanBss;
use core::ffi::c_void;
use core::mem::offset_of;

type Context = *mut c_void;
#[cfg(target_os = "none")]
type Receive = unsafe extern "C" fn(Context, ByteView);
type Authenticate = unsafe extern "C" fn(Context, u32, ByteView);
type Roam = unsafe extern "C" fn(Context);
type Service = unsafe extern "C" fn(Context) -> u8;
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
pub(crate) struct Events {
    #[cfg(target_os = "none")]
    input: Option<Receive>,
    #[cfg(native_wifi_link)]
    input: bool,
    auth: Option<Authenticate>,
    roam: Option<Roam>,
    pub(crate) service: Option<Service>,
    pub(super) context: Context,
    pub(crate) phase: u8,
    sae: bool,
    sae_logs: u32,
    pub(super) scan: Scan,
}

const _: () = {
    assert!(size_of::<Events>() == 88 && align_of::<Events>() == 8);
    assert!(offset_of!(Events, input) == 0 && offset_of!(Events, auth) == 8);
    assert!(offset_of!(Events, roam) == 16 && offset_of!(Events, service) == 24);
    assert!(offset_of!(Events, context) == 32 && offset_of!(Events, phase) == 40);
    assert!(offset_of!(Events, sae) == 41 && offset_of!(Events, sae_logs) == 44);
    assert!(offset_of!(Events, scan) == 48);
    assert!(size_of::<Scan>() == 40 && align_of::<Scan>() == 8);
    assert!(offset_of!(Scan, report) == 0 && offset_of!(Scan, context) == 8);
    assert!(offset_of!(Scan, id) == 16 && offset_of!(Scan, pending) == 18);
    assert!(offset_of!(Scan, status) == 20 && offset_of!(Scan, reports) == 24);
    assert!(offset_of!(Scan, invalid) == 28 && offset_of!(Scan, strongest_rssi) == 32);
    assert!(offset_of!(Scan, strongest_chanspec) == 34);
};

impl Events {
    pub(super) fn receiving(&self) -> bool {
        #[cfg(target_os = "none")]
        {
            self.input.is_some()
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
        // SET_SSID, DEAUTH, DEAUTH_IND, DISASSOC_IND, LINK, ROAM and PSK_SUP.
        let selected: u64 = 1 | (1 << 5) | (1 << 6) | (1 << 12) | (1 << 16) | (1 << 19) | (1 << 46);
        for (byte, mask) in events.iter_mut().zip(selected.to_le_bytes()) {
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
        #[cfg(target_os = "none")] auth: Option<Authenticate>,
        #[cfg(target_os = "none")] roam: Option<Roam>,
        context: Context,
    ) -> bool {
        let mut active = Active(self);
        if !active.configure() {
            return false;
        }
        // Install the callbacks only after all required commands succeed.
        let events = active.events();
        #[cfg(target_os = "none")]
        {
            events.input = Some(input);
            events.auth = auth;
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

// SAFETY: Both native station workers retain their callback records
// until shutdown, including after a failed station preparation.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_prepare(
    worker: Worker,
    input: Receive,
    auth: Option<Authenticate>,
    roam: Option<Roam>,
    context: Context,
) -> bool {
    // SAFETY: The caller owns the controller and the callbacks as a unit.
    unsafe { worker.prepare(input, auth, roam, context) }
}

impl Active<'_> {
    pub(super) fn dispatch(&mut self, body: &[u8], channel: u8) {
        #[cfg(native_wifi_cpp)]
        use crate::link_host::{frames::parse_bdc, native::eapol_frame};
        #[cfg(not(native_wifi_cpp))]
        use crate::station::{eapol_frame, parse_bdc};
        if channel == 1 {
            // SAFETY: The class method uses its own live controller and
            // borrows the frame only until event delivery returns.
            unsafe { (self.0.receive_event)(self.0.owner, body.into()) };
            return;
        }
        let events = self.events();
        #[cfg(target_os = "none")]
        let Some(input) = events.input else { return };
        #[cfg(native_wifi_link)]
        if !events.input {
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
                input(context, data.ethernet.into());
                #[cfg(native_wifi_link)]
                crate::link_host::native::receive(context);
            }
        }
    }
}
