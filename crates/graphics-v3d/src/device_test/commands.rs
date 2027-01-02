//! Write whole packets into a bounded list. A failed reservation keeps
//! the old cursor so that later, smaller writes can still succeed.
use std::{vec, vec::Vec};

pub(crate) struct List {
    pub bytes: Vec<u8>,
    pub offset: usize,
    pub failed: bool,
    pub limit: usize,
}

impl List {
    pub fn new(capacity: usize, limit: usize, sentinel: u8) -> Self {
        assert!(limit <= capacity);
        Self {
            bytes: vec![sentinel; capacity],
            limit,
            offset: 0,
            failed: false,
        }
    }

    pub fn write(&mut self, packet: &[u8]) {
        let end = self.offset + packet.len();
        if end > self.limit {
            self.failed = true;
            return;
        }
        self.bytes[self.offset..end].copy_from_slice(packet);
        self.offset = end;
    }

    pub fn align(&mut self, alignment: usize) -> u32 {
        let padding = self.offset.next_multiple_of(alignment) - self.offset;
        self.write(&[0; 32][..padding]);
        self.offset as u32
    }
}
