//! Ordinary mapped, buffered and raw block I/O from nvme_bcm2712.cpp.
#![forbid(unsafe_code)]

use crate::io::{self, Port};
use crate::pages::{self, Pages};
use crate::queue::{self, Command, Outcome};
use pectin_driver_block::block::{self, Chunk, Progress};
use pectin_platform_pcie::dma;

pub trait Mapping {
    fn segment(&self, offset: u64) -> (u64, u64);
    fn sync(&self, offset: u64, bytes: u64);
    fn store(&self, slot: u32, index: u32, address: u64);
    fn first_entry(&self, slot: u32) -> u64;
    fn publish(&self, slot: u32) -> u64;

    fn build(&self, slot: u32, chunk: Chunk, command: &mut Command) -> bool {
        let mut pages = Pages {
            first: 0,
            count: 0,
            valid: false,
        };
        let mut offset = 0;
        while offset < chunk.bytes {
            let (physical, length) = self.segment(chunk.offset.wrapping_add(offset));
            if physical == 0 {
                return false;
            }
            let remaining = chunk.bytes - offset;
            let length = length.min(remaining);
            pages.valid = false;
            pages = pages.append(
                dma(physical),
                length,
                length == remaining,
                |index, value| self.store(slot, index, value),
            );
            if !pages.valid {
                return false;
            }
            offset += length;
        }
        let address = if pages::uses_list(pages.count) {
            dma(self.publish(slot))
        } else {
            0
        };
        let second = pages::second(pages.count, address, || self.first_entry(slot));
        command.set_pages(pages.first, second);
        true
    }
}

pub struct Request {
    pub first: u64,
    pub count: u64,
    pub sector: u32,
    pub maximum: u32,
    pub write: bool,
}

pub struct Mapped<'a, Q, M> {
    pub port: &'a Q,
    pub mapping: &'a M,
    pub total: u64,
    pub limit: u32,
    pub request: Request,
}

impl<Q: Port, M: Mapping> Mapped<'_, Q, M> {
    fn single(&self, chunk: Chunk) -> bool {
        if !block::raw_range(chunk.lba, chunk.blocks, self.total)
            || chunk.bytes > u64::from(self.limit)
        {
            return false;
        }
        let write = self.request.write;
        let mut command = Command::transfer(write, chunk.lba, chunk.blocks, 0, 0);
        let ok = io::run(&mut command, |command| {
            let slot = self.port.claim(true)?;
            self.mapping.sync(chunk.offset, chunk.bytes);
            if !self.mapping.build(slot, chunk, command) {
                self.port.release(slot, Outcome::NoRetry);
                return None;
            }
            let outcome = io::execute(self.port, slot, command);
            if !write {
                self.mapping.sync(chunk.offset, chunk.bytes);
            }
            self.port.release(slot, outcome);
            Some(outcome)
        });
        if ok {
            self.port.record(write);
        }
        ok
    }

    pub fn issue(&self, copy: Option<impl Fn(u64, u64) -> bool>) -> Progress {
        let r = &self.request;
        if let Some(copy) = copy {
            return block::issue(r.first, r.count, r.sector, r.maximum, |chunk| {
                block::buffered(chunk, r.write, &copy, |chunk| {
                    // The bounce mapping is reused from offset zero for each chunk.
                    self.single(Chunk { offset: 0, ..chunk })
                })
            });
        }
        if r.count <= u64::from(r.maximum) {
            return block::issue(r.first, r.count, r.sector, r.maximum, |chunk| {
                self.single(chunk)
            });
        }
        self.pipeline()
    }

    // Keep the eight private command buffers off the ordinary single-command stack.
    #[inline(never)]
    fn pipeline(&self) -> Progress {
        let r = &self.request;
        let mut progress = Progress::default();
        let mut done = 0;
        // Each submitted entry receives a real outcome before it is read.
        // A nonzero initializer emits a freestanding memcpy using XNU's x18.
        let mut pending = [const { Pending::EMPTY }; 8];
        while done < r.count {
            let mut count = 0;
            let mut remaining = r.count - done;
            let start = done.wrapping_mul(u64::from(r.sector));
            let mut bytes = 0u64;
            for entry in &mut pending {
                if remaining == 0 {
                    break;
                }
                // Wait for the first slot only. A busy controller shortens this batch.
                let Some(slot) = self.port.claim(count == 0) else {
                    break;
                };
                let blocks = remaining.min(u64::from(r.maximum)) as u32;
                entry.slot = slot;
                entry.chunk = Chunk {
                    lba: r.first.wrapping_add(r.count - remaining),
                    offset: start.wrapping_add(bytes),
                    blocks,
                    bytes: u64::from(blocks) * u64::from(r.sector),
                };
                remaining -= u64::from(blocks);
                bytes += entry.chunk.bytes;
                count += 1;
            }
            let Some(batch) = pending.get_mut(..count) else {
                return progress;
            };
            if batch.is_empty() {
                return progress;
            }
            self.mapping.sync(start, bytes);
            for entry in batch.iter_mut() {
                entry.command =
                    Command::transfer(r.write, entry.chunk.lba, entry.chunk.blocks, 0, 0);
                if !self
                    .mapping
                    .build(entry.slot, entry.chunk, &mut entry.command)
                {
                    for reserved in batch {
                        self.port.release(reserved.slot, Outcome::NoRetry);
                    }
                    return progress;
                }
            }
            let commands = batch
                .iter_mut()
                .map(|entry| (entry.slot, &mut entry.command));
            if !io::submit(self.port, commands) {
                for entry in batch {
                    self.port.release(entry.slot, Outcome::OutOfSync);
                }
                return progress;
            }

            let deadline = self.port.deadline();
            for entry in batch.iter_mut() {
                entry.outcome = self.port.wait(entry.slot, deadline);
            }
            if !r.write {
                self.mapping.sync(start, bytes);
            }
            for entry in batch.iter() {
                self.port.release(entry.slot, entry.outcome);
            }
            // Release the entire batch before retrying any read. Count only
            // the contiguous successful prefix, even if later commands finished.
            for entry in batch {
                if entry.outcome == Outcome::Success {
                    self.port.record(r.write);
                } else if !queue::retry(entry.command.word[0], entry.outcome, false)
                    || !self.single(entry.chunk)
                {
                    return progress;
                }
                done += u64::from(entry.chunk.blocks);
                progress.bytes = progress.bytes.wrapping_add(entry.chunk.bytes);
            }
        }
        progress.complete = true;
        progress
    }
}

struct Pending {
    command: Command,
    chunk: Chunk,
    slot: u32,
    outcome: Outcome,
}

impl Pending {
    const EMPTY: Self = Self {
        command: Command { word: [0; 16] },
        chunk: Chunk {
            lba: 0,
            offset: 0,
            blocks: 0,
            bytes: 0,
        },
        slot: 0,
        outcome: Outcome::Success,
    };
}

// The raw path owns the auxiliary DMA page for the entire request.
pub fn raw(r: Request, port: &impl Port, physical: u64, copy: impl Fn(u64, u64)) -> bool {
    block::issue(r.first, r.count, r.sector, r.maximum, |chunk| {
        let ok = block::buffered(
            chunk,
            r.write,
            |offset, bytes| {
                copy(offset, bytes);
                true
            },
            |chunk| {
                let mut command =
                    Command::transfer(r.write, chunk.lba, chunk.blocks, dma(physical), 0);
                io::command(port, &mut command)
            },
        );
        if ok {
            port.record(r.write);
        }
        ok
    })
    .complete
}
