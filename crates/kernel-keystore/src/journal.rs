//! The little-endian PECTNV01 journal. The locked Rust store owns both copies and the image data.
#![forbid(unsafe_code)]

#[cfg(test)]
mod tests;

#[cfg(not(target_endian = "little"))]
compile_error!("The native EAN journal requires little-endian storage");

pub const PAGE_SIZE: u32 = 4096;
pub(crate) const SLOT_PAGES: u32 = 36;
const SLOT_COUNT: u32 = 6;
pub const MIN_PART_PAGES: u64 = (2 + SLOT_PAGES * SLOT_COUNT) as u64;
pub const MAX_IMAGES: usize = 8;
const VERSION: u32 = 1;

// The five words common to an in-memory Image and a journal entry.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Fields {
    pub key: u32,
    pub slot: u32,
    pub length: u32,
    pub update_count: u32,
    pub data_crc: u32,
}

#[repr(C)]
pub struct MetaEntry {
    pub fields: Fields,
    pub reserved: [u32; 3],
}

#[repr(C)]
pub struct MetaPage {
    pub magic: [u8; 8],
    pub version: u32,
    pub page_size: u32,
    pub generation: u64,
    pub slot_pages: u32,
    pub slot_count: u32,
    pub image_count: u32,
    pub flags: u32,
    pub key_check: [u8; 16],
    pub reserved0: [u8; 16],
    pub entries: [MetaEntry; MAX_IMAGES],
    pub reserved1: [u8; PAGE_SIZE as usize - 72 - 32 * MAX_IMAGES - 4],
    pub crc: u32,
}

/// The storage owner zeroes the allocation and places the board's opaque marker in key_check.
pub fn build_meta(
    page: &mut MetaPage,
    magic: &[u8; 8],
    generation: u64,
    images: impl ExactSizeIterator<Item = Fields>,
    checksum: impl FnOnce(&MetaPage) -> u32,
) {
    page.magic = *magic;
    page.version = VERSION;
    page.page_size = PAGE_SIZE;
    page.generation = generation;
    page.slot_pages = SLOT_PAGES;
    page.slot_count = SLOT_COUNT;
    page.image_count = images.len() as u32;
    for (entry, fields) in page.entries.iter_mut().zip(images) {
        entry.fields = fields;
    }
    page.crc = checksum(page);
}

pub fn meta_valid(
    page: &MetaPage,
    magic: &[u8; 8],
    checksum: impl FnOnce(&MetaPage) -> u32,
) -> bool {
    if page.magic != *magic
        || page.version != VERSION
        || page.page_size != PAGE_SIZE
        || page.slot_pages != SLOT_PAGES
        || page.slot_count != SLOT_COUNT
        || page.image_count as usize > MAX_IMAGES
        || page.generation == 0
        || checksum(page) != page.crc
    {
        return false;
    }
    let mut slots = 0u32;
    for (index, entry) in page
        .entries
        .iter()
        .take(page.image_count as usize)
        .enumerate()
    {
        let fields = &entry.fields;
        if fields.slot >= SLOT_COUNT
            || slots & (1 << fields.slot) != 0
            || fields.length == 0
            || fields.length > SLOT_PAGES * PAGE_SIZE
            || !fields.length.is_multiple_of(PAGE_SIZE)
        {
            return false;
        }
        slots |= 1 << fields.slot;
        if page
            .entries
            .iter()
            .take(index)
            .any(|prev| prev.fields.key == fields.key)
        {
            return false;
        }
    }
    true
}

fn slot_mask(images: impl Iterator<Item = Fields>) -> u32 {
    images.fold(0, |mask, image| mask | 1u32.wrapping_shl(image.slot))
}

#[repr(C)]
pub struct LoadAttempt {
    pub copy: u8,
    pub partial: bool,
    pub discard_newer: bool,
}

#[repr(C)]
pub struct RecoveryPlan {
    pub floor: u64,
    pub slots: [u32; 2],
    pub attempts: [LoadAttempt; 4],
}

/// A zero generation denotes an invalid copy. Try both intact copies before
/// dropping damaged images. On success overwrite a rejected newer copy next,
/// but keep its slots reserved and its generation in the floor.
pub fn recovery(pages: &[MetaPage; 2], generations: [u64; 2], floor: u64) -> RecoveryPlan {
    let slots = |index: usize| {
        let page = &pages[index];
        if generations[index] == 0 {
            return 0;
        }
        slot_mask(
            page.entries
                .iter()
                .take(page.image_count as usize)
                .map(|entry| entry.fields),
        )
    };
    let newest = u8::from(generations[1] > generations[0]);
    let attempt = |copy: u8, partial| LoadAttempt {
        copy,
        partial,
        discard_newer: copy != newest && generations[0] != generations[1],
    };
    RecoveryPlan {
        floor: floor.max(generations[0]).max(generations[1]),
        slots: [slots(0), slots(1)],
        attempts: [
            attempt(newest, false),
            attempt(newest ^ 1, false),
            attempt(newest, true),
            attempt(newest ^ 1, true),
        ],
    }
}

#[repr(C)]
pub struct CommitPlan {
    pub generation: u64,
    pub target: u32,
    pub slots: u32,
}

/// Publish this bookkeeping only after the metadata write and sync both succeed.
pub fn commit(
    images: impl Iterator<Item = Fields>,
    generations: [u64; 2],
    floor: u64,
) -> CommitPlan {
    let newest = floor.max(generations[0]).max(generations[1]);
    CommitPlan {
        generation: newest.wrapping_add(1),
        target: u32::from(generations[0] > generations[1]),
        slots: slot_mask(images),
    }
}

pub fn find_image(images: impl Iterator<Item = Fields>, key: u32) -> Option<(usize, Fields)> {
    images.enumerate().find(|(_, image)| image.key == key)
}

#[repr(u32)]
pub enum WriteStatus {
    Ready,
    BadLength,
    TooLarge,
    NoSpace,
}

#[repr(C)]
pub struct WritePlan {
    pub status: WriteStatus,
    pub position: u32,
    pub slot: u32,
    pub updates: u32,
}

pub fn plan_write(
    images: impl ExactSizeIterator<Item = Fields> + Clone,
    key: u32,
    length: u32,
    reserved: u32,
) -> WritePlan {
    let reject = |status| WritePlan {
        status,
        position: 0,
        slot: 0,
        updates: 0,
    };
    if length == 0 || !length.is_multiple_of(PAGE_SIZE) {
        return reject(WriteStatus::BadLength);
    }
    if length > SLOT_PAGES * PAGE_SIZE {
        return reject(WriteStatus::TooLarge);
    }
    let (position, updates) = match find_image(images.clone(), key) {
        Some((index, image)) => (index, image.update_count.wrapping_add(1)),
        None if images.len() < MAX_IMAGES => (images.len(), 1),
        None => return reject(WriteStatus::NoSpace),
    };
    // A volatile store only holds the RAM images. A persistent store must
    // protect every slot referenced by either journal copy as well.
    let busy = reserved | slot_mask(images);
    let slot = busy.trailing_ones();
    if slot >= SLOT_COUNT {
        return reject(WriteStatus::NoSpace);
    }
    WritePlan {
        status: WriteStatus::Ready,
        position: position as u32,
        slot,
        updates,
    }
}

#[repr(u32)]
pub enum ReadStatus {
    Ready,
    BadLength,
    NotFound,
}

#[repr(C)]
pub struct ReadPlan {
    pub status: ReadStatus,
    pub position: u32,
    pub bytes: u32,
    pub padding: u32,
}

pub fn plan_read(
    images: impl Iterator<Item = Fields>,
    key: u32,
    length: u32,
    direct_buffer: bool,
) -> ReadPlan {
    let reject = |status| ReadPlan {
        status,
        position: 0,
        bytes: 0,
        padding: 0,
    };
    if length == 0 || !length.is_multiple_of(PAGE_SIZE) {
        return reject(ReadStatus::BadLength);
    }
    let Some((position, image)) = find_image(images, key) else {
        return reject(ReadStatus::NotFound);
    };
    let bytes = length.min(image.length);
    ReadPlan {
        status: ReadStatus::Ready,
        position: position as u32,
        bytes,
        // Descriptor writes leave any trailing bytes untouched.
        padding: if direct_buffer { length - bytes } else { 0 },
    }
}

#[repr(u32)]
pub enum SwapStatus {
    Ready,
    Unchanged,
    NotFound,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct KeyChange {
    pub position: i32,
    pub key: u32,
}

#[repr(C)]
pub struct SwapPlan {
    pub status: SwapStatus,
    pub changes: [KeyChange; 2],
}

/// Resolve both positions against the original keys. A one-sided swap renames
/// the existing image, with -1 for the absent partner as in the native lookup.
pub fn plan_swap(images: impl Iterator<Item = Fields> + Clone, a: u32, b: u32) -> SwapPlan {
    if a == b {
        return SwapPlan {
            status: SwapStatus::Unchanged,
            changes: [KeyChange {
                position: -1,
                key: 0,
            }; 2],
        };
    }
    let change = |from, key| KeyChange {
        position: find_image(images.clone(), from).map_or(-1, |(index, _)| index as i32),
        key,
    };
    let changes = [change(a, b), change(b, a)];
    let status = if changes.iter().all(|change| change.position < 0) {
        SwapStatus::NotFound
    } else {
        SwapStatus::Ready
    };
    SwapPlan { status, changes }
}

#[cfg(not(native_nvstore_host))]
pub struct ErasePlan {
    pub remove: bool,
    pub position: u32,
    pub remaining: u32,
}

/// Move the last active image into the hole. Its old index is also the new count.
#[cfg(not(native_nvstore_host))]
pub fn plan_erase(images: impl ExactSizeIterator<Item = Fields>, key: u32) -> ErasePlan {
    let count = images.len() as u32;
    match find_image(images, key) {
        Some((position, _)) => ErasePlan {
            remove: true,
            position: position as u32,
            remaining: count - 1,
        },
        None => ErasePlan {
            remove: false,
            position: 0,
            remaining: count,
        },
    }
}
