//! Persistent EAN journal ownership from kernel/runtime/nvstore_ean.cpp at
//! 764e1c99. Every entry is serialized by the existing service IO lock.

mod disk;
mod io;
#[cfg(not(native_nvstore_host))]
mod provider;
mod recovery;
mod registry;
mod transaction;

#[cfg(not(target_os = "none"))]
use super::host_log::log;
use crate::journal::{self, Fields, MAX_IMAGES, MetaPage, PAGE_SIZE, SLOT_PAGES};
use core::ffi::c_char;
use io::{Descriptor, Io};
#[cfg(target_os = "none")]
use pectin_kernel_iokit::log_words as log;

const MAGIC: &[u8; 8] = b"PECTNV01";
const SUCCESS: u32 = 0;
const NO_MEMORY: u32 = 0xe00002bd;
const NO_RESOURCES: u32 = 0xe00002be;
const BAD_ARGUMENT: u32 = 0xe00002c2;
const IO_ERROR: u32 = 0xe00002ca;
const NOT_FOUND: u32 = 0xe00002f0;

// An active record owns its buffer until replacement, erasure or failed
// recovery. A proposed transaction borrows all unchanged allocations.
#[derive(Clone, Copy)]
#[repr(C)]
struct Image {
    fields: Fields,
    // Native byte copies of shallow snapshots must see initialized padding.
    reserved: u32,
    data: *mut u8,
}

impl Image {
    const EMPTY: Self = Self {
        fields: Fields {
            key: 0,
            slot: 0,
            length: 0,
            update_count: 0,
            data_crc: 0,
        },
        reserved: 0,
        data: core::ptr::null_mut(),
    };

    fn first_page(self) -> u32 {
        2 + self.fields.slot * SLOT_PAGES
    }
}

#[repr(C)]
struct Images {
    count: usize,
    records: [Image; MAX_IMAGES],
}

impl Images {
    fn fields(&self) -> impl ExactSizeIterator<Item = Fields> + Clone {
        self.records
            .iter()
            .take(self.count)
            .map(|image| image.fields)
    }

    fn clear(&mut self, io: &Io) {
        for image in self.records.iter_mut().take(self.count) {
            io.release_image(*image);
            image.data = core::ptr::null_mut();
        }
        self.count = 0;
    }
}

const _: () = {
    assert!(size_of::<Image>() == 32);
    assert!(size_of::<Images>() == 8 + MAX_IMAGES * size_of::<Image>());
};

struct Store {
    images: Images,
    generations: [u64; 2],
    floor: u64,
    slots: [u32; 2],
    marker: [u8; 16],
    failed: bool,
}

static mut STORE: Store = Store {
    images: Images {
        count: 0,
        records: [Image::EMPTY; MAX_IMAGES],
    },
    generations: [0; 2],
    floor: 0,
    slots: [0; 2],
    marker: [0; 16],
    failed: false,
};

fn key_name(key: u32) -> [u8; 5] {
    let [a, b, c, d] = key.to_be_bytes().map(|byte| {
        if (0x20..0x7f).contains(&byte) {
            byte
        } else {
            b'?'
        }
    });
    [a, b, c, d, 0]
}

/// # Safety
/// Open only once under the store lock before publishing a mode. The
/// synchronous methods must keep the selected provider alive without
/// reentering any journal operation. Supply the boot marker and exclusive output.
// SAFETY: The native startup probe holds its guard through the mode decision.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_keystore_open(
    io: &Io,
    marker: &[u8; 16],
    rebind: bool,
    persistent: &mut bool,
) -> *const c_char {
    let storage = &raw mut STORE;
    // SAFETY: The IO lock excludes readers and writers throughout recovery.
    let store = unsafe { &mut *storage };
    crate::identity::copy_field(&mut store.marker, marker);
    let result = store.open(io, rebind);
    *persistent = result.is_ok();
    result
        .err()
        .unwrap_or(c"keystore partition opened")
        .as_ptr()
}

// SAFETY: Native size and update queries retain the lock through this lookup.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_keystore_info(key: u32, updates: bool) -> u32 {
    let storage = &raw const STORE;
    // SAFETY: No concurrent mutation is possible under the store lock.
    let store = unsafe { &*storage };
    journal::find_image(store.images.fields(), key).map_or(0, |(_, image)| {
        if updates {
            image.update_count
        } else {
            image.length
        }
    })
}

// SAFETY: The service holds its lock and lends either an exclusive output
// buffer of length bytes or a writable memory descriptor of sufficient size.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_keystore_read(
    io: &Io,
    key: u32,
    dst: *mut u8,
    descriptor: Descriptor,
    length: u32,
) -> u32 {
    let storage = &raw const STORE;
    // SAFETY: The guard prevents image replacement for this synchronous read.
    let images = unsafe { &(*storage).images };
    let plan = journal::plan_read(images.fields(), key, length, !dst.is_null());
    match plan.status {
        journal::ReadStatus::BadLength => return BAD_ARGUMENT,
        journal::ReadStatus::NotFound => return NOT_FOUND,
        journal::ReadStatus::Ready => {}
    }
    let Some(&image) = images.records.get(plan.position as usize) else {
        return NOT_FOUND;
    };
    // SAFETY: The plan covers the initialized prefix and any requested direct padding.
    if unsafe { io.deliver(image, dst, descriptor, plan.bytes, plan.padding) } {
        SUCCESS
    } else {
        BAD_ARGUMENT
    }
}

// SAFETY: The service holds its lock, supplies the acquired mode and lends
// a readable buffer or validated descriptor for the synchronous copy.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_keystore_write(
    io: &Io,
    mode: u32,
    key: u32,
    src: *const u8,
    descriptor: Descriptor,
    length: u32,
) -> u32 {
    let storage = &raw mut STORE;
    // SAFETY: The service lock is exclusive through allocation, commit and publication.
    unsafe { (*storage).write(io, mode, key, src, descriptor, length) }
}

// SAFETY: Both keys are copied by value under the same exclusive lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_keystore_swap(io: &Io, mode: u32, a: u32, b: u32) -> u32 {
    let storage = &raw mut STORE;
    // SAFETY: The caller retains the guard across both slot changes and publication.
    unsafe { (*storage).swap(io, mode, a, b) }
}

// SAFETY: The service prevents access to any removed allocation under its lock.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_keystore_erase(io: &Io, mode: u32, key: u32) -> u32 {
    let storage = &raw mut STORE;
    // SAFETY: Release follows a successful commit, still under the same lock.
    unsafe { (*storage).erase(io, mode, key) }
}
