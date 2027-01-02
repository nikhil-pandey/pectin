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

const RX: usize = 2112;
const TX: usize = 2560;
const GLOM: usize = 32768;

#[repr(C)]
pub(crate) struct Transport {
    host: *mut Radio,
    card: *mut Card,
    tx: *mut MaybeUninit<u8>,
    rx: *mut MaybeUninit<u8>,
    glom: *mut MaybeUninit<u8>,
    mailbox: Mailbox,
    flow: Flow,
}

const _: () = {
    assert!(size_of::<Transport>() == 56 && align_of::<Transport>() == 8);
    assert!(offset_of!(Transport, host) == 0 && offset_of!(Transport, card) == 8);
    assert!(offset_of!(Transport, tx) == 16 && offset_of!(Transport, rx) == 24);
    assert!(offset_of!(Transport, glom) == 32 && offset_of!(Transport, mailbox) == 40);
    assert!(offset_of!(Transport, flow) == 48);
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

// The fixture also allocates a receive aggregate in the C++ controller.
// Both sides of the host use the same libc allocator.
#[cfg(native_wifi_link)]
// SAFETY: These match stdlib.h on both LP64 hosts.
unsafe extern "C" {
    fn malloc(bytes: usize) -> *mut core::ffi::c_void;
    fn free(data: *mut core::ffi::c_void);
}

#[cfg(native_wifi_link)]
unsafe fn allocate(bytes: usize) -> *mut MaybeUninit<u8> {
    // SAFETY: malloc returns null or raw storage for the requested bytes.
    unsafe { malloc(bytes).cast() }
}

#[cfg(native_wifi_link)]
unsafe fn release(data: *mut MaybeUninit<u8>, _: usize) {
    // SAFETY: Each non-null buffer came from malloc in this host session.
    unsafe { free(data.cast()) };
}

impl Transport {
    #[cfg(target_os = "none")]
    fn split(&mut self) -> (&mut Mailbox, Backplane<'_>) {
        // SAFETY: Only ControlLink constructs this transport. Its owner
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

#[cfg(target_os = "none")]
// SAFETY: The uploader owns the newly constructed controller and live bus.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_ready(transport: &mut Transport, core: u32) -> bool {
    // SAFETY: start_radio supplies the initialized, stationary SDIO state.
    unsafe { transport.ready(core) }
}

// SAFETY: The worker lends its link for one synchronous poll. The output
// is a disjoint local and is consumed only if the poll succeeded.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_poll(transport: &mut Transport, signals: &mut u32) -> bool {
    let (mailbox, mut bus) = transport.split();
    let Some((status, _)) = mailbox.poll(&mut bus) else {
        return false;
    };
    *signals = status;
    true
}

// SAFETY: The ControlLink destructor runs once, after the final synchronous
// operation and before the backplane can be reconstructed for a restart.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_close(transport: &mut Transport) {
    let drop_buffer = |data: *mut MaybeUninit<u8>, bytes| {
        if !data.is_null() {
            // SAFETY: All three allocations are disjoint and retain their
            // original capacities, even if setup failed partway through.
            unsafe { release(data, bytes) };
        }
    };
    drop_buffer(transport.rx, RX);
    drop_buffer(transport.tx, TX);
    drop_buffer(transport.glom, GLOM);
}

// SAFETY: The station worker lends its initialized link and a disjoint
// packet for a synchronous send. Neither the command nor scan loop holds
// any Rust borrow of the transport across the station's transmit callback.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_send(
    transport: &mut Transport,
    station: u8,
    packet: crate::station_ffi::ByteView,
    category: u8,
) -> Tx {
    // SAFETY: The worker owns the initialized packet throughout submission.
    let Some(bytes) = (unsafe { packet.as_slice() }) else {
        return Tx::Failed;
    };
    transport.send(station, bytes, category)
}

// SAFETY: Only the native station worker reads this link while selecting
// the next queued packet. The C++ caller supplies the access category by value.
#[cfg(target_os = "none")]
#[unsafe(no_mangle)]
extern "C" fn pectin_wifi_link_blocked(transport: &Transport, category: u8) -> bool {
    transport.blocked(category)
}

// SAFETY: C++ lends the transport and a disjoint buffer for one synchronous
// FIFO access. Writes include initialized padding. Reads may begin uninitialized.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_fifo(
    transport: &mut Transport,
    write: bool,
    data: *mut u8,
    size: u32,
) -> bool {
    let (_, mut bus) = transport.split();
    if size == 0 {
        return bus.read_frame(&mut []);
    }
    if data.is_null() {
        return false;
    }
    if write {
        // SAFETY: The caller packed and padded all size bytes.
        bus.write_frame(unsafe { core::slice::from_raw_parts(data, size as usize) })
    } else {
        // SAFETY: The caller reserved the full receive span. On failure
        // only the bytes actually read may have been initialized.
        bus.read_frame(unsafe { core::slice::from_raw_parts_mut(data.cast(), size as usize) })
    }
}
