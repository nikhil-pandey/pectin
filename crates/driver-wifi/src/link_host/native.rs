//! Direct bindings to the real ControlLink and its synchronous callbacks.
#![allow(
    unsafe_code,
    reason = "C++ link lifetime, class methods and borrowed scan results"
)]

use super::{BSSID, CHANNEL_100, SSID, radio};
use crate::station::StationBss;
use crate::station_ffi::{ByteView, ScanBss};
use core::cell::Cell;
use core::ffi::c_void;
use core::mem::offset_of;
use core::ptr::{null, null_mut};
use std::boxed::Box;
use std::vec::Vec;

type Ptr = *mut c_void;
type Rank = extern "C" fn(Ptr, &ScanBss) -> u32;
type Report = unsafe extern "C" fn(Ptr, &ScanBss);
type Receive = unsafe extern "C" fn(Ptr, ByteView);

#[repr(C)]
struct Handles {
    owner: Ptr,
    link: Ptr,
    irq: Ptr,
    selected: *mut StationBss,
    transport: *mut crate::link_ffi::Transport,
}

#[repr(C)]
struct Target {
    channels: *const u16,
    count: u32,
    rank: Option<Rank>,
    report: Option<Report>,
    context: Ptr,
}

const _: () = {
    assert!(size_of::<Handles>() == 40 && align_of::<Handles>() == 8);
    assert!(offset_of!(Handles, owner) == 0 && offset_of!(Handles, link) == 8);
    assert!(offset_of!(Handles, irq) == 16 && offset_of!(Handles, selected) == 24);
    assert!(offset_of!(Handles, transport) == 32);
    assert!(size_of::<Target>() == 40 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, channels) == 0 && offset_of!(Target, count) == 8);
    assert!(offset_of!(Target, rank) == 16 && offset_of!(Target, report) == 24);
    assert!(offset_of!(Target, context) == 32);
};

// SAFETY: tests/wifi/test_wifi_link.cpp checks the records and enum values.
// The native driver uses the Itanium ABI on both hosts. Non-virtual methods
// receive this as the first argument and pass references as pointers.
unsafe extern "C" {
    fn pectin_link_open() -> Handles;
    fn pectin_link_close(session: Ptr);
    fn pectin_link_station(link: Ptr) -> u8;
    fn pectin_link_tx_ring(link: Ptr, service: unsafe extern "C" fn(Ptr) -> u8);
    #[cfg(native_wifi_cpp)]
    static pectin_link_header: unsafe extern "C" fn(*mut u8, u16, u8);
    #[link_name = "_ZN6pectin4wifi11ControlLink7serviceEv"]
    fn service(link: Ptr) -> bool;
    #[link_name = "_ZN6pectin4wifi11ControlLink10read_noiseERs"]
    fn read_noise(link: Ptr, value: *mut i16) -> bool;
    #[link_name = "_ZN6pectin4wifi11ControlLink9read_rssiERs"]
    fn read_rssi(link: Ptr, value: *mut i16) -> bool;
    #[link_name = "_ZN6pectin4wifi11ControlLink15prepare_stationEPFvPvNS0_8ByteViewEEPFvS2_jS3_EPFvS2_ES2_"]
    fn prepare_station(
        link: Ptr,
        receive: Receive,
        auth: Option<extern "C" fn(Ptr, u32, ByteView)>,
        roam: Option<extern "C" fn(Ptr)>,
        context: Ptr,
    ) -> bool;
    #[link_name = "_ZN6pectin4wifi11ControlLink11join_nativeENS0_8ByteViewES2_PKhRNS0_10StationBssEbbS4_jbPNS1_10JoinTargetE"]
    fn join_native(
        link: Ptr,
        ssid: ByteView,
        rsn: ByteView,
        bssid: *const u8,
        selected: *mut StationBss,
        sae: bool,
        open: bool,
        pmk: *const u8,
        len: u32,
        passphrase: bool,
        target: *mut Target,
    ) -> bool;
    #[link_name = "_ZN6pectin4wifi11ControlLink4scanEPNS_4sdio13Dat1InterruptEPFvPvRKNS0_7ScanBssEES5_PNS1_14ScanCompletionEPKNS0_11EscanTargetE"]
    fn scan(
        link: Ptr,
        irq: Ptr,
        report: Option<Report>,
        context: Ptr,
        completion: Ptr,
        target: *const c_void,
    ) -> bool;
    #[link_name = "_ZN6pectin4sdio13Dat1Interrupt5startEv"]
    fn start(irq: Ptr) -> bool;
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

#[cfg(native_wifi_cpp)]
pub(super) fn header(size: u16) -> [u8; 12] {
    let mut header = [0; 12];
    // SAFETY: The native constexpr packer initializes one SDPCM header.
    unsafe { pectin_link_header(header.as_mut_ptr(), size, 0) };
    header
}

#[cfg(not(native_wifi_cpp))]
pub(super) fn header(size: u16) -> [u8; 12] {
    let mut header = [0; 12];
    crate::control::pack_header(&mut header, size, 0);
    header
}

pub(super) const SENT: u8 = 0;
pub(super) const BLOCKED: u8 = 1;
pub(super) const BEST_EFFORT: u8 = 0;
pub(super) const BACKGROUND: u8 = 1;
pub(super) const VIDEO: u8 = 2;
pub(super) const VOICE: u8 = 3;

pub(super) struct Traffic {
    link: Ptr,
    transport: *mut crate::link_ffi::Transport,
    pub queued: Cell<u32>,
    pub sent: Cell<u32>,
    pub received: Cell<u32>,
    pub last_sent_us: Cell<u64>,
}

unsafe extern "C" fn receive(context: Ptr, _: ByteView) {
    // SAFETY: The session retains a stable traffic record until native
    // destruction. Only the single radio worker invokes these callbacks.
    let traffic = unsafe { &*context.cast::<Traffic>() };
    traffic.received.set(traffic.received.get() + 1);
}

unsafe extern "C" fn send_queued(context: Ptr) -> u8 {
    // SAFETY: prepare_station installed this session's live traffic record.
    let traffic = unsafe { &*context.cast::<Traffic>() };
    let frame = [0; 1000];
    while traffic.queued.get() != 0 {
        // SAFETY: ControlLink services this callback in its scan loop and
        // copies the packet synchronously. The native object is still live.
        let result = unsafe {
            let station = pectin_link_station(traffic.link);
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

extern "C" fn chosen(_: Ptr, bss: &ScanBss) -> u32 {
    if bss.bssid == BSSID { 0 } else { u32::MAX }
}

extern "C" fn other(_: Ptr, _: &ScanBss) -> u32 {
    u32::MAX
}

unsafe extern "C" fn report(context: Ptr, bss: &ScanBss) {
    // SAFETY: join_native borrows the output only for this synchronous
    // report. SSID bytes reside in the current receive buffer until return.
    let (reported, name) = unsafe {
        (
            &mut *context.cast::<Vec<u8>>(),
            bss.ssid.as_slice().unwrap(),
        )
    };
    reported.clear();
    reported.extend_from_slice(name);
}

pub(super) struct Link {
    handles: Handles,
    pub traffic: Box<Traffic>,
}

impl Link {
    pub fn allocate() -> Self {
        // SAFETY: C++ creates all objects in their required lifetime order.
        // ready allocates the buffers. The simulation has no ready mailbox.
        let handles = unsafe { pectin_link_open() };
        radio::renew();
        // SAFETY: The new link owns its bus and host through destruction.
        unsafe { (*handles.transport).ready(0) };
        let traffic = Box::new(Traffic {
            link: handles.link,
            transport: handles.transport,
            queued: Cell::new(0),
            sent: Cell::new(0),
            received: Cell::new(0),
            last_sent_us: Cell::new(0),
        });
        Self { handles, traffic }
    }

    fn join(&self, target: Option<&mut Target>) -> bool {
        let open = target.is_none();
        let pmk = [0; 32];
        let bssid = [0; 6];
        // SAFETY: The host owns all input bytes through this synchronous
        // call. The native session constructed selected before the call.
        unsafe {
            join_native(
                self.handles.link,
                SSID.as_slice().into(),
                ByteView::new(null(), 0),
                bssid.as_ptr(),
                self.handles.selected,
                false,
                open,
                if open { null() } else { pmk.as_ptr() },
                if open { 0 } else { 32 },
                false,
                target.map_or(null_mut(), core::ptr::from_mut),
            )
        }
    }

    pub fn candidates(&self, channels: &[u16]) -> bool {
        let joined = self.join(Some(&mut Target {
            channels: channels.as_ptr(),
            count: channels.len() as u32,
            rank: None,
            report: None,
            context: null_mut(),
        }));
        // SAFETY: A successful join initialized the selected BSSID and the
        // session outlives this read. The remaining fields need not be read.
        assert!(!joined || unsafe { (*self.handles.selected).bssid } == BSSID);
        joined
    }

    pub fn hidden(&self, preferred: Option<bool>) -> bool {
        let mut reported = Vec::<u8>::new();
        let joined = self.join(Some(&mut Target {
            channels: &CHANNEL_100,
            count: 1,
            rank: preferred.map(|prefer| {
                if prefer {
                    chosen as Rank
                } else {
                    other as Rank
                }
            }),
            report: Some(report),
            context: (&raw mut reported).cast(),
        }));
        assert!(!joined || reported == SSID);
        joined
    }

    pub fn connect(&self, queued: u32) {
        extern "C" fn ignore(_: Ptr, _: ByteView) {}
        self.traffic.queued.set(queued);
        let link = self.handles.link;
        // SAFETY: The callbacks use only this session's pinned heap record.
        // It outlives the C++ destructor. The empty receiver needs no context.
        unsafe {
            if queued != 0 {
                let context = core::ptr::from_ref(self.traffic.as_ref()).cast_mut().cast();
                assert!(prepare_station(link, receive, None, None, context));
                pectin_link_tx_ring(link, send_queued);
            } else {
                assert!(prepare_station(link, ignore, None, None, null_mut()));
            }
        }
        assert!(self.join(None));
        // SAFETY: Same live link, queried synchronously after service.
        assert!(self.service() && unsafe { pectin_link_station(link) } == 3);
    }

    pub fn service(&self) -> bool {
        // SAFETY: The native session retains the link for this call.
        unsafe { service(self.handles.link) }
    }

    pub fn start(&self) -> bool {
        // SAFETY: The session owns the DAT1 object and its host.
        radio::register() && unsafe { start(self.handles.irq) }
    }

    pub fn scan(&self) -> bool {
        // SAFETY: This is passive_scan with the default null callback,
        // context, completion and target. Both objects belong to this session.
        unsafe {
            scan(
                self.handles.link,
                self.handles.irq,
                None,
                null_mut(),
                null_mut(),
                null(),
            )
        }
    }

    pub fn read_noise(&self) -> bool {
        // SAFETY: The native session owns the link and the output is local.
        unsafe { read_noise(self.handles.link, &mut 0) }
    }

    pub fn read_rssi(&self) {
        // SAFETY: The native session owns the link and the output is local.
        unsafe { read_rssi(self.handles.link, &mut 0) };
    }

    pub fn send(&self, packet: &[u8], category: u8) -> u8 {
        // SAFETY: The link copies the whole borrowed packet before return.
        unsafe {
            let station = pectin_link_station(self.handles.link);
            (*self.handles.transport).send(station, packet, category) as u8
        }
    }

    pub fn blocked(&self, category: u8) -> bool {
        // SAFETY: The live link reads only its current flow-control state.
        unsafe { (*self.handles.transport).blocked(category) }
    }
}

impl Drop for Link {
    fn drop(&mut self) {
        // SAFETY: This unique owner closes the session before the callback
        // record is released. All native transmissions have returned.
        unsafe { pectin_link_close(self.handles.owner) };
    }
}
