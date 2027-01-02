//! Synchronous C++ interfaces in native/registers.hpp and native/firmware.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage, register callbacks and borrowed FDT properties"
)]

use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};
use pectin_kernel_io_pages::IoPages;
use pectin_platform_firmware::{Tree, usb::Tuning};

use crate::endpoint::{self, Endpoint};
use crate::firmware::{self, BoardSettings};
use crate::msi;
use crate::pcie::{self, Registers};

#[repr(C)]
pub struct Callbacks {
    context: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    write: unsafe extern "C" fn(*mut c_void, u32, u32),
}

const _: () = {
    assert!(size_of::<Callbacks>() == 24 && align_of::<Callbacks>() == 8);
    assert!(offset_of!(Callbacks, context) == 0 && offset_of!(Callbacks, read) == 8);
    assert!(offset_of!(Callbacks, write) == 16);
};

impl Registers for Callbacks {
    fn read(&self, offset: u32) -> u32 {
        // SAFETY: The caller supplies the paired reader and context for the
        // live register bank under the native configuration lock.
        unsafe { (self.read)(self.context, offset) }
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: The same caller retains write ownership until return.
        unsafe { (self.write)(self.context, offset, value) }
    }
}

// SAFETY: pcie.hpp passes and returns scalar addresses.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rp1_dma(physical: u64) -> u64 {
    pcie::dma(physical)
}

/// # Safety
/// Supply live synchronous, non-throwing register callbacks for the PCIe
/// command, miscellaneous control, and inbound BAR2 and BAR4–6 registers.
// SAFETY: configure_bcm2712_inbound_dma retains exclusive configuration access.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_inbound(host: &Callbacks) {
    pcie::inbound(host);
}

/// # Safety
/// Supply a live PCIe2 bank including both configuration selectors and the
/// data window under exclusive configuration access. Callbacks must not throw.
// SAFETY: rp1_endpoint.hpp checks the by-value result layout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_discover(host: &Callbacks) -> Endpoint {
    endpoint::discover(host).unwrap_or_default()
}

/// # Safety
/// Supply live synchronous, non-throwing callbacks covering both BAR7 pairs
/// with exclusive access during configuration.
// SAFETY: NVMe supplies the PCIe1 register bank for the duration of setup_msix.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_map_message_window(host: &Callbacks, mip: u64) -> bool {
    msi::map_nvme_message_window(host, mip)
}

/// # Safety
/// Hold the configuration lock. Supply live, non-throwing callbacks for PCIe2
/// configuration and BAR7. The mapper must consume the three page ranges
/// synchronously and make all regions accessible on success. The records stay
/// immutable even when the native mappings change.
// SAFETY: rp1_msi.cpp supplies the mapper and the exact register banks it initializes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_prepare(
    host: &Callbacks,
    table: &Callbacks,
    bridge: &Callbacks,
    base: u64,
    last_source: u32,
    page_mask: u64,
    map: unsafe extern "C" fn(&IoPages, &IoPages, &IoPages, u32, u32) -> bool,
) -> u32 {
    msi::prepare(
        host,
        table,
        bridge,
        base,
        last_source,
        page_mask,
        |msix, apbs, mip, bank_size, mip_size| {
            // SAFETY: The native mapper initializes table and bridge synchronously
            // before either bank is used, and retains ownership of both mappings.
            unsafe { map(msix, apbs, mip, bank_size, mip_size) }
        },
    )
    .unwrap_or_default()
}

// SAFETY: The native caller keeps the lock across this scalar check and commit.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rp1_claim(active: u64, count: u32, line: u32, vector: u32) -> u64 {
    msi::claim(active, count, line, vector)
}

/// # Safety
/// Supply paired, non-throwing callbacks for live, exclusively held table,
/// APBS and MIP0 banks covering all entries (at most 64) and both MIP banks.
// SAFETY: rp1_msi.hpp lends the three mappings synchronously under the lock.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_program(
    table: &Callbacks,
    bridge: &Callbacks,
    mip: &Callbacks,
    entries: u32,
    line: u32,
    vector: u32,
    level: bool,
    lines: u32,
) -> bool {
    msi::Route {
        entries,
        line,
        vector,
        lines,
        level,
    }
    .program(table, bridge, mip)
}

const _: () = {
    assert!(size_of::<BoardSettings>() == 12 && align_of::<BoardSettings>() == 4);
    assert!(offset_of!(BoardSettings, pcie1_speed) == 0);
    assert!(offset_of!(BoardSettings, have_rtc_charge) == 4);
    assert!(offset_of!(BoardSettings, rtc_charge_uv) == 8);
};

/// # Safety
/// Lend the initialized, immutable firmware copy for the entire call.
// SAFETY: boot_device.cpp retains the copy and receives only scalar fields.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_board_settings(tree: Tree<'_>) -> BoardSettings {
    firmware::board_settings(&tree)
}

/// # Safety
/// Lend the initialized, immutable firmware copy for the entire call.
// SAFETY: native/firmware.hpp creates a synchronous view of the native tree.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_pcie1_msi(tree: Tree<'_>) -> bool {
    firmware::pcie1_msi(&tree)
}

/// # Safety
/// Lend the initialized, immutable firmware copy for the entire call.
// SAFETY: native/firmware.hpp creates a synchronous view of the native tree.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_eth_interrupt(tree: Tree<'_>) -> bool {
    firmware::eth_interrupt(&tree)
}

/// # Safety
/// Supply the immutable firmware copy and both initialized, disjoint output records.
// SAFETY: boot_device.cpp owns both records for the synchronous lookup.
// driver-usb/src/ffi.rs and native/usb.hpp check their shared layout.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_usb_interrupts(
    tree: Tree<'_>,
    tuning: &mut [Tuning; 2],
) -> u32 {
    let mask = firmware::usb_interrupts(&tree);
    *tuning = firmware::USB_NODES.map(|node| Tuning::read(&tree, node));
    mask
}

#[repr(C)]
pub struct Target {
    next: *mut Target,
    compatible: [u8; 64],
    hz: u32,
    address: u8,
    mode: u8,
    spi: bool,
}

const _: () = {
    assert!(size_of::<Target>() == 80 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, next) == 0 && offset_of!(Target, compatible) == 8);
    assert!(offset_of!(Target, hz) == 72 && offset_of!(Target, address) == 76);
    assert!(offset_of!(Target, mode) == 77 && offset_of!(Target, spi) == 78);
};

#[repr(C)]
pub struct Header {
    config: firmware::header::Config,
    targets: *mut Target,
}

const _: () = {
    assert!(size_of::<Header>() == 40 && align_of::<Header>() == 8);
    assert!(offset_of!(Header, config) == 0 && offset_of!(Header, targets) == 32);
};

/// # Safety
/// Supply an immutable firmware view, an acyclic, null-terminated list of
/// initialized targets (possibly empty), and an exclusive, zeroed output.
/// The tree and list must stay valid and immutable through return.
// SAFETY: boot_device.cpp owns the native list and header_config.hpp lends a
// fresh output. Only the original head is returned, with no ownership transfer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_header_discover(
    tree: Tree<'_>,
    targets: *mut Target,
    out: &mut Header,
) {
    // SAFETY: Each non-null link is aligned, initialized and read-only for
    // this call. Neither the iterator nor its references can escape.
    let first = unsafe { targets.as_ref() };
    let spi = core::iter::successors(first, |target| {
        // SAFETY: The same list invariant holds for each successor.
        unsafe { target.next.as_ref() }
    })
    .filter(|target| target.spi)
    .map(|target| (target.address, target.hz));
    let console = crate::console::route(&tree) == crate::console::Route::Header;
    out.config.discover(&tree, console, spi);
    if out.config.valid {
        out.targets = targets;
    }
}

/// # Safety
/// Supply an exclusive, initialized header configuration throughout the call.
// SAFETY: header.cpp reserves native pads before publishing any clients.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_reserve(header: &mut Header, pins: u32) {
    header.config.reserve(pins);
}

/// # Safety
/// Supply an exclusive, initialized header configuration throughout the call.
// SAFETY: header.cpp resolves conflicts before publishing any clients.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_resolve(header: &mut Header) {
    header.config.resolve();
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The kernel cannot unwind. Trap without touching memory and trap
    // again if resumed. The driver build rejects reachable panic paths.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
