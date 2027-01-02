//! Synchronous SDPCM delivery from cyw43455_link.cpp at 21e1542e.
//! Each successful FIFO read initializes the entire requested span, including
//! block padding. A failed operation never publishes the incomplete frame.

use super::{GLOM, Port, RX, Transport, allocate};
#[cfg(not(native_wifi_cpp))]
use crate::control as profile;
use crate::control::{FRAME_LIMIT, Glom, Header, round_block};
#[cfg(native_wifi_cpp)]
use crate::link_host::frames as profile;
use crate::station_ffi::ByteView;
use core::ffi::c_void;
use core::slice;

const FIRST: usize = 64;
const AGGREGATE: u8 = 3;

type Dispatch = unsafe extern "C" fn(*mut c_void, ByteView, u32);

/// A single synchronous call from the radio worker. No transport borrow
/// spans dispatch, which may itself access the link to transmit a response.
pub(super) struct Worker {
    pub(super) transport: *mut Transport,
    pub(super) owner: *mut c_void,
    pub(super) dispatch: Dispatch,
}

impl Transport {
    fn credits(&mut self, header: Header) {
        self.flow.credit = profile::credit(self.flow.sequence, header.credit);
        self.flow.priority = header.flow;
    }

    fn read_header(&mut self) -> Option<Header> {
        if self.rx.is_null() {
            return None;
        }
        // SAFETY: ready allocated RX bytes. The worker has exclusive
        // access to this buffer until the read completes.
        let rx = unsafe { slice::from_raw_parts_mut(self.rx, RX) };
        let (first, rest) = rx.split_first_chunk_mut::<FIRST>()?;
        let (_, mut bus) = self.split();
        if !bus.read_frame(first) {
            return None;
        }
        // SAFETY: Both the real F2 transfer and hosted bus filled FIRST bytes.
        let first = unsafe { first.assume_init_ref() };
        let tag = u32::from_le_bytes(*first.first_chunk()?);
        if tag == 0 {
            return Some(Header::default());
        }
        let limit = if first[5] & 15 == 0 {
            RX as u32
        } else {
            FRAME_LIMIT
        };
        let Some(header) = profile::header(first, limit)
            .filter(|h| h.channel < AGGREGATE || (h.channel == AGGREGATE && h.descriptor))
        else {
            #[cfg(target_os = "none")]
            // SAFETY: The format takes two 32-bit words from the first read.
            unsafe {
                let sw = u32::from_le_bytes(*first.get(4..)?.first_chunk()?);
                pectin_kernel_iokit::log_words(
                    c"[pectin:wifi] invalid SDPCM header (tag=%08x sw=%08x)\n",
                    &[tag.into(), sw.into()],
                )
            }
            return None;
        };
        let tail = profile::remaining(header.size.into(), limit) as usize;
        if tail != 0 && !bus.read_frame(rest.get_mut(..tail)?) {
            return None;
        }
        self.credits(header);
        Some(header)
    }

    fn read_aggregate(&mut self, glom: &Glom) -> Option<Header> {
        if self.glom.is_null() {
            // SAFETY: The worker retains the allocation until link_close.
            self.glom = unsafe { allocate(GLOM) };
            if self.glom.is_null() {
                return None;
            }
        }
        // SAFETY: The aggregate has its own GLOM-byte allocation, disjoint
        // from the descriptor and the bus state. No delivery is in progress.
        let buffer = unsafe { slice::from_raw_parts_mut(self.glom, GLOM) };
        let transfer = buffer.get_mut(..round_block(glom.bytes) as usize)?;
        if !self.split().1.read_frame(transfer) {
            return None;
        }
        // SAFETY: A successful transfer initialized all bytes of the aggregate.
        let bytes = unsafe { transfer.assume_init_ref() }.get(..glom.bytes as usize)?;
        profile::aggregate(glom, bytes)
    }
}

impl Worker {
    /// # Safety
    /// The caller owns this live controller and its bus throughout delivery.
    /// The class dispatch method borrows frames synchronously and cannot
    /// destroy the controller or replace either receive buffer.
    pub(super) unsafe fn receive(&self) -> Option<Header> {
        // SAFETY: The worker has exclusive controller access until dispatch.
        let transport = unsafe { &mut *self.transport };
        let header = transport.read_header()?;
        if header.size == 0 {
            return Some(header);
        }
        // SAFETY: The header and the requested tail cover header.size.
        let frame = unsafe { slice::from_raw_parts(transport.rx.cast::<u8>(), header.size.into()) };
        if header.channel != AGGREGATE {
            let body = frame.get(header.offset as usize..)?;
            // SAFETY: The class receives only this frame's initialized body.
            unsafe { (self.dispatch)(self.owner, body.into(), header.channel.into()) };
            return Some(header);
        }
        // Unlike ordinary frames, aggregate descriptors begin immediately
        // after the fixed SDPCM header, independently of its offset field.
        let descriptor = frame.get(12..)?;
        let mut glom = Glom {
            segments: [0; 64],
            count: 0,
            bytes: 0,
        };
        if !profile::descriptor(&mut glom, descriptor) {
            #[cfg(target_os = "none")]
            // SAFETY: The format takes one size_t word.
            unsafe {
                pectin_kernel_iokit::log_words(
                    c"[pectin:wifi] invalid SDPCM aggregate descriptor (bytes=%zu)\n",
                    &[descriptor.len() as u64],
                )
            }
            return None;
        }
        let Some(outer) = transport.read_aggregate(&glom) else {
            #[cfg(target_os = "none")]
            // SAFETY: The format consumes two initialized unsigned counts.
            unsafe {
                pectin_kernel_iokit::log_words(
                    c"[pectin:wifi] SDPCM aggregate read or validation failed (bytes=%u frames=%u)\n",
                    &[glom.bytes.into(), glom.count.into()],
                )
            }
            return None;
        };
        transport.credits(outer);
        let aggregate = transport.glom.cast::<u8>();
        let mut start = outer.offset as usize;
        let mut end = 0;
        for &segment in glom.segments.get(..glom.count as usize)? {
            end += usize::from(segment);
            // SAFETY: read_aggregate validated the entire initialized read.
            // Reborrow for one segment only. The allocation stays stationary
            // across dispatch and no other worker can reclaim it.
            let buffer = unsafe { slice::from_raw_parts(aggregate, glom.bytes as usize) };
            let part = buffer.get(start..end)?;
            let sub = profile::subframe(part)?;
            let body = part.get(sub.offset as usize..sub.size as usize)?;
            // SAFETY: Dispatch borrows this subframe until it returns.
            unsafe { (self.dispatch)(self.owner, body.into(), sub.channel.into()) };
            start = end;
        }
        Some(header)
    }
}

// SAFETY: Both callers supply their live class, a disjoint output header
// and the synchronous class method. Nothing retains the owner or callback.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_receive(
    transport: *mut Transport,
    out: &mut Header,
    owner: *mut c_void,
    dispatch: Dispatch,
) -> bool {
    let worker = Worker {
        transport,
        owner,
        dispatch,
    };
    // SAFETY: The worker borrows its controller just for this native call.
    let Some(header) = (unsafe { worker.receive() }) else {
        return false;
    };
    *out = header;
    true
}
