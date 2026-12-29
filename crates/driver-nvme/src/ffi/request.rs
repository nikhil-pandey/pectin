//! Mapped descriptor and raw auxiliary page adapters from nvme_bcm2712.cpp.
use super::io::Queue;
use crate::pages::LIST_CAPACITY;
use crate::request::{self, Mapped, Mapping, Request};
use core::ffi::c_void;
use core::mem::offset_of;
use pectin_driver_block::block::Progress;

#[repr(C)]
pub(super) struct Buffer {
    descriptor: *mut c_void,
    mapping: *const c_void,
    list: *mut u64,
    physical: u64,
    total: u64,
    pub(super) sector: u32,
    pub(super) limit: u32,
    segment: unsafe extern "C" fn(*mut c_void, u64, &mut u64) -> u64,
    sync: unsafe extern "C" fn(*const c_void, u64, u64),
    barrier: unsafe extern "C" fn(),
    context: *const c_void,
    copy: Option<unsafe extern "C" fn(*const c_void, u64, u64) -> bool>,
}

const _: () = {
    assert!(size_of::<Buffer>() == 88 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, descriptor) == 0 && offset_of!(Buffer, mapping) == 8);
    assert!(offset_of!(Buffer, list) == 16 && offset_of!(Buffer, physical) == 24);
    assert!(offset_of!(Buffer, total) == 32 && offset_of!(Buffer, sector) == 40);
    assert!(offset_of!(Buffer, limit) == 44 && offset_of!(Buffer, segment) == 48);
    assert!(offset_of!(Buffer, sync) == 56 && offset_of!(Buffer, barrier) == 64);
    assert!(offset_of!(Buffer, context) == 72 && offset_of!(Buffer, copy) == 80);
    assert!(size_of::<Progress>() == 16 && align_of::<Progress>() == 8);
    assert!(offset_of!(Progress, bytes) == 0 && offset_of!(Progress, complete) == 8);
};

impl Mapping for Buffer {
    fn segment(&self, offset: u64) -> (u64, u64) {
        let mut length = 0;
        // SAFETY: The owner retains the descriptor, dispatches through its
        // own getPhysicalSegment method and fills only the borrowed length.
        let physical = unsafe { (self.segment)(self.descriptor, offset, &mut length) };
        (physical, length)
    }

    fn sync(&self, offset: u64, bytes: u64) {
        // SAFETY: The ordinary mapping bounds the range. Polled I/O checks
        // its whole range before the first chunk and retains the mapping.
        unsafe { (self.sync)(self.mapping, offset, bytes) }
    }

    fn store(&self, slot: u32, index: u32, address: u64) {
        let word = slot * LIST_CAPACITY + index;
        // SAFETY: A claim bounds slot to 0..32. The poller uses slot zero.
        // Pages::append bounds index to 0..512. Each aligned, uncached PRP
        // page is written before its submission barrier and doorbell.
        unsafe { self.list.add(word as usize).write_volatile(address) };
    }

    fn first_entry(&self, slot: u32) -> u64 {
        // SAFETY: The two-page case just initialized the first entry of the
        // claimed slot. No command has been submitted against it yet.
        unsafe {
            self.list
                .add((slot * LIST_CAPACITY) as usize)
                .read_volatile()
        }
    }

    fn publish(&self, slot: u32) -> u64 {
        // SAFETY: The page is fully initialized up to the requested count.
        // The native store barrier orders list writes before submission.
        unsafe { (self.barrier)() };
        self.physical
            .wrapping_add(u64::from(slot) * u64::from(crate::pages::PAGE_SIZE))
    }
}

/// # Safety
/// Meet pectin_nvme_synchronize's queue contract. Retain the descriptor,
/// mapping, immutable callbacks and the 32 page-aligned PRP lists throughout
/// the request. Each claim grants CPU access to that slot's list until the
/// doorbell. The native owner must synchronize DMA before list reuse. Supply
/// the verified drive geometry and admitted transfer range. For buffered I/O,
/// keep the prepared bounce mapping and paired copy context live through all
/// chunks. No callback may throw, retain arguments or mutate the table.
// SAFETY: mapped_io owns these stack records through the synchronous request.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_request(
    queue: Queue<'_>,
    buffer: &Buffer,
    first: u64,
    count: u64,
    maximum: u32,
    write: bool,
) -> Progress {
    if maximum == 0 || buffer.sector == 0 {
        return Progress::default();
    }
    let request = Request {
        first,
        count,
        sector: buffer.sector,
        maximum,
        write,
    };
    let mapped = Mapped {
        port: &queue,
        mapping: buffer,
        total: buffer.total,
        limit: buffer.limit,
        request,
    };
    mapped.issue(buffer.copy.map(|copy| {
        // SAFETY: block::issue bounds each copy to the remaining request and
        // the bounce allocation. No pointer to either crosses into Rust.
        move |offset, bytes| unsafe { copy(buffer.context, offset, bytes) }
    }))
}

/// # Safety
/// Meet pectin_nvme_synchronize's queue contract. Supply a verified nonzero
/// sector size, page-sized transfer limit and admitted request. Retain exclusive
/// ownership of the auxiliary page and the paired native copy context until
/// return. The callback must copy synchronously in the requested direction
/// with its DMA barrier and must not throw.
// SAFETY: raw_io_nvme reserves the shared page before entering this function.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_raw(
    queue: Queue<'_>,
    first: u64,
    count: u32,
    sector: u32,
    maximum: u32,
    write: bool,
    physical: u64,
    context: *mut c_void,
    copy: unsafe extern "C" fn(*mut c_void, u64, u64),
) -> bool {
    let request = Request {
        first,
        count: u64::from(count),
        sector,
        maximum,
        write,
    };
    request::raw(request, &queue, physical, |offset, bytes| {
        // SAFETY: The admitted request fits the native buffer, and each
        // chunk is limited to the size of the reserved auxiliary DMA page.
        unsafe { copy(context, offset, bytes) }
    })
}
