//! DMA pages and queue programming from drivers/ethernet/{queue_memory.hpp,
//! eth_rp1_macb.cpp} at c9a3b77. IOKit descriptors remain native-owned.
#![forbid(unsafe_code)]

use super::{DESCRIPTOR_BYTES, RX_OWNED, RX_WRAP, Receive, TX_OWNED, TX_WRAP, idle, receive};

const LINEAR: u32 = 3;
const PAGE_COUNT: u32 = 4;

pub trait Pages {
    fn allocate(&self, index: u32, uncached: bool) -> bool;
    fn prepare(&self, index: u32, uncached: bool) -> bool;
}

pub fn allocate_pages(pages: &impl Pages) -> bool {
    // Finish each phase even after a failure. Never prepare a partial set.
    let mut complete = true;
    for index in 0..PAGE_COUNT {
        complete &= pages.allocate(index, index != LINEAR);
    }
    if !complete {
        return false;
    }
    for index in 0..PAGE_COUNT {
        complete &= pages.prepare(index, index != LINEAR);
    }
    complete
}

pub trait Rings {
    fn park(&self, rx_low: u32, tx_status: u32);
    fn reset_tx(&self, slot: u32, status: u32);
    fn finish_tx(&self);
    fn allocate_rx(&self, slot: u32) -> u64;
    fn arm_rx(&self, slot: u32, words: Receive);
}

pub fn initialize(rings: &impl Rings, rx_mask: u32, tx_mask: u32) -> bool {
    rings.park(RX_OWNED | RX_WRAP, TX_OWNED | TX_WRAP);
    for slot in 0..=tx_mask {
        rings.reset_tx(slot, idle(slot, tx_mask));
    }
    rings.finish_tx();
    for slot in 0..=rx_mask {
        // The allocator rejects a zero physical address before mapping.
        let address = rings.allocate_rx(slot);
        if address == 0 {
            return false;
        }
        rings.arm_rx(slot, receive(address, slot, rx_mask));
    }
    true
}

pub trait Registers {
    fn configure(&self, pipeline: u32, dma: u32);
    fn write(&self, offset: u32, value: u32);
}

pub fn program(
    port: &impl Registers,
    rx: u64,
    tx: u64,
    parked: u64,
    dcfg6: u32,
    buffer_bytes: u32,
) -> u32 {
    // Program the line-rate AXI pipeline, burst length, packet buffers,
    // checksum offload and supported DMA width before any queue base.
    let mut dma = 16 | (3 << 8) | (1 << 10) | (1 << 11) | ((buffer_bytes / 64) << 16);
    if dcfg6 & (1 << 23) != 0 {
        dma |= 1 << 30;
    }
    port.configure(0x0001_0808, dma);

    // Queue zero has independent high words. DCFG6 bits 1..7 select
    // unused priority queues sharing one pair of parked descriptors.
    port.write(0x18, rx as u32);
    port.write(0x4d4, (rx >> 32) as u32);
    port.write(0x1c, tx as u32);
    port.write(0x4c8, (tx >> 32) as u32);
    for index in 0..7 {
        if dcfg6 & (2 << index) == 0 {
            continue;
        }
        let offset = index * 4;
        port.write(0x480 + offset, parked as u32);
        port.write(
            0x440 + offset,
            (parked as u32).wrapping_add(DESCRIPTOR_BYTES),
        );
        port.write(0x620 + offset, u32::MAX);
    }
    dma
}
