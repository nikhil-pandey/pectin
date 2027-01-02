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
struct Disk {
    index: u32,
    generation: u32,
    block_size: u32,
    blocks: u64,
    vid: u16,
    pid: u16,
}
const _: () = {
    assert!(size_of::<Disk>() == 32 && align_of::<Disk>() == 8);
    assert!(offset_of!(Disk, index) == 0 && offset_of!(Disk, generation) == 4);
    assert!(offset_of!(Disk, block_size) == 8 && offset_of!(Disk, blocks) == 16);
    assert!(offset_of!(Disk, vid) == 24 && offset_of!(Disk, pid) == 26);
};

// SAFETY: Use the native positional I/O functions so a read may fill an
// uninitialized C++ allocation without creating a Rust slice over it.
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

fn matches(bus: &CStr, provider: Object, out: &mut core::mem::MaybeUninit<Disk>) -> bool {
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
    out.write(Disk {
        index: 1,
        generation: 21,
        block_size: SECTOR as u32,
        blocks: metadata.len() / SECTOR,
        vid: 0x0781,
        pid: 0x55e8,
    });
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

    fn sync(&self) -> bool {
        // SAFETY: The file remains open for the entire invocation.
        unsafe { fsync(self.fd()) == 0 }
    }

    unsafe fn read(&self, lba: u64, count: u32, data: Object) -> bool {
        let length = count as usize * SECTOR as usize;
        // SAFETY: The provider caller lends count complete writable sectors.
        unsafe {
            pread(self.fd(), data, length, lba.wrapping_mul(SECTOR) as i64) == length as isize
        }
    }

    unsafe fn write(&self, lba: u64, count: u32, data: *const u8) -> bool {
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

// The C++ driver binds the same methods under two namespaces. The USB
// provider has a separate open signature and uses C names for its transfers.
macro_rules! transfers {
    ($read:literal, $write:literal, $sync:literal) => {
        // SAFETY: Each name denotes the synchronous read declared in the storage headers.
        #[unsafe(export_name = $read)]
        unsafe extern "C" fn read(disk: &Disk, lba: u64, count: u32, buf: Object) -> bool {
            // SAFETY: Borrow the caller's output for the duration of the read.
            unsafe { disk.read(lba, count, buf) }
        }
        // SAFETY: The corresponding write accepts a const source.
        #[unsafe(export_name = $write)]
        unsafe extern "C" fn write(disk: &Disk, lba: u64, count: u32, buf: *const u8) -> bool {
            // SAFETY: The service retains the input until the write completes.
            unsafe { disk.write(lba, count, buf) }
        }
        // SAFETY: The service retains the attachment through the flush.
        #[unsafe(export_name = $sync)]
        extern "C" fn sync(disk: &Disk) -> bool {
            disk.sync()
        }
    };
}

mod nvme {
    use super::*;
    // SAFETY: The service passes a provider and exclusive disk record.
    #[unsafe(export_name = "_ZN6pectin4nvme21raw_disk_for_providerEPKNS_15IORegistryEntryERNS_7storage10RawDiskRefE")]
    extern "C" fn find(provider: Object, out: &mut core::mem::MaybeUninit<Disk>) -> bool {
        matches(c"NVMe", provider, out)
    }
    transfers!(
        "_ZN6pectin4nvme8raw_readERKNS_7storage10RawDiskRefEyjPv",
        "_ZN6pectin4nvme9raw_writeERKNS_7storage10RawDiskRefEyjPKv",
        "_ZN6pectin4nvme14raw_sync_cacheERKNS_7storage10RawDiskRefE"
    );
}
mod sdhci {
    use super::*;
    // SAFETY: Same attachment contract as NVMe.
    #[unsafe(export_name = "_ZN6pectin5sdhci21raw_disk_for_providerEPKNS_15IORegistryEntryERNS_7storage10RawDiskRefE")]
    extern "C" fn find(provider: Object, out: &mut core::mem::MaybeUninit<Disk>) -> bool {
        matches(c"SD", provider, out)
    }
    transfers!(
        "_ZN6pectin5sdhci8raw_readERKNS_7storage10RawDiskRefEyjPv",
        "_ZN6pectin5sdhci9raw_writeERKNS_7storage10RawDiskRefEyjPKv",
        "_ZN6pectin5sdhci14raw_sync_cacheERKNS_7storage10RawDiskRefE"
    );
}
mod usb {
    use super::*;
    // SAFETY: USB binds both the block storage driver and the whole IOMedia.
    #[unsafe(export_name = "pectin_storage_usb_open")]
    extern "C" fn find(
        driver: Object,
        whole: Object,
        out: &mut core::mem::MaybeUninit<Disk>,
    ) -> bool {
        driver == registry::DRIVER.ptr()
            && whole == registry::WHOLE.ptr()
            && matches(c"USB", registry::PROVIDER.ptr(), out)
    }
    transfers!(
        "pectin_storage_usb_read",
        "pectin_storage_usb_write",
        "pectin_storage_usb_sync"
    );
}
