//! Persistent EAN journal ownership from kernel/runtime/nvstore_ean.cpp at
//! 764e1c99. Every entry is serialized by the existing service IO lock.

#[cfg(not(native_nvstore_host))]
mod api;
mod disk;
mod publication;
pub(crate) mod session;
#[cfg(not(native_nvstore_host))]
mod sys;
#[cfg(native_nvstore_host)]
mod sys {
    pub(super) use crate::nvstore_host::locks::{
        acquire, create, free, now, sleep, to_absolute, unlock, wake,
    };
    pub(super) use crate::nvstore_host::registry::{
        META, PARENT, SERVICE, allocate, attach, constructed, deallocate, init, meta_ctor,
        register, resources, service_ctor, set_name, set_string, start, usb, with_module,
    };
}

use session::mode;
pub use session::{initialize_store, persistent, verify_root};
type Object = *mut core::ffi::c_void;
mod io;
#[cfg(not(native_nvstore_host))]
mod provider;
mod recovery;
mod registry;
mod transaction;

#[cfg(not(target_os = "none"))]
use super::host_log::log;
use crate::journal::{self, Fields, MAX_IMAGES, MetaPage, PAGE_SIZE, SLOT_PAGES};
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

pub(crate) fn info(key: u32, updates: bool) -> u32 {
    session::locked(0, |_, store| {
        journal::find_image(store.images.fields(), key).map_or(0, |(_, image)| {
            if updates {
                image.update_count
            } else {
                image.length
            }
        })
    })
}

pub(crate) unsafe fn read(key: u32, dst: *mut u8, length: u32) -> u32 {
    if dst.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: The caller lends the entire direct destination.
    unsafe { read_into(key, dst, core::ptr::null_mut(), length) }
}

unsafe fn read_into(key: u32, dst: *mut u8, descriptor: Descriptor, length: u32) -> u32 {
    session::locked(NO_RESOURCES, |io, store| {
        let images = &store.images;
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
    })
}

/// # Safety
/// Supply a live buffer of length readable bytes, disjoint from the
/// keystore and retained until the synchronous journal write returns.
pub unsafe fn write(key: u32, src: *const u8, length: u32) -> u32 {
    if src.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: Borrow the direct source for one locked transaction.
    unsafe { write_from(key, src, core::ptr::null_mut(), length) }
}

unsafe fn write_from(key: u32, src: *const u8, descriptor: Descriptor, length: u32) -> u32 {
    session::locked(NO_RESOURCES, |io, store| {
        // SAFETY: The caller supplies a readable source or validated descriptor.
        unsafe { store.write(io, mode(), key, src, descriptor, length) }
    })
}

pub(crate) fn swap(first: u32, second: u32) -> u32 {
    session::locked(NO_RESOURCES, |io, store| {
        store.swap(io, mode(), first, second)
    })
}
