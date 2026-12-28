//! Synchronous C++ interfaces in native/registers.hpp and native/firmware.hpp.
#![allow(
    unsafe_code,
    reason = "C linkage, register callbacks and borrowed FDT properties"
)]

use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};
use pectin_platform_firmware::{Property, Tree};

use crate::endpoint::{self, Endpoint};
use crate::firmware;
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

/// # Safety
/// A non-null four-byte cell must be readable for the call.
// SAFETY: pcie.hpp passes the firmware property's pointer and byte length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_link_speed(cell: *const u8, size: u32) -> u32 {
    let value = if size == 4 && !cell.is_null() {
        // SAFETY: The validated property contains four bytes, with no alignment requirement.
        Some(unsafe { cell.cast::<[u8; 4]>().read() })
    } else {
        None
    };
    pcie::link_speed(value)
}

// SAFETY: pcie.hpp passes and returns scalar addresses.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_rp1_dma(physical: u64) -> u64 {
    pcie::DMA_BASE | physical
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
// SAFETY: Both root complexes use the same native register contract.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_map_message_window(host: &Callbacks, mip: u64) -> bool {
    msi::map_message_window(host, mip)
}

/// # Safety
/// Hold the configuration lock. Supply live, non-throwing callbacks for PCIe2
/// configuration and BAR7, and a mapper that makes both 4 KiB banks accessible
/// on success. The records stay immutable even when the native mappings change.
// SAFETY: rp1_msi.cpp supplies the mapper and the exact register banks it initializes.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_prepare(
    host: &Callbacks,
    table: &Callbacks,
    bridge: &Callbacks,
    base: u64,
    last_source: u32,
    map: unsafe extern "C" fn(u64, u64, u64, u32) -> bool,
) -> u32 {
    msi::prepare(
        host,
        table,
        bridge,
        base,
        last_source,
        |msix, apbs, mip, size| {
            // SAFETY: The native mapper initializes table and bridge synchronously
            // before either bank is used, and retains ownership of both mappings.
            unsafe { map(msix, apbs, mip, size) }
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

/// # Safety
/// Lend the immutable firmware copy and its paired lookup for the entire call.
// SAFETY: native/firmware.hpp creates a synchronous view of the native tree.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_supports_msi(tree: Tree<'_>) -> bool {
    firmware::supports_msi(&tree)
}

/// # Safety
/// Lend the immutable firmware copy and its paired lookup for the entire call.
// SAFETY: native/firmware.hpp creates a synchronous view of the native tree.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_pcie1_msi(tree: Tree<'_>) -> bool {
    firmware::pcie1_msi(&tree)
}

/// # Safety
/// Lend the immutable firmware copy and its paired lookup for the entire call.
// SAFETY: native/firmware.hpp creates a synchronous view of the native tree.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_eth_interrupt(tree: Tree<'_>) -> bool {
    firmware::eth_interrupt(&tree)
}

/// # Safety
/// Lend the immutable firmware copy and its paired lookup for the entire call.
// SAFETY: native/firmware.hpp creates a synchronous view of the native tree.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_usb_interrupts(tree: Tree<'_>) -> u32 {
    firmware::usb_interrupts(&tree)
}

#[repr(C)]
pub struct Declaration<'tree> {
    compatible: Property<'tree>,
    reg: Property<'tree>,
    status: Property<'tree>,
    frequency: Property<'tree>,
    phase: bool,
    polarity: bool,
    unsupported: bool,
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
    assert!(size_of::<Declaration>() == 72 && align_of::<Declaration>() == 8);
    assert!(offset_of!(Declaration, compatible) == 0 && offset_of!(Declaration, reg) == 16);
    assert!(offset_of!(Declaration, status) == 32 && offset_of!(Declaration, frequency) == 48);
    assert!(offset_of!(Declaration, phase) == 64 && offset_of!(Declaration, polarity) == 65);
    assert!(offset_of!(Declaration, unsupported) == 66);
    assert!(size_of::<Target>() == 80 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, next) == 0 && offset_of!(Target, compatible) == 8);
    assert!(offset_of!(Target, hz) == 72 && offset_of!(Target, address) == 76);
    assert!(offset_of!(Target, mode) == 77 && offset_of!(Target, spi) == 78);
};

/// # Safety
/// Supply an immutable declaration with readable FDT properties for the call
/// and a separate, exclusively borrowed, zero-initialized target.
// SAFETY: boot_device.cpp's walk_fdt checks the property lengths and owns the
// fresh target. rp1_targets.hpp checks both structure layouts.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_target(
    input: &Declaration<'_>,
    spi: bool,
    out: &mut Target,
) -> bool {
    let declaration = firmware::Declaration {
        compatible: input.compatible.value().unwrap_or_default(),
        reg: input.reg.value().unwrap_or_default(),
        status: input.status.value(),
        frequency: input.frequency.value().unwrap_or_default(),
        phase: input.phase,
        polarity: input.polarity,
        unsupported: input.unsupported,
    };
    let Some(address) = declaration.decode(spi, &mut out.compatible, &mut out.hz, &mut out.mode)
    else {
        return false;
    };
    out.spi = spi;
    out.address = address;
    out.compatible[0] != 0
}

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
/// The tree, callback and list must stay valid and immutable through return.
// SAFETY: boot_device.cpp owns the native list and header_config.hpp lends a
// fresh output. Only the original head is returned, with no ownership transfer.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_rp1_header_discover(
    tree: Tree<'_>,
    console: bool,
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
