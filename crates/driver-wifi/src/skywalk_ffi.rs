//! Skywalk packet ownership on the native station worker. Only the
//! native Wi-Fi kernel links these imports. See verify_wifi_native_wcl.py.
#![allow(
    unsafe_code,
    reason = "XNU packet and segment access on the owning worker"
)]

use crate::boot_ffi::{kpi_IOLockLock, kpi_IOLockUnlock};
use crate::link::Tx as RadioResult;
use crate::link_ffi::Transport;
use crate::skywalk::queues::{Ring, Rings};
#[cfg(not(feature = "debug-station"))]
use crate::skywalk_packet::Receive;
use crate::skywalk_packet::{self as packet, Completion, FRAME_MAX, Fragment, Transmit};
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::mem::offset_of;
#[cfg(not(feature = "debug-station"))]
use core::ptr;
use core::ptr::NonNull;
use core::slice;
use core::sync::atomic::{AtomicU64, Ordering};

type Object = *mut c_void;
type Handle = NonNull<c_void>;

// SAFETY: Signatures from wifi_native_skywalk.cpp at 67c66f0e. A queue
// receives one packet at a time. Pointers to local arrays never escape.
unsafe extern "C" {
    #[cfg(not(feature = "debug-station"))]
    fn kpi_SkywalkPool_allocatePacket(pool: Object, out: *mut Object, flags: u32) -> i32;
    #[cfg(not(feature = "debug-station"))]
    fn kpi_SkywalkPool_deallocatePacket(pool: Object, packet: Object);
    #[cfg(not(feature = "debug-station"))]
    fn kpi_SkywalkPacket_prepare(packet: Object, queue: Object, value: u64, flags: u32) -> i32;
    fn kpi_SkywalkPacket_getPacketBuffers(
        packet: Object,
        buffers: *mut Object,
        capacity: u32,
    ) -> u32;
    fn kpi_SkywalkPacket_getPacketBufferCount(packet: Object) -> u32;
    #[cfg(not(feature = "debug-station"))]
    fn kpi_SkywalkPacket_setDataOffsetAndLength(packet: Object, offset: u16, size: u32) -> i32;
    fn kpi_SkywalkBuffer_getBufferSize(buffer: Object) -> u32;
    fn kpi_SkywalkBuffer_getDataLength(buffer: Object) -> u32;
    fn kpi_SkywalkBuffer_getDataOffset(buffer: Object) -> u16;
    fn kpi_SkywalkBuffer_getMemorySegment(buffer: Object) -> Object;
    fn kpi_SkywalkBuffer_getMemorySegmentOffset(buffer: Object) -> usize;
    fn kpi_SkywalkMemorySegment_getVirtualAddress(segment: Object) -> *mut u8;
    #[cfg(not(feature = "debug-station"))]
    fn kpi_SkywalkRxQueue_enqueuePackets(
        queue: Object,
        packets: *const Object,
        count: u32,
        flags: u32,
    ) -> i32;
    fn kpi_SkywalkTxQueue_enqueuePackets(
        queue: Object,
        packets: *const Object,
        count: u32,
        flags: u32,
    ) -> i32;
    fn kpi_SkywalkTxQueue_completePackets(queue: Object, packets: *mut Object, count: u32);
}

unsafe fn address(buffer: Handle) -> Option<*mut u8> {
    // SAFETY: The packet retains the buffer and segment while owned by the
    // worker. Skywalk supplies the segment-relative start of its capacity.
    unsafe {
        let segment = NonNull::new(kpi_SkywalkBuffer_getMemorySegment(buffer.as_ptr()))?;
        let base = NonNull::new(kpi_SkywalkMemorySegment_getVirtualAddress(segment.as_ptr()))?;
        let offset = kpi_SkywalkBuffer_getMemorySegmentOffset(buffer.as_ptr());
        Some(base.as_ptr().wrapping_add(offset))
    }
}

#[cfg(not(feature = "debug-station"))]
struct Rx {
    pool: Object,
    queue: Object,
}

#[cfg(not(feature = "debug-station"))]
impl Receive for Rx {
    type Packet = Handle;
    type Buffer = Handle;

    fn allocate(&mut self, flags: u32) -> Option<Handle> {
        let mut value = ptr::null_mut();
        // SAFETY: The registered pool owns any returned packet. The local
        // slot is initialized even if the allocation fails.
        if unsafe { kpi_SkywalkPool_allocatePacket(self.pool, &raw mut value, flags) } != 0 {
            return None;
        }
        NonNull::new(value)
    }

    fn prepare(&mut self, packet: Handle) -> Option<Handle> {
        let mut buffer = ptr::null_mut();
        // SAFETY: Receive supplies the allocated packet, requesting one
        // buffer and providing exactly one writable pointer slot.
        unsafe {
            if kpi_SkywalkPacket_prepare(packet.as_ptr(), ptr::null_mut(), 0, 0) != 0
                || kpi_SkywalkPacket_getPacketBuffers(packet.as_ptr(), &raw mut buffer, 1) != 1
            {
                return None;
            }
        }
        NonNull::new(buffer)
    }

    fn capacity(&self, buffer: Handle) -> u32 {
        // SAFETY: The prepared packet retains its first buffer.
        unsafe { kpi_SkywalkBuffer_getBufferSize(buffer.as_ptr()) }
    }

    fn fill(&mut self, packet: Handle, buffer: Handle, offset: u16, frame: &[u8]) -> bool {
        // SAFETY: receive checked this buffer's capacity. Its entire data
        // area is writable and separate from the station's borrowed frame.
        unsafe {
            let Some(target) = address(buffer) else {
                return false;
            };
            if kpi_SkywalkPacket_setDataOffsetAndLength(packet.as_ptr(), offset, frame.len() as u32)
                != 0
            {
                return false;
            }
            // Keep the original byte loop out of the target memcpy helper.
            for (i, byte) in frame.iter().enumerate() {
                target.add(i).write_volatile(*byte);
            }
        }
        true
    }

    fn enqueue(&mut self, packet: Handle, flags: u32) -> bool {
        // SAFETY: Success transfers this packet to the RX completion queue.
        unsafe { kpi_SkywalkRxQueue_enqueuePackets(self.queue, &packet.as_ptr(), 1, flags) == 0 }
    }

    fn recycle(&mut self, packet: Handle) {
        // SAFETY: Only allocation success without ownership transfer reaches this path.
        unsafe { kpi_SkywalkPool_deallocatePacket(self.pool, packet.as_ptr()) }
    }
}

struct Tx {
    packet: Object,
}

impl Transmit for Tx {
    type Buffer = Handle;

    fn count(&self) -> u32 {
        // SAFETY: The selected ring retains the packet until completion.
        unsafe { kpi_SkywalkPacket_getPacketBufferCount(self.packet) }
    }

    fn buffers(&self, out: &mut [Option<Handle>]) -> bool {
        let count = out.len() as u32;
        // SAFETY: Option<NonNull<c_void>> has the nullable pointer ABI.
        // The packet fills at most eight disjoint pointer slots.
        unsafe {
            kpi_SkywalkPacket_getPacketBuffers(self.packet, out.as_mut_ptr().cast(), count) == count
        }
    }

    fn fragment(&self, buffer: Handle) -> Fragment {
        let b = buffer.as_ptr();
        // SAFETY: The submitted packet owns the buffer for this entire copy.
        unsafe {
            Fragment {
                length: kpi_SkywalkBuffer_getDataLength(b),
                offset: kpi_SkywalkBuffer_getDataOffset(b),
                capacity: kpi_SkywalkBuffer_getBufferSize(b),
            }
        }
    }

    fn read(&self, buffer: Handle, offset: u16, bytes: &mut [MaybeUninit<u8>]) -> bool {
        // SAFETY: assemble checks offset and length against the retained
        // buffer's capacity. Its data is initialized and disjoint from the
        // stack frame. Only populated bytes are passed to the radio.
        unsafe {
            let Some(source) = address(buffer) else {
                return false;
            };
            let start = source.add(offset as usize);
            for (index, byte) in bytes.iter_mut().enumerate() {
                byte.write(start.add(index).read_volatile());
            }
        }
        true
    }
}

struct CompletionQueue {
    queue: Object,
    packet: Object,
}

impl Completion for CompletionQueue {
    fn enqueue(&mut self, flags: u32) -> bool {
        // SAFETY: The worker owns this packet until a successful enqueue.
        unsafe { kpi_SkywalkTxQueue_enqueuePackets(self.queue, &self.packet, 1, flags) == 0 }
    }

    fn complete(&mut self) {
        // SAFETY: Only a failed enqueue leaves a packet for direct completion.
        unsafe { kpi_SkywalkTxQueue_completePackets(self.queue, &raw mut self.packet, 1) }
    }
}

/// # Safety
/// The radio worker holds the registered pool and completion queue
/// through the synchronous frame copy and ownership transfer.
#[cfg(not(feature = "debug-station"))]
pub(crate) unsafe fn receive(pool: Object, queue: Object, frame: &[u8]) -> bool {
    packet::receive(&mut Rx { pool, queue }, frame)
}

// SAFETY: The Skywalk submission callback holds the endpoint lock and
// lends count initialized packet handles. Accepted slots remain owned by
// the ring until the worker completes transmission.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_skywalk_submit(
    ring: &mut Ring,
    packets: *const Object,
    count: u32,
) -> u32 {
    // SAFETY: The native callback rejected null, empty and unknown queues.
    ring.submit(unsafe { slice::from_raw_parts(packets, count as usize) })
}

// This record is fixed for each radio initialization. Registration
// populates the completion slot before the first worker dispatch.
#[repr(C)]
pub(crate) struct Service {
    lock: Object,
    queue: *const Object,
    rings: *mut Rings,
    sent: *mut u64,
    published: *mut u64,
}

const _: () = {
    assert!(size_of::<Service>() == 40 && align_of::<Service>() == 8);
    assert!(offset_of!(Service, lock) == 0 && offset_of!(Service, queue) == 8);
    assert!(offset_of!(Service, rings) == 16 && offset_of!(Service, sent) == 24);
    assert!(offset_of!(Service, published) == 32);
    assert!(size_of::<AtomicU64>() == 8 && align_of::<AtomicU64>() == 8);
};

impl Service {
    fn locked<T>(&self, action: impl FnOnce(&mut Rings) -> T) -> T {
        // SAFETY: The registry uses the same IOLock around submission.
        // The ring borrow ends before unlock, SDIO and completion calls.
        unsafe {
            kpi_IOLockLock(self.lock);
            let value = action(&mut *self.rings);
            kpi_IOLockUnlock(self.lock);
            value
        }
    }

    fn record_send(&self) {
        // SAFETY: Only this worker accesses sent. The registry reads the
        // aligned published word using a relaxed atomic load. Neither
        // side uses this statistic to synchronize other station state.
        unsafe {
            let count = self.sent.read().wrapping_add(1);
            self.sent.write(count);
            AtomicU64::from_ptr(self.published).store(count, Ordering::Relaxed);
        }
    }

    /// Drain one bounded worker pass from wifi_native_boot.cpp at 284415f8.
    /// The head stays in its ring through copy, send and completion. Only
    /// this worker can pop it. A concurrent producer appends at the tail.
    pub(crate) fn drain(&self, transport: &mut Transport, phase: u8) -> u8 {
        const IDLE: u8 = 0;
        const MORE: u8 = 1;
        const RETRY: u8 = 2;
        // SAFETY: The station owns a permanent queue slot. A null value
        // before successful registration leaves the rings untouched.
        let queue = unsafe { self.queue.read() };
        if queue.is_null() {
            return IDLE;
        }
        let mut more = false;
        for _ in 0..64 {
            let front = self.locked(|rings| {
                // A disconnected station drops packets regardless of flow.
                let front = rings.next(true, |category| phase == 3 && transport.blocked(category));
                more = rings.waiting();
                front
            });
            let Some((category, packet)) = front else {
                return if more { RETRY } else { IDLE };
            };
            let mut frame = [MaybeUninit::uninit(); FRAME_MAX];
            let result = if let Some(count) = packet::assemble(&Tx { packet }, &mut frame)
                && let Some(bytes) = frame.get(..count)
            {
                // SAFETY: assemble wrote every byte in the accepted prefix.
                let bytes = unsafe { bytes.assume_init_ref() };
                match transport.send(phase, bytes, category as u8) {
                    RadioResult::Sent => packet::Transmission::Sent,
                    RadioResult::Blocked => packet::Transmission::Retry,
                    RadioResult::Failed => packet::Transmission::Dropped,
                }
            } else {
                packet::Transmission::Dropped
            };
            packet::finish(&mut CompletionQueue { queue, packet }, result);
            match result {
                packet::Transmission::Retry => return RETRY,
                packet::Transmission::Sent => self.record_send(),
                packet::Transmission::Dropped => {}
            }
            more = self.locked(|rings| {
                rings.pop(category);
                rings.waiting()
            });
        }
        if more { MORE } else { IDLE }
    }
}
