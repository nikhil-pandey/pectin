//! Live System Information properties from platform/bcm2712/sysinfo_pi5.cpp at ee8f3c23.
//! Keep the boot tree's scheduling tier, DRAM type and OS loader version.
#![allow(
    unsafe_code,
    reason = "XNU boot arguments, product ID register and Darwin logging"
)]

mod registry;

use crate::firmware::{self, ReadError};
use crate::identity::{BoardRevision, decode_chip_revision};
use core::ffi::{CStr, c_char, c_void};
use core::sync::atomic::{AtomicBool, Ordering};
use pectin_kernel_iokit::{Mapping, log_words};
use pectin_platform_mailbox_channel::{Channel, Mailbox, Reply, readings};
use registry::{Entry, Tree};

static DONE: AtomicBool = AtomicBool::new(false);

// SAFETY: These are the 26B131 imports declared in darwin_abi.hpp.
unsafe extern "C" {
    fn kpi_PE_parse_boot_argn(name: *const c_char, output: *mut c_void, bytes: i32) -> i32;
    fn kpi_ml_get_cpu_count() -> u32;
    fn kpi_ml_io_map(address: u64, bytes: u64) -> usize;
}

fn option(name: &CStr, expected: u32) -> bool {
    let mut value = 0_u32;
    // SAFETY: XNU borrows a terminated name and exactly one writable word.
    let present = unsafe {
        kpi_PE_parse_boot_argn(
            name.as_ptr(),
            (&raw mut value).cast(),
            size_of::<u32>() as i32,
        )
    };
    present != 0 && value == expected
}

fn cpu_cluster(tree: &Tree) {
    const COUNT: u32 = 4;
    // SAFETY: This kernel query has no arguments and returns the live count.
    if unsafe { kpi_ml_get_cpu_count() } != COUNT {
        return;
    }
    let Some(cpus) = tree.lookup(c"/cpus") else {
        return;
    };
    // On a short lookup, release the retained prefix in index order, then
    // the parent. Publish only after acquiring the entire Cortex-A76 cluster.
    let mut cores = [const { None }; COUNT as usize];
    let paths = [c"/cpus/cpu0", c"/cpus/cpu1", c"/cpus/cpu2", c"/cpus/cpu3"];
    for (slot, path) in cores.iter_mut().zip(paths) {
        *slot = tree.lookup(path);
        if slot.is_none() {
            return;
        }
    }
    for core in cores.iter().flatten() {
        core.data(c"cluster-type", b"P\0");
    }
    cpus.data(c"p-core-count", &COUNT.to_ne_bytes());
}

fn chip_revision(tree: &Tree) {
    // Upper half identifies BCM2712. The low byte holds the stepping.
    const PRODUCT_ID: u64 = 0x10_0150_4004;
    let mut region = Mapping::EMPTY;
    if !region.map(PRODUCT_ID, size_of::<u32>(), |start, length| {
        // SAFETY: Map the complete pages covering this boot-owned register.
        unsafe { kpi_ml_io_map(start, length) }
    }) {
        return;
    }
    // SAFETY: The successful mapping covers the aligned 32-bit product ID.
    let id = unsafe { region.read32(0) };
    let revision = decode_chip_revision(id);
    let suffix = if revision.is_some() {
        c""
    } else {
        c" is not a BCM2712"
    };
    // SAFETY: One unsigned ID and a static C string match the format.
    unsafe {
        log_words(
            c"[pectin:sysinfo] chip product ID 0x%08x%s\n",
            &[id.into(), suffix.as_ptr() as u64],
        );
    }
    if let Some(revision) = revision
        && let Some(io) = tree.lookup(c"/arm-io")
    {
        io.data(c"chip-revision", &revision.to_ne_bytes());
    }
}

fn register(channel: &Channel, number: u8) -> Option<u8> {
    let mut reply = [0; 160];
    match firmware::register(channel, number, &mut reply) {
        Ok(value) => Some(value),
        Err(ReadError::Unavailable) => None,
        Err(ReadError::Malformed) => {
            // SAFETY: The returned text has a trailing NUL. Both the mode
            // number and the reply remain valid through this synchronous log.
            unsafe {
                log_words(
                    c"[pectin:sysinfo] unexpected 'readmr %u' response: %s\n",
                    &[number.into(), reply.as_ptr() as u64],
                );
            }
            None
        }
    }
}

fn geometry(channel: &Channel) {
    let mr6 = register(channel, 6);
    let mr7 = mr6.and_then(|_| register(channel, 7));
    let mr8 = register(channel, 8);
    let (density, width) = mr8.map_or((0, 16), firmware::geometry);
    let suffix = if mr7.is_some() {
        c""
    } else {
        c" (MR6/7 unread)"
    };
    // SAFETY: Five unsigned values and a static suffix match the format.
    unsafe {
        log_words(
            c"[pectin:sysinfo] SDRAM MR6=0x%02x MR7=0x%02x MR8=0x%02x (%u Gb/channel, x%u)%s\n",
            &[
                mr6.unwrap_or(0).into(),
                mr7.unwrap_or(0).into(),
                mr8.unwrap_or(0).into(),
                density.into(),
                width.into(),
                suffix.as_ptr() as u64,
            ],
        );
    }
}

fn firmware_properties(chosen: &Entry, channel: &Channel) {
    let verbose = option(c"serial", 3);
    // MR5 identifies the SDRAM manufacturer. The revision identifies the
    // board maker, which can differ from the memory supplier.
    let manufacturer = register(channel, 5);
    let id = u32::from(manufacturer.unwrap_or(0));
    let vendor = manufacturer.and_then(firmware::vendor);
    if manufacturer.is_some() {
        chosen.data(c"dram-vendor-id", &id.to_ne_bytes());
        if let Some(vendor) = vendor {
            chosen.string(c"dram-vendor", vendor.to_bytes(), 16);
        }
        if verbose {
            geometry(channel);
        }
    }

    let mut version = [0; 128];
    if firmware::version(channel, true, &mut version) {
        chosen.string(c"system-firmware-version", &version, 0);
    } else {
        version[0] = 0;
    }
    let label = vendor.unwrap_or(if manufacturer.is_some() {
        c"unlisted JEDEC ID"
    } else {
        c"readmr unavailable"
    });
    // SAFETY: The manufacturer label is static and the version always
    // includes a terminator, including after an unsuccessful request.
    unsafe {
        log_words(
            c"[pectin:sysinfo] dram-vendor-id=%u (%s) system-firmware-version=\"%s\"\n",
            &[id.into(), label.as_ptr() as u64, version.as_ptr() as u64],
        );
    }
    if verbose && firmware::version(channel, false, &mut version) {
        // SAFETY: A successful reply always terminates the version line.
        unsafe {
            log_words(
                c"[pectin:sysinfo] VideoCore firmware: %s\n",
                &[version.as_ptr() as u64],
            );
        }
    }

    // EEPROM updates replace the settings too. Retain the command's NUL.
    let mut config = [0; 1024];
    let count = firmware::config(channel, &mut config);
    if count != 0
        && let Some(bytes) = config.get(..count as usize)
    {
        chosen.data(c"bootloader-config", bytes);
    }
}

// Keep the existing /chosen reporting policy for the vma2 prototype tree.
// Certificate production status and the SEP properties stay as booted.
fn production_status(chosen: &Entry) {
    if option(c"pectin_devfused", 1) {
        // SAFETY: This diagnostic takes no format arguments.
        unsafe {
            log_words(c"[pectin:sysinfo] pectin_devfused=1: effective-production-status-ap left as booted\n", &[]);
        }
        return;
    }
    chosen.data(c"effective-production-status-ap", &1_u32.to_ne_bytes());
    // SAFETY: This diagnostic takes no format arguments.
    unsafe { log_words(c"[pectin:sysinfo] effective-production-status-ap=1\n", &[]) };
}

fn product(tree: &Tree, revision: u32, board: &BoardRevision) {
    let mut name = [0; 96];
    board.format_product_name(&mut name);
    let soc = board.decode_soc_name();
    let Some(entry) = tree.lookup(c"/product") else {
        return;
    };
    entry.string(c"product-name", &name, 0);
    entry.string(c"product-description", &name, 0);
    if let Some(soc) = soc {
        entry.string(c"product-soc-name", soc.to_bytes(), 0);
    }
    drop(entry);
    // SAFETY: Both names are terminated. Their storage remains valid
    // throughout the log, followed by the unsigned board revision.
    unsafe {
        log_words(
            c"[pectin:sysinfo] product-name=\"%s\" product-soc-name=\"%s\" (board_rev=0x%06x)\n",
            &[
                name.as_ptr() as u64,
                soc.unwrap_or(c"(unchanged)").as_ptr() as u64,
                revision.into(),
            ],
        );
    }
}

/// # Safety
/// Run during serialized board discovery with XNU's device registry and
/// unlocked mailbox channel available. The callback reads the firmware cache.
pub unsafe fn publish(channel: &Channel, revision: extern "C" fn() -> u32) {
    if DONE.load(Ordering::Relaxed) || !channel.ready() {
        return;
    }
    DONE.store(true, Ordering::Relaxed);
    let tree = Tree::get();
    if let Some(tree) = &tree {
        cpu_cluster(tree);
        chip_revision(tree);
    }
    let Some((tree, chosen)) = tree
        .as_ref()
        .and_then(|t| t.lookup(c"/chosen").map(|entry| (t, entry)))
    else {
        // SAFETY: This diagnostic takes no format arguments.
        unsafe {
            log_words(
                c"[pectin:sysinfo] IODeviceTree:/chosen not found; nothing published\n",
                &[],
            )
        };
        return;
    };
    firmware_properties(&chosen, channel);
    production_status(&chosen);

    // query_telemetry captured the revision before six unlocked reads.
    // Preserve all six requests, including when only the revision is used.
    let ready = channel.ready();
    let revision = revision();
    readings(
        |words| matches!(channel.exchange(words), Reply::Received),
        ready,
    );
    let board = BoardRevision::decode(revision);
    if let Some(board) = &board {
        let color = board.format_housing_color().map(u32::to_ne_bytes);
        chosen.data(c"housing-color", color.as_flattened());
    }
    drop(chosen);
    if let Some(board) = board {
        product(tree, revision, &board);
    }
}
