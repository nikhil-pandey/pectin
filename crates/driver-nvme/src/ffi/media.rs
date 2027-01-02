//! IOBlockStorageDevice reports from drivers/storage/media.hpp and
//! drivers/storage/nvme/nvme_bcm2712.cpp at 62521ff7.

use super::io::{Operations, Queue};
use crate::identify::ControllerInfo;
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr;
use core::sync::atomic::{AtomicPtr, Ordering};
use pectin_driver_block::block::{self, Query};

const SUCCESS: i32 = 0;
const BAD_ARGUMENT: i32 = 0xe000_02c2u32 as i32;
const UNSUPPORTED: i32 = 0xe000_02c7u32 as i32;
const IO_ERROR: i32 = 0xe000_02cau32 as i32;
const NOT_READY: i32 = 0xe000_02d8u32 as i32;

#[repr(C)]
struct Controller {
    context: *mut c_void,
    info: *const ControllerInfo,
    online: bool,
}

#[repr(C)]
struct Source {
    current: unsafe extern "C" fn() -> Controller,
    operations: &'static Operations,
}

const _: () = {
    assert!(size_of::<Controller>() == 24 && align_of::<Controller>() == 8);
    assert!(offset_of!(Controller, context) == 0 && offset_of!(Controller, info) == 8);
    assert!(offset_of!(Controller, online) == 16);
    assert!(size_of::<Source>() == 16 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, current) == 0 && offset_of!(Source, operations) == 8);
};

// The driver has one internal NVMe controller. Publish the immutable source
// before the first instance gets its vptr. Each call observes the current
// controller rather than retaining a copy of its online or identify state.
static SOURCE: AtomicPtr<Source> = AtomicPtr::new(ptr::null_mut());

struct Media {
    vendor: *const c_char,
    product: *const c_char,
    revision: *const c_char,
    details: *const c_char,
    blocks: u64,
    sector: u32,
    attached: bool,
    present: bool,
    cache: bool,
}

trait Device {
    fn describe(&self) -> Media;
    fn flush(&self) -> i32;
}

#[repr(C)]
struct Nvme {
    // IOKit owns the opaque instance. No method accesses its representation.
    _opaque: [u8; 0],
}

impl Nvme {
    fn current(&self) -> (Controller, &'static Operations) {
        // SAFETY: A live Nvme receiver is supplied only by the methods
        // installed below. The non-null source is published before those
        // methods, has static storage and is never cleared. The controller
        // owner keeps the Identify strings and queue live through each call.
        unsafe {
            let source = &*SOURCE.load(Ordering::Acquire);
            ((source.current)(), source.operations)
        }
    }
}

impl Device for Nvme {
    fn describe(&self) -> Media {
        let (controller, _) = self.current();
        let mut report = Media {
            vendor: c"NVMe".as_ptr(),
            product: c"BCM2712 NVMe".as_ptr(),
            revision: c"1.4".as_ptr(),
            details: c"BCM2712 PCIe1 NVMe".as_ptr(),
            blocks: 0,
            sector: 0,
            attached: !controller.info.is_null(),
            present: controller.online,
            cache: false,
        };
        let info = controller.info;
        if !info.is_null() {
            // SAFETY: Identify geometry and strings are initialized before
            // attachment and persist for the service lifetime. Read only
            // these fields since SMART data in the same record can change.
            unsafe {
                report.blocks = (*info).total_blocks;
                report.sector = (*info).sector_bytes;
                report.cache = (*info).supports_vwc;
                if (*info).model[0] != 0 {
                    report.product = ptr::addr_of!((*info).model).cast();
                }
                if (*info).firmware[0] != 0 {
                    report.revision = ptr::addr_of!((*info).firmware).cast();
                }
            }
        }
        report
    }

    fn flush(&self) -> i32 {
        let (controller, operations) = self.current();
        if !controller.online {
            return NOT_READY;
        }
        let queue = Queue {
            context: controller.context,
            operations,
        };
        if super::io::synchronize(&queue) {
            SUCCESS
        } else {
            IO_ERROR
        }
    }
}

// All output pointers may be null. Write each independently, in the order
// used by IOBlockStorageDevice, without constructing overlapping references.
fn capacities(device: &impl Device, sizes: Option<&mut u64>, count: u32) -> u32 {
    if count == 0 {
        return 0;
    }
    u32::from(geometry(device, sizes, Query::Capacity) == SUCCESS)
}

fn geometry(device: &impl Device, out: Option<&mut u64>, query: Query) -> i32 {
    let Some(out) = out else {
        return BAD_ARGUMENT;
    };
    let disk = device.describe();
    let result = block::geometry(disk.blocks, disk.sector, disk.attached, query);
    if !result.valid {
        return BAD_ARGUMENT;
    }
    *out = result.value;
    SUCCESS
}

fn flag(out: Option<&mut bool>, value: bool) -> i32 {
    if let Some(out) = out {
        *out = value;
    }
    SUCCESS
}

// Use the same slot declarations for actual kernel methods and for the
// Rust fixture. The latter keeps Rust calling conventions and a borrowed
// mock disk. Cast only the function address, never an object to a mock.
macro_rules! methods {
    ($($slot:literal => |$disk:ident $(, $arg:ident: $ty:ty)*| -> $ret:ty $body:block)*) => {
        fn install(table: &mut [usize; 326]) {
            $({
                unsafe extern "C" fn method($disk: &Nvme, $($arg: $ty),*) -> $ret $body
                table[$slot] = method as *const () as usize;
            })*
        }
        #[cfg(test)]
        fn install_fixture(table: &mut tests::Table) {
            $({
                unsafe fn method($disk: &tests::Disk, $($arg: $ty),*) -> $ret $body
                table[$slot] = Some(&(method as unsafe fn(&tests::Disk, $($ty),*) -> $ret));
            })*
        }
    }
}

// The generated kernel bindings are checked alongside the native install
// call. Leave async reads and writes (291), discard and unmap untouched.
methods! {
    272 => |_disk| -> i32 { UNSUPPORTED }
    273 => |_disk, _size: u64| -> i32 { UNSUPPORTED }
    274 => |disk, sizes: *mut u64, count: u32| -> u32 {
        // SAFETY: For nonzero count a non-null array lends its first element.
        let out = if count == 0 { None } else { unsafe { sizes.as_mut() } };
        capacities(disk, out, count)
    }
    275 => |_disk, _lock: bool| -> i32 { SUCCESS }
    276 => |disk| -> i32 { disk.flush() }
    277 => |disk| -> *const c_char { disk.describe().vendor }
    278 => |disk| -> *const c_char { disk.describe().product }
    279 => |disk| -> *const c_char { disk.describe().revision }
    280 => |disk| -> *const c_char { disk.describe().details }
    281 => |disk, out: *mut u64| -> i32 {
        // SAFETY: The caller lends one writable size when non-null.
        geometry(disk, unsafe { out.as_mut() }, Query::Sector)
    }
    282 => |_disk, out: *mut bool| -> i32 {
        // SAFETY: The caller lends one optional ejectability flag.
        flag(unsafe { out.as_mut() }, false)
    }
    283 => |_disk, out: *mut bool| -> i32 {
        // SAFETY: The caller lends one optional lockability flag.
        flag(unsafe { out.as_mut() }, false)
    }
    284 => |disk, out: *mut u64| -> i32 {
        // SAFETY: The caller lends one writable block number when non-null.
        geometry(disk, unsafe { out.as_mut() }, Query::LastBlock)
    }
    285 => |disk, present: *mut bool, changed: *mut bool| -> i32 {
        // SAFETY: Borrow each optional output separately, in order.
        if let Some(present) = unsafe { present.as_mut() } {
            *present = disk.describe().present;
        }
        // SAFETY: The present borrow is over even if the flags overlap.
        flag(unsafe { changed.as_mut() }, false)
    }
    286 => |_disk, required: *mut bool, expensive: *mut bool| -> i32 {
        // SAFETY: Both optional flags are writable. Complete the first
        // store before borrowing the second output.
        unsafe {
            flag(required.as_mut(), false);
            flag(expensive.as_mut(), false)
        }
    }
    287 => |_disk, out: *mut bool| -> i32 {
        // SAFETY: The caller lends one optional removability flag.
        flag(unsafe { out.as_mut() }, false)
    }
    288 => |_disk, out: *mut bool| -> i32 {
        // SAFETY: The caller lends one optional write protection flag.
        flag(unsafe { out.as_mut() }, false)
    }
    289 => |disk, out: *mut bool| -> i32 {
        // SAFETY: The caller lends one optional cache flag.
        if let Some(out) = unsafe { out.as_mut() } {
            *out = disk.describe().cache;
        }
        SUCCESS
    }
    290 => |_disk, _enabled: bool| -> i32 { SUCCESS }
    296 => |disk, _start: u64, _count: u64, _options: u32| -> i32 { disk.flush() }
}

/// # Safety
/// Lend the private 326-entry clone until publication and supply the
/// immutable process-lifetime source. The controller and operations must
/// satisfy the same lifetime and locking requirements as pectin_nvme_synchronize.
// SAFETY: The native owner installs the table before publishing the instance.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_nvme_install_media(table: &mut [usize; 326], source: &'static Source) {
    SOURCE.store(ptr::from_ref(source).cast_mut(), Ordering::Release);
    install(table);
}

#[cfg(test)]
mod tests;
