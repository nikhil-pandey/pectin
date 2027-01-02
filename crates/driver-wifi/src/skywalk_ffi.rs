//! Skywalk packet ownership on the native station worker. Only the
//! native Wi-Fi kernel links these imports. See verify_wifi_native_wcl.py.
#![allow(
    unsafe_code,
    reason = "XNU packet and segment access on the owning worker"
)]

use crate::skywalk_packet::{self as packet, Completion, FRAME_MAX, Fragment, Receive, Transmit};
use crate::station_ffi::ByteView;
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr::{self, NonNull};
use core::slice;

type Object = *mut c_void;
type Handle = NonNull<c_void>;

// SAFETY: Signatures from wifi_native_skywalk.cpp at 67c66f0e. A queue
// receives one packet at a time. Pointers to local arrays never escape.
unsafe extern "C" {
    fn kpi_SkywalkPool_allocatePacket(pool: Object, out: *mut Object, flags: u32) -> i32;
    fn kpi_SkywalkPool_deallocatePacket(pool: Object, packet: Object);
    fn kpi_SkywalkPacket_prepare(packet: Object, queue: Object, value: u64, flags: u32) -> i32;
    fn kpi_SkywalkPacket_getPacketBuffers(
        packet: Object,
        buffers: *mut Object,
        capacity: u32,
    ) -> u32;
    fn kpi_SkywalkPacket_getPacketBufferCount(packet: Object) -> u32;
    fn kpi_SkywalkPacket_setDataOffsetAndLength(packet: Object, offset: u16, size: u32) -> i32;
    fn kpi_SkywalkBuffer_getBufferSize(buffer: Object) -> u32;
    fn kpi_SkywalkBuffer_getDataLength(buffer: Object) -> u32;
    fn kpi_SkywalkBuffer_getDataOffset(buffer: Object) -> u16;
    fn kpi_SkywalkBuffer_getMemorySegment(buffer: Object) -> Object;
    fn kpi_SkywalkBuffer_getMemorySegmentOffset(buffer: Object) -> usize;
    fn kpi_SkywalkMemorySegment_getVirtualAddress(segment: Object) -> *mut u8;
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

struct Rx {
    pool: Object,
    queue: Object,
}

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

// SAFETY: The radio lends a readable input and live pool and queue on their
// owning worker. Reject invalid sizes before borrowing any frame bytes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_skywalk_receive(
    pool: Object,
    queue: Object,
    frame: ByteView,
) -> bool {
    if frame.bytes.is_null() || !packet::valid_frame(frame.count) {
        return false;
    }
    // SAFETY: The bounded input remains live through the synchronous copy.
    let data = unsafe { slice::from_raw_parts(frame.bytes, frame.count) };
    packet::receive(&mut Rx { pool, queue }, data)
}

// SAFETY: The worker owns the packet and lends an uninitialized stack frame.
// The radio sends only the returned prefix, and zero means to drop it.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_skywalk_assemble(
    packet: Object,
    frame: &mut [MaybeUninit<u8>; FRAME_MAX],
) -> usize {
    packet::assemble(&Tx { packet }, frame).unwrap_or(0)
}

// SAFETY: The station passes the same live packet and queue, and only
// one of the three checked ControlLink::Tx values.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_skywalk_finish(
    queue: Object,
    packet: Object,
    result: packet::Transmission,
) {
    packet::finish(&mut CompletionQueue { packet, queue }, result);
}
