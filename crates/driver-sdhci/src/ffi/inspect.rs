//! Borrow the controller's bounce buffer only between synchronous transfers.

use super::bus;
use super::retry;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::slice;
use pectin_driver_block::gpt::card::{self, Card, Repair, Transfer};
use pectin_driver_block::gpt::{Partitions, SECTOR};

const _: () = {
    assert!(size_of::<Repair>() == 4 && align_of::<Repair>() == 4);
    assert!(Repair::None as u32 == 0 && Repair::Refused as u32 == 1);
    assert!(Repair::Failed as u32 == 2 && Repair::Written as u32 == 3);
    assert!(size_of::<Partitions>() == 2 && align_of::<Partitions>() == 1);
    assert!(offset_of!(Partitions, has_apfs) == 0 && offset_of!(Partitions, has_root) == 1);
};

struct Controller<'a> {
    card: &'a bus::Card<'a>,
    front: *mut u8,
    copy_header: unsafe extern "C" fn(*mut u8),
    capacity: usize,
    initialized: usize,
}

impl Card for Controller<'_> {
    fn transfer(&mut self, request: Transfer) -> bool {
        if self.front.is_null() || !request.fits(self.capacity, self.initialized) {
            return false;
        }
        let Transfer {
            lba,
            offset,
            count,
            read,
        } = request;
        let data = self.front.wrapping_add(offset * SECTOR);
        if !read {
            // SAFETY: The full 67-sector snapshot is initialized. Only the
            // verified primary header is copied within this locked buffer.
            unsafe { (self.copy_header)(data) }
        }
        // Never hold a slice across transfer or nested speed verification.
        // The backup starts past the base address, so it still uses PIO.
        let ok = retry::Transfer::new(self.card, lba, count as u32, read, data).run();
        if read {
            // A failed backup read still leaves the prefix initialized.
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
/// Hold the slot lock and satisfy the same mapping and callback obligations
/// as pectin_sdhci_issue. A non-null bounce buffer covers capacity sectors,
/// disjoint from the output and optional immutable recorded GUID. Successful
/// reads must initialize every requested byte. Complete DMA and cache
/// maintenance before returning control to the partition parser. The
/// non-throwing copy callback moves the verified header from sector 66 to
/// sector 1, touching no other bytes and retaining no pointer.
// SAFETY: The native slot retains the card and buffer through the final reread.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_inspect(
    card: &bus::Card<'_>,
    capacity: u32,
    blocks: u64,
    requested: bool,
    outcome: &mut MaybeUninit<Repair>,
    recorded: Option<&[u8; 16]>,
    copy_header: unsafe extern "C" fn(*mut u8),
) -> Partitions {
    let mut controller = Controller {
        card,
        front: card.bounce(),
        copy_header,
        capacity: capacity as usize,
        initialized: 0,
    };
    card::inspect(
        &mut controller,
        blocks,
        requested,
        outcome.write(Repair::None),
        recorded,
    )
}
