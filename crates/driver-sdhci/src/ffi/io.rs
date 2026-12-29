//! Submit each SD chunk to the locked controller. The native driver owns
//! descriptor access, mapping lifetime, liveness checks and byte copies.

use super::bus::Card;
use super::retry::Transfer;
use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};
use pectin_driver_block::block::{self, Chunk, Path, Progress, Segment};

#[repr(C)]
pub struct Io {
    context: *mut c_void,
    cache: *mut c_void,
    live: unsafe extern "C" fn(*mut c_void) -> bool,
    segment: Option<unsafe extern "C" fn(*mut c_void, u64, &mut u64) -> u64>,
    copy: unsafe extern "C" fn(*mut c_void, u64, u64) -> bool,
}

const _: () = {
    assert!(size_of::<Progress>() == 16 && align_of::<Progress>() == 8);
    assert!(offset_of!(Progress, bytes) == 0 && offset_of!(Progress, complete) == 8);
    assert!(size_of::<Io>() == 40 && align_of::<Io>() == 8);
    assert!(offset_of!(Io, context) == 0 && offset_of!(Io, cache) == 8);
    assert!(offset_of!(Io, live) == 16 && offset_of!(Io, segment) == 24);
    assert!(offset_of!(Io, copy) == 32);
};

struct Controller<'a> {
    card: &'a Card<'a>,
    io: &'a Io,
    write: bool,
}

impl block::Scatter for Controller<'_> {
    fn path(&self) -> Path {
        // SAFETY: The caller holds the lock and retains the instance or
        // attachment generation through the final chunk.
        if !unsafe { (self.io.live)(self.io.context) } {
            Path::Offline
        } else if self.io.cache.is_null() {
            Path::Buffered
        } else {
            Path::Direct
        }
    }

    fn segment(&self, offset: u64) -> (u64, u64) {
        let Some(segment) = self.io.segment else {
            return (0, 0);
        };
        let mut length = 0;
        // SAFETY: Only a live mapped descriptor supplies this callback.
        // It fills at most one length and retains no pointer.
        let address = unsafe { segment(self.io.context, offset, &mut length) };
        (address, length)
    }

    fn submit(&self, chunk: Chunk, segments: &[Segment]) -> bool {
        // The segment walker has covered this chunk. The direct attempt
        // borrows its runs through its final cache operation and never uses
        // a PIO buffer. A failed attempt returns before a buffered retry.
        let cache = self.io.cache.wrapping_byte_add(chunk.offset as usize);
        Transfer::new(
            self.card,
            chunk.lba,
            chunk.blocks,
            !self.write,
            core::ptr::null_mut(),
        )
        .direct(segments, cache)
    }
}

/// # Safety
/// Hold the slot lock. Retain the paired, immutable controller tables,
/// their contexts and the aligned bounce buffer throughout all calls.
/// Keep every callback synchronous and non-throwing. For ADMA the slot
/// lends initialized segments and an aligned descriptor table with exclusive
/// CPU access between the inhibit wait and cache clean. Keep the data
/// mapped through DMA. PIO borrows one block at a time. Retain the I/O
/// request and its mapping through all chunks and any recovery. A non-null
/// cache base covers count sectors and requires a segment callback.
/// Copy only within the current chunk and retain no borrowed data.
/// The raw path instead supplies one disjoint source or destination.
// SAFETY: sdhci_bcm2712.cpp releases its mapping and lock after the final chunk.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_issue(
    card: &Card<'_>,
    first: u64,
    count: u64,
    maximum: u32,
    write: bool,
    io: &Io,
) -> Progress {
    let controller = Controller { card, io, write };
    block::issue(first, count, 512, maximum, |chunk| {
        block::transfer(
            chunk,
            write,
            &controller,
            // SAFETY: Only an admitted chunk is copied. The slot owns the
            // bounce buffer and the caller retains its original I/O range.
            |offset, bytes| unsafe { (io.copy)(io.context, offset, bytes) },
            |chunk| Transfer::new(card, chunk.lba, chunk.blocks, !write, card.bounce()).run(),
        )
    })
}
