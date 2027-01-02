// SPDX-License-Identifier: MIT
//! Native HVS window and boot scanout records from display_bcm2712.cpp.
use crate::modes::Plane;
use crate::modes::hvs::{self, BootScanout, Failure, Primary, Sample, Snapshot};
use crate::scanout::direct::Framebuffer;
use crate::scanout::publication;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use pectin_kernel_iokit::Mapping;
use pectin_platform_mailbox_channel::Channel;

#[repr(u32)]
enum Status {
    Ready = 0,
    Metadata = 1,
    Identity = 2,
    Plane = 3,
    Console = 4,
    Overlap = 5,
}

#[repr(C)]
struct Report {
    status: Status,
    item: u32,
    detail: u32,
    control: u32,
}

const _: () = {
    assert!(size_of::<BootScanout>() == 40 && align_of::<BootScanout>() == 8);
    assert!(offset_of!(BootScanout, fb) == 0 && offset_of!(BootScanout, index) == 32);
    assert!(offset_of!(BootScanout, id) == 36);
    assert!(size_of::<Snapshot>() == 16 && align_of::<Snapshot>() == 4);
    assert!(offset_of!(Snapshot, control) == 0 && offset_of!(Snapshot, head) == 4);
    assert!(offset_of!(Snapshot, status) == 8 && offset_of!(Snapshot, list) == 12);
    assert!(size_of::<Primary>() == 40 && align_of::<Primary>() == 4);
    assert!(offset_of!(Primary, words) == 0 && offset_of!(Primary, head) == 32);
    assert!(offset_of!(Primary, restore) == 36);
    assert!(Sample::Control as u32 == 0 && Sample::Head as u32 == 1);
    assert!(Sample::Active as u32 == 2 && Sample::Frame as u32 == 3);
    assert!(size_of::<Report>() == 16 && align_of::<Report>() == 4);
    assert!(offset_of!(Report, status) == 0 && offset_of!(Report, item) == 4);
    assert!(offset_of!(Report, detail) == 8 && offset_of!(Report, control) == 12);
};

fn registers(hvs: &Mapping) -> impl Fn(u32) -> u32 {
    // SAFETY: The native caller established a live 0x1a000-byte HVS bank.
    // Private callers access aligned channel registers 0..2 and list
    // indices up to 4095, plus up to seven contiguous descriptor words.
    move |offset| unsafe { hvs.read32(offset as usize) }
}

/// # Safety
/// This serialized boot call lends C0 HVS, the unlocked board channel,
/// the live console and two disjoint, zeroed scanouts. The page size must
/// be a nonzero power of two.
// SAFETY: Registration keeps all records live until both queries finish.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_boot_scanouts(
    hvs: &Mapping,
    mailbox: &Channel,
    primary: u32,
    console: &Framebuffer,
    page: u32,
    scanouts: &mut [BootScanout; 2],
) -> Report {
    let (status, item, detail, control) =
        match hvs::capture(&registers(hvs), mailbox, primary, console, page, scanouts) {
            Ok(()) => (Status::Ready, 0, 0, 0),
            Err(Failure::Metadata(index)) => (Status::Metadata, index, 0, 0),
            Err(Failure::Identity(index, id)) => (Status::Identity, index, id, 0),
            Err(Failure::Plane(port, status, ctl)) => (Status::Plane, port, status, ctl),
            Err(Failure::Console) => (Status::Console, primary, 0, 0),
            Err(Failure::Overlap) => (Status::Overlap, 0, 0, 0),
        };
    Report {
        status,
        item,
        detail,
        control,
    }
}

/// # Safety
/// Supply a live HVS mapping and the corresponding HDMI port (0 or 1).
// SAFETY: Dual-display registration requires HVS before enabling the monitor.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_c0_snapshot(hvs: &Mapping, port: u32) -> Snapshot {
    hvs::snapshot(&registers(hvs), port)
}

/// # Safety
/// Keep the same HVS window and port as the original sample. Supply private
/// writable output and hold the framebuffer lock for this second sample.
// SAFETY: The monitor takes the lock between snapshot and plane validation.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_c0_plane(
    hvs: &Mapping,
    port: u32,
    snapshot: &Snapshot,
    plane: &mut MaybeUninit<Plane>,
) -> bool {
    let mut control = 0;
    let Some(current) = snapshot.linear_plane(&registers(hvs), port, &mut control) else {
        return false;
    };
    plane.write(current);
    true
}

/// # Safety
/// Supply the live HVS mapping and the secondary HDMI port (0 or 1).
// SAFETY: The board checks the bank before registering a second display.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_cursor_slots_free(
    hvs: &Mapping,
    secondary_dram: bool,
    secondary_port: u32,
) -> bool {
    hvs::slots_free(
        &registers(hvs),
        secondary_dram,
        secondary_port,
        publication::first(true),
        publication::end(true),
    )
}

/// # Safety
/// Supply the live HVS device, a channel in 0..3 and a valid register selector.
// SAFETY: The native driver samples one register at each original call site.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_hvs_sample(
    hvs: &Mapping,
    later: bool,
    index: u32,
    field: Sample,
) -> u32 {
    hvs::sample(&registers(hvs), later, index, field)
}

/// # Safety
/// Supply the live HVS mapping and one of the three channels.
// SAFETY: The native retry loop owns its local snapshot through logging.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_cursor_snapshot(
    hvs: &Mapping,
    later: bool,
    index: u32,
) -> Snapshot {
    hvs::cursor_snapshot(&registers(hvs), later, index)
}

/// # Safety
/// Supply a mapped HVS bank, a snapshot and disjoint initialized outputs.
// SAFETY: The probe lends only its stack locals. The last candidate address
// survives failed attempts for IORegistry reporting.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_cursor_primary(
    hvs: &Mapping,
    snapshot: &Snapshot,
    framebuffer: u32,
    second: u32,
    last: &mut u32,
    primary: &mut Primary,
) -> bool {
    snapshot.cursor_primary(&registers(hvs), framebuffer, second, last, primary)
}
