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

struct Controller<F> {
    issue: F,
    front: *mut u8,
    capacity: usize,
    initialized: usize,
}

impl<F: FnMut(u64, u32, bool, *mut u8) -> bool> Card for Controller<F> {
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
        // Never hold a slice across transfer or nested speed verification.
        let ok = (self.issue)(lba, count as u32, read, data);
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
        issue: |lba, count, read: bool, data| {
            if !read {
                // SAFETY: The full 67-sector snapshot is initialized. Only the
                // verified primary header is copied within this locked buffer.
                unsafe { copy_header(data) }
            }
            // The backup starts past the base address, so it still uses PIO.
            retry::Transfer::new(card, lba, count, read, data).run()
        },
        front: card.bounce(),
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

/// The startup fixture uses the same capacity and initialized-sector checks
/// as the live slot. Only the synchronous PIO endpoint differs.
#[cfg(native_bootdev_host)]
pub(crate) fn inspect_prefix(
    work: &mut [u8; card::PREFIX * SECTOR],
    recorded: Option<&[u8; 16]>,
    mut issue: impl FnMut(&mut [u8; card::PREFIX * SECTOR]) -> bool,
) -> Partitions {
    let front = work.as_mut_ptr();
    let mut controller = Controller {
        issue: |lba, count, read: bool, data: *mut u8| {
            if lba != 0 || count != card::PREFIX as u32 || !read || data != front {
                std::process::abort();
            }
            // SAFETY: This request covers the entire initialized scratch array
            // and no borrow of its contents spans an issue call.
            let bytes = unsafe { &mut *data.cast::<[u8; card::PREFIX * SECTOR]>() };
            issue(bytes)
        },
        front,
        capacity: card::PREFIX,
        initialized: 0,
    };
    let mut outcome = Repair::None;
    let disk = card::inspect(&mut controller, 128, false, &mut outcome, recorded);
    if !matches!(outcome, Repair::None) {
        std::process::abort();
    }
    disk
}
