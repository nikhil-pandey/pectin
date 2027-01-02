//! Skywalk RX ownership and TX assembly from wifi_native_skywalk.cpp at 67c66f0e.
#![forbid(unsafe_code)]

use core::mem::MaybeUninit;

pub const FRAME_MAX: usize = 1514;
pub const FRAGMENTS: usize = 8;

pub fn valid_frame(bytes: usize) -> bool {
    (14..=FRAME_MAX).contains(&bytes)
}

#[cfg(any(test, not(feature = "debug-station")))]
pub trait Receive {
    type Packet: Copy;
    type Buffer: Copy;

    fn allocate(&mut self, flags: u32) -> Option<Self::Packet>;
    fn prepare(&mut self, packet: Self::Packet) -> Option<Self::Buffer>;
    fn capacity(&self, buffer: Self::Buffer) -> u32;
    fn fill(
        &mut self,
        packet: Self::Packet,
        buffer: Self::Buffer,
        offset: u16,
        frame: &[u8],
    ) -> bool;
    fn enqueue(&mut self, packet: Self::Packet, flags: u32) -> bool;
    fn recycle(&mut self, packet: Self::Packet);
}

/// A successful enqueue transfers ownership. Every other path after
/// allocation returns exactly one packet to the same pool.
#[cfg(any(test, not(feature = "debug-station")))]
pub fn receive(pool: &mut impl Receive, frame: &[u8]) -> bool {
    if !valid_frame(frame.len()) {
        return false;
    }
    let Some(packet) = pool.allocate(0) else {
        return false;
    };
    if let Some(buffer) = pool.prepare(packet)
        && frame.len() <= pool.capacity(buffer) as usize
        && pool.fill(packet, buffer, 0, frame)
        && pool.enqueue(packet, 0)
    {
        return true;
    }
    pool.recycle(packet);
    false
}

pub struct Fragment {
    pub length: u32,
    pub offset: u16,
    pub capacity: u32,
}

pub trait Transmit {
    type Buffer: Copy;

    fn count(&self) -> u32;
    fn buffers(&self, out: &mut [Option<Self::Buffer>]) -> bool;
    fn fragment(&self, buffer: Self::Buffer) -> Fragment;
    fn read(&self, buffer: Self::Buffer, offset: u16, bytes: &mut [MaybeUninit<u8>]) -> bool;
}

pub trait Completion {
    fn enqueue(&mut self, flags: u32) -> bool;
    fn complete(&mut self);
}

pub fn assemble(packet: &impl Transmit, frame: &mut [MaybeUninit<u8>; FRAME_MAX]) -> Option<usize> {
    let count = packet.count() as usize;
    if count == 0 {
        return None;
    }
    let mut slots = [None; FRAGMENTS];
    let buffers = slots.get_mut(..count)?;
    if !packet.buffers(buffers) {
        return None;
    }
    let mut copied = 0;
    for &slot in buffers.iter() {
        let buffer = slot?;
        let Fragment {
            length,
            offset,
            capacity,
        } = packet.fragment(buffer);
        if length > capacity.checked_sub(u32::from(offset))? {
            return None;
        }
        let target = frame.get_mut(copied..)?.get_mut(..length as usize)?;
        if !target.is_empty() && !packet.read(buffer, offset, target) {
            return None;
        }
        copied += target.len();
    }
    valid_frame(copied).then_some(copied)
}

#[repr(u8)]
#[derive(Debug, PartialEq, Eq, Clone, Copy)]
pub enum Transmission {
    Sent,
    Retry,
    Dropped,
}

const _: () = {
    assert!(Transmission::Sent as u8 == 0);
    assert!(Transmission::Retry as u8 == 1);
    assert!(Transmission::Dropped as u8 == 2);
};

/// The station sends the assembled frame between these two operations.
/// A blocked radio keeps its packet in the current ring for the next pass.
pub fn finish(packet: &mut impl Completion, result: Transmission) {
    if result != Transmission::Retry && !packet.enqueue(0) {
        packet.complete();
    }
}
