//! Borrow the controller's bounce buffer only between synchronous transfers.

use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::slice;
use pectin_driver_block::gpt::card::{self, BACKUP, Card, PREFIX, Repair, Transfer};
use pectin_driver_block::gpt::{Partitions, SECTOR};

type TransferFn = unsafe extern "C" fn(*mut c_void, u64, u32, bool, *mut u8) -> bool;

struct Controller {
    front: *mut u8,
    capacity: usize,
    initialized: usize,
    context: *mut c_void,
    submit: TransferFn,
}

impl Card for Controller {
    fn transfer(&mut self, request: Transfer) -> bool {
        let (lba, offset, count, read) = match request {
            Transfer::ReadPrefix => (0, 0, PREFIX, true),
            Transfer::ReadBackup(start) => (start, PREFIX, BACKUP, true),
            Transfer::WritePrimary => {
                // The native adapter copies the final sector to LBA 1 before writing.
                if self.initialized < PREFIX + BACKUP {
                    return false;
                }
                (0, 0, 2, false)
            }
        };
        if self.front.is_null() || offset > self.initialized || offset + count > self.capacity {
            return false;
        }
        let data = self.front.wrapping_add(offset * SECTOR);
        // SAFETY: The request fits the locked buffer. No bytes() borrow survives
        // this mutable call. The callback completes all I/O before returning.
        let ok = unsafe { (self.submit)(self.context, lba, count as u32, read, data) };
        if read {
            // A failed backup read still leaves the original prefix available.
            self.initialized = if ok { offset + count } else { offset };
        }
        ok
    }

    fn bytes(&mut self) -> &mut [u8] {
        if self.initialized == 0 {
            return &mut [];
        }
        // SAFETY: Successful reads initialized the contiguous sectors from zero.
        // The exclusive borrow ends before the next transfer or return to C++.
        unsafe { slice::from_raw_parts_mut(self.front, self.initialized * SECTOR) }
    }
}

/// # Safety
/// Hold the controller lock. A non-null front must provide capacity 512-byte
/// sectors, disjoint from the output and optional immutable recorded GUID.
/// The non-throwing callback may access the buffer only during its invocation.
/// Complete DMA and cache maintenance before returning, initialize every byte
/// on successful reads, and preserve sectors outside the requested read.
/// The write callback copies the verified backup header into the primary slot.
// SAFETY: card_layout.hpp lends the stack-local transfer closure and bounce buffer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_storage_inspect(
    front: *mut u8,
    capacity: u32,
    blocks: u64,
    requested: bool,
    outcome: &mut MaybeUninit<Repair>,
    recorded: Option<&[u8; 16]>,
    context: *mut c_void,
    submit: TransferFn,
) -> Partitions {
    let mut controller = Controller {
        front,
        capacity: capacity as usize,
        initialized: 0,
        context,
        submit,
    };
    card::inspect(
        &mut controller,
        blocks,
        requested,
        outcome.write(Repair::None),
        recorded,
    )
}
