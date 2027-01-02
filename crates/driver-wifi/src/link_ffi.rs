//! The radio worker owns the link, the matching host and the card window.
//! A station restart destroys the link before replacing either bus object.
#![allow(
    unsafe_code,
    reason = "borrowed C++ link storage, kernel buffers and logs"
)]

#[cfg(target_os = "none")]
use crate::backplane::{Backplane, Card};
use crate::link::{Flow, MAX_FRAME, Mailbox, Port, Tx};
#[cfg(target_os = "none")]
use crate::sdio_ffi::Radio;
#[cfg(native_wifi_link)]
use core::ffi::c_void as Card;
#[cfg(native_wifi_link)]
use core::ffi::c_void as Radio;
use core::mem::{MaybeUninit, offset_of};

mod command;
#[cfg(target_os = "none")]
mod firmware;
#[cfg(target_os = "none")]
pub(crate) mod probe;
mod receive;
mod scan;
mod station;
pub(crate) use station::Events;
#[cfg(native_wifi_link)]
pub(crate) use station::join::Join;

const RX: usize = 2112;
const TX: usize = 2560;
const GLOM: usize = crate::control::GLOM_LIMIT as usize;

#[repr(C)]
pub(crate) struct Transport {
    host: *mut Radio,
    card: *mut Card,
    tx: *mut MaybeUninit<u8>,
    rx: *mut MaybeUninit<u8>,
    glom: *mut MaybeUninit<u8>,
    mailbox: Mailbox,
    flow: Flow,
    request: u16,
    firmware_status: u32,
    nrate_refused: bool,
}

const _: () = {
    assert!(size_of::<Transport>() == 64 && align_of::<Transport>() == 8);
    assert!(offset_of!(Transport, host) == 0 && offset_of!(Transport, card) == 8);
    assert!(offset_of!(Transport, tx) == 16 && offset_of!(Transport, rx) == 24);
    assert!(offset_of!(Transport, glom) == 32 && offset_of!(Transport, mailbox) == 40);
    assert!(offset_of!(Transport, flow) == 48);
    assert!(offset_of!(Transport, request) == 52 && offset_of!(Transport, firmware_status) == 56);
    assert!(offset_of!(Transport, nrate_refused) == 60);
    assert!(size_of::<Flow>() == 3 && align_of::<Flow>() == 1);
    assert!(offset_of!(Flow, sequence) == 0 && offset_of!(Flow, credit) == 1);
    assert!(offset_of!(Flow, priority) == 2);
    assert!(size_of::<Mailbox>() == 8 && align_of::<Mailbox>() == 4);
    assert!(offset_of!(Mailbox, core) == 0 && offset_of!(Mailbox, global_flow) == 4);
    assert!(offset_of!(Mailbox, drain) == 5 && offset_of!(Mailbox, halted) == 6);
};

#[cfg(target_os = "none")]
impl crate::link::Port for Backplane<'_> {
    fn read(&mut self, address: u32) -> Option<u32> {
        self.read32(address)
    }
    fn write(&mut self, address: u32, value: u32) -> Option<()> {
        self.write32(address, value)
    }
    fn read_frame(&mut self, bytes: &mut [MaybeUninit<u8>]) -> bool {
        self.fifo(crate::sdio_host::Payload::Read(bytes)).is_some()
    }
    fn write_frame(&mut self, bytes: &[u8]) -> bool {
        self.fifo(crate::sdio_host::Payload::Write(bytes)).is_some()
    }
    fn now_us(&self) -> u64 {
        crate::sdio_host::Bus::now(&self.host.bus)
    }
    fn sleep_ms(&mut self, ms: u32) {
        crate::sdio_host::Bus::sleep_ms(&mut self.host.bus, ms);
    }
    fn halted(&self, mailbox: u32) {
        // SAFETY: One 32-bit hexadecimal argument in a Darwin stack word.
        unsafe {
            pectin_kernel_iokit::log_words(
                c"[pectin:wifi] firmware halted (mailbox=%08x)\n",
                &[mailbox.into()],
            )
        }
    }
    fn ready(&self, mailbox: u32, version: u32) {
        // SAFETY: The format consumes the two initialized unsigned words.
        unsafe {
            pectin_kernel_iokit::log_words(
                c"[pectin:wifi] firmware ready mailbox=%08x SDPCM=%u\n",
                &[mailbox.into(), version.into()],
            )
        }
    }
}

#[cfg(target_os = "none")]
use crate::boot_ffi::{kpi_IOFreeData as release, kpi_IOMallocData as allocate};

// Keep the hosted allocator's original fallible, aligned byte buffers.
#[cfg(native_wifi_link)]
fn buffer_layout(bytes: usize) -> std::alloc::Layout {
    std::alloc::Layout::from_size_align(bytes, 16).expect("fixed Wi-Fi buffer capacity")
}

#[cfg(native_wifi_link)]
unsafe fn allocate(bytes: usize) -> *mut MaybeUninit<u8> {
    // SAFETY: All three capacities are nonzero and fit the checked layout.
    unsafe { std::alloc::alloc(buffer_layout(bytes)).cast() }
}

#[cfg(native_wifi_link)]
unsafe fn release(data: *mut MaybeUninit<u8>, bytes: usize) {
    // SAFETY: A non-null buffer comes from this allocator with its original size.
    unsafe { std::alloc::dealloc(data.cast(), buffer_layout(bytes)) };
}

#[cfg(native_wifi_link)]
impl Drop for Transport {
    fn drop(&mut self) {
        self.release_buffers();
    }
}

impl Transport {
    #[inline(always)]
    fn new(host: *mut Radio, card: *mut Card) -> Self {
        use core::ptr::null_mut;
        Self {
            host,
            card,
            tx: null_mut(),
            rx: null_mut(),
            glom: null_mut(),
            mailbox: Mailbox {
                core: 0,
                global_flow: false,
                drain: false,
                halted: false,
            },
            flow: Flow {
                sequence: 0,
                credit: 4,
                priority: 0,
            },
            request: 0,
            firmware_status: 0,
            nrate_refused: false,
        }
    }

    #[cfg(native_wifi_link)]
    pub(crate) fn hosted() -> Self {
        use core::ptr::null_mut;
        let mut transport = Self::new(null_mut(), null_mut());
        // SAFETY: The scripted host supplies its bus directly. No card
        // pointer is dereferenced. As in the original fixture, the ready
        // handshake allocates the buffers but receives no ready mailbox.
        unsafe { transport.ready(0) };
        transport
    }

    #[cfg(target_os = "none")]
    fn split(&mut self) -> (&mut Mailbox, Backplane<'_>) {
        // SAFETY: The station or synchronous diagnostic owner
        // pins both records for the session. No FIFO or interrupt callback
        // borrows the worker's host or card across mailbox polling.
        let bus = unsafe {
            Backplane {
                host: &mut *self.host,
                card: &mut *self.card,
            }
        };
        (&mut self.mailbox, bus)
    }

    #[cfg(native_wifi_link)]
    fn split(&mut self) -> (&mut Mailbox, crate::link_host::radio::Bus) {
        (&mut self.mailbox, crate::link_host::radio::Bus)
    }

    pub(crate) fn blocked(&self, category: u8) -> bool {
        self.flow.blocked(self.mailbox.global_flow, category)
    }

    pub(crate) fn send(&mut self, station: u8, packet: &[u8], category: u8) -> Tx {
        let mut frame = [MaybeUninit::uninit(); MAX_FRAME];
        let count = match self.flow.packet(
            self.mailbox.global_flow,
            station,
            packet,
            category,
            &mut frame,
        ) {
            Ok(count) => count,
            Err(result) => return result,
        };
        // SAFETY: A successful pack initialized the header, packet and
        // explicit transfer padding. The stack frame outlives the FIFO call.
        let bytes = unsafe { core::slice::from_raw_parts(frame.as_ptr().cast(), count) };
        if !self.split().1.write_frame(bytes) {
            return Tx::Failed;
        }
        self.flow.sequence = self.flow.sequence.wrapping_add(1);
        Tx::Sent
    }

    /// # Safety
    /// Start once on the radio worker after the host and card have been
    /// initialized. Keep both objects live and stationary until shutdown.
    pub(crate) unsafe fn ready(&mut self, core: u32) -> bool {
        self.mailbox.core = core;
        // SAFETY: The native controller retains both addresses for release,
        // including partial allocation and handshake failure.
        unsafe {
            self.rx = allocate(RX);
            self.tx = allocate(TX);
        }
        if self.rx.is_null() || self.tx.is_null() {
            return false;
        }
        let (mailbox, mut bus) = self.split();
        mailbox.handshake(&mut bus)
    }
}

// SAFETY: The ControlLink destructor runs once, after the final synchronous
// operation and before the backplane can be reconstructed for a restart.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_close(transport: &mut Transport) {
    transport.release_buffers();
}

impl Transport {
    fn release_buffers(&mut self) {
        let drop_buffer = |data: *mut MaybeUninit<u8>, bytes| {
            if !data.is_null() {
                // SAFETY: All three allocations are disjoint and retain their
                // original capacities, even if setup failed partway through.
                unsafe { release(data, bytes) };
            }
        };
        drop_buffer(self.rx, RX);
        drop_buffer(self.tx, TX);
        drop_buffer(self.glom, GLOM);
    }
}

// SAFETY: The native supplicant owns its reply and the transport for
// this synchronous best-effort send. The worker retains no packet bytes.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_send(
    transport: &mut Transport,
    station: u8,
    packet: crate::station_ffi::ByteView,
) -> Tx {
    // SAFETY: The worker owns the initialized packet throughout submission.
    let Some(bytes) = (unsafe { packet.as_slice() }) else {
        return Tx::Failed;
    };
    transport.send(station, bytes, 0)
}

// SAFETY: The native worker pins the queue bindings and the controller.
// No event dispatch runs while the worker is draining this queue.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_skywalk_service(worker: Worker) -> u8 {
    Active::new(&worker).transmit()
}

/// Passed by value to a synchronous operation on the station worker.
#[repr(C)]
pub(crate) struct Worker {
    pub(crate) transport: *mut Transport,
    pub(crate) events: *mut Events,
}

const _: () = {
    assert!(size_of::<Worker>() == 16 && align_of::<Worker>() == 8);
    assert!(offset_of!(Worker, transport) == 0 && offset_of!(Worker, events) == 8);
};

/// The worker has exclusive use of its controller except while dispatching
/// a callback. Each mutable transport borrow ends before entering C++.
struct Active<'a> {
    worker: &'a Worker,
    selection: Option<station::join::Selection<'a>>,
}

impl<'a> Active<'a> {
    fn new(worker: &'a Worker) -> Self {
        Self {
            worker,
            selection: None,
        }
    }
}

impl Active<'_> {
    #[cfg(target_os = "none")]
    fn transmit(&mut self) -> u8 {
        let events = self.events();
        let phase = events.phase;
        // SAFETY: The native station pins its service record separately
        // from the link. Its lifetime includes every synchronous scan.
        let Some(service) = (unsafe { events.service.as_ref() }) else {
            return 0;
        };
        service.drain(self.transport(), phase)
    }

    fn transport(&mut self) -> &mut Transport {
        // SAFETY: All native entry points require a live, exclusive worker
        // for the operation. The result borrows self to prevent dispatch.
        unsafe { &mut *self.worker.transport }
    }

    fn events(&mut self) -> &mut Events {
        // SAFETY: Worker borrows its class's initialized callback state
        // exclusively. This reference cannot span a synchronous dispatch.
        unsafe { &mut *self.worker.events }
    }

    fn poll(&mut self) -> Option<u32> {
        let (mailbox, mut bus) = self.transport().split();
        mailbox.poll(&mut bus).map(|(signals, _)| signals)
    }

    fn service(&mut self) -> bool {
        if self.poll().is_none() {
            return false;
        }
        for _ in 0..64 {
            if !self.transport().mailbox.drain {
                break;
            }
            let Some(header) = self.receive() else {
                return false;
            };
            self.transport().mailbox.drain = header.size != 0;
        }
        true
    }
}

impl Worker {
    /// # Safety
    /// Borrow the active controller and both stable SDIO records exclusively.
    /// Its callbacks must return synchronously without replacing the link
    /// or either receive buffer.
    pub(crate) unsafe fn service(&self) -> bool {
        Active::new(self).service()
    }
}

// SAFETY: The worker supplies a fresh borrow of its station and bus for
// this bounded service pass. No references escape the call.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_service(worker: Worker) -> bool {
    // SAFETY: Each caller runs on the controller's sole station worker.
    unsafe { worker.service() }
}
