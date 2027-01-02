//! File-backed NVMe, SD and USB providers from nvstore_host_test.cpp.
use super::{Object, atoi, env, registry};
use core::ffi::{CStr, c_int};
use core::mem::offset_of;
use core::sync::atomic::{AtomicI32, Ordering};
use std::ffi::OsStr;
use std::fs::{File, OpenOptions};
use std::os::fd::AsRawFd;
use std::os::unix::ffi::OsStrExt;
use std::sync::OnceLock;

static IMAGE: OnceLock<File> = OnceLock::new();
static WRITES: AtomicI32 = AtomicI32::new(0);
const SECTOR: u64 = 512;

// drivers/storage/raw_disk.hpp
#[repr(C)]
pub(crate) struct Disk {
    pub(crate) index: u32,
    pub(crate) generation: u32,
    pub(crate) block_size: u32,
    pub(crate) total_blocks: u64,
    pub(crate) vendor: u16,
    pub(crate) product: u16,
}
const _: () = {
    assert!(size_of::<Disk>() == 32 && align_of::<Disk>() == 8);
    assert!(offset_of!(Disk, index) == 0 && offset_of!(Disk, generation) == 4);
    assert!(offset_of!(Disk, block_size) == 8 && offset_of!(Disk, total_blocks) == 16);
    assert!(offset_of!(Disk, vendor) == 24 && offset_of!(Disk, product) == 26);
};

// SAFETY: Use the native positional I/O functions so a read may fill an
// uninitialized allocation without creating a Rust slice over it.
unsafe extern "C" {
    fn pread(fd: c_int, data: Object, count: usize, offset: i64) -> isize;
    fn pwrite(fd: c_int, data: *const u8, count: usize, offset: i64) -> isize;
    fn fsync(fd: c_int) -> c_int;
    fn _exit(status: c_int) -> !;
}

pub(super) fn open(path: &CStr) -> bool {
    let path = OsStr::from_bytes(path.to_bytes());
    match OpenOptions::new().read(true).write(true).open(path) {
        Ok(file) => IMAGE.set(file).is_ok(),
        Err(err) => {
            std::eprintln!("open: {err}");
            false
        }
    }
}

fn matches(bus: &CStr, provider: Object, out: &mut Disk) -> bool {
    if env(c"STARTUP_BUS").unwrap_or(c"NVMe") != bus
        || provider != registry::PROVIDER.ptr()
        || env(c"DETACHED_PROVIDER").is_some()
        || env(c"LATE_PROVIDER").is_some()
    {
        return false;
    }
    let Ok(metadata) = IMAGE.get().unwrap().metadata() else {
        return false;
    };
    *out = Disk {
        index: 1,
        generation: 21,
        block_size: SECTOR as u32,
        total_blocks: metadata.len() / SECTOR,
        vendor: 0x0781,
        product: 0x55e8,
    };
    true
}

impl Disk {
    fn fd(&self) -> c_int {
        if self.index == 1 && self.generation == 21 {
            IMAGE.get().unwrap().as_raw_fd()
        } else {
            -1
        }
    }

    pub(crate) fn sync(&self) -> bool {
        // SAFETY: The file remains open for the entire invocation.
        unsafe { fsync(self.fd()) == 0 }
    }

    pub(crate) unsafe fn read(&self, lba: u64, count: u32, data: Object) -> bool {
        let length = count as usize * SECTOR as usize;
        // SAFETY: The provider caller lends count complete writable sectors.
        unsafe {
            pread(self.fd(), data, length, lba.wrapping_mul(SECTOR) as i64) == length as isize
        }
    }

    pub(crate) unsafe fn write(&self, lba: u64, count: u32, data: *const u8) -> bool {
        let fd = self.fd();
        let number = WRITES.fetch_add(1, Ordering::Relaxed) + 1;
        let at = |name: &CStr| {
            env(name).is_some_and(|value| {
                // SAFETY: The process environment holds the terminated decimal string.
                unsafe { atoi(value.as_ptr()) == number }
            })
        };
        let offset = lba.wrapping_mul(SECTOR) as i64;
        if at(c"CRASH_AT_WRITE") {
            // SAFETY: The first half is within the lent input buffer. Emulate
            // power loss without any cleanup after synchronizing the partial write.
            unsafe {
                pwrite(fd, data, (count / 2) as usize * SECTOR as usize, offset);
                fsync(fd);
                std::println!(
                    "[harness] *** POWER LOSS during write #{number} (lba {lba}, {count} blocks) ***"
                );
                _exit(3);
            }
        }
        if at(c"FAIL_AT_WRITE") {
            std::println!("[harness] write #{number} fails (I/O error)");
            return false;
        }
        let length = count as usize * SECTOR as usize;
        // SAFETY: The service supplies count complete readable sectors.
        unsafe { pwrite(fd, data, length, offset) == length as isize }
    }
}

// Use the simulated registry and image directly. Each bus has the same file
// backing, but USB requires both the block driver and whole-disk IOMedia.
pub(crate) fn select(
    provider: Object,
    driver: Object,
    whole: Object,
    out: &mut Disk,
) -> Option<&'static CStr> {
    if matches(c"NVMe", provider, out) {
        Some(c"NVMe")
    } else if matches(c"SD", provider, out) {
        Some(c"SD")
    } else if driver == registry::DRIVER.ptr()
        && whole == registry::WHOLE.ptr()
        && matches(c"USB", registry::PROVIDER.ptr(), out)
    {
        Some(c"USB")
    } else {
        None
    }
}
