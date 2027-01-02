// SPDX-License-Identifier: MIT
//! Native display startup and the legacy software page flip.
use crate::link_ffi::Device;
use crate::modes::Mode;
use crate::modes::firmware::{self, Choice, Connector, Console};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use pectin_platform_mailbox_channel::Channel;
use pectin_platform_mailbox_channel::display::{Diagnostic, Framebuffer};

const _: () = {
    assert!(size_of::<Framebuffer>() == 32 && align_of::<Framebuffer>() == 8);
    assert!(offset_of!(Framebuffer, address) == 0 && offset_of!(Framebuffer, size) == 8);
    assert!(offset_of!(Framebuffer, width) == 12 && offset_of!(Framebuffer, height) == 16);
    assert!(offset_of!(Framebuffer, virtual_height) == 20);
    assert!(offset_of!(Framebuffer, pitch) == 24 && offset_of!(Framebuffer, depth) == 28);
    assert!(size_of::<Diagnostic>() == 48 && align_of::<Diagnostic>() == 4);
    assert!(offset_of!(Diagnostic, width) == 0 && offset_of!(Diagnostic, height) == 4);
    assert!(offset_of!(Diagnostic, double_buffer) == 8 && offset_of!(Diagnostic, success) == 12);
    assert!(
        offset_of!(Diagnostic, response) == 16 && offset_of!(Diagnostic, physical_status) == 20
    );
    assert!(
        offset_of!(Diagnostic, physical_width) == 24
            && offset_of!(Diagnostic, physical_height) == 28
    );
    assert!(offset_of!(Diagnostic, allocation_status) == 32 && offset_of!(Diagnostic, base) == 36);
    assert!(offset_of!(Diagnostic, size) == 40 && offset_of!(Diagnostic, pitch) == 44);
    assert!(size_of::<Connector>() == 8 && align_of::<Connector>() == 4);
    assert!(offset_of!(Connector, id) == 0 && offset_of!(Connector, port) == 4);
    assert!(size_of::<Console>() == 40 && align_of::<Console>() == 8);
    assert!(offset_of!(Console, address) == 0 && offset_of!(Console, stride) == 8);
    assert!(offset_of!(Console, width) == 16 && offset_of!(Console, height) == 24);
    assert!(offset_of!(Console, depth) == 32);
    assert!(size_of::<Choice>() == 12 && align_of::<Choice>() == 4);
    assert!(offset_of!(Choice, mode) == 0 && offset_of!(Choice, adopt) == 8);
};

/// # Safety
/// Supply the board property channel outside its lock.
// SAFETY: Startup and the hot-plug worker retain the boot channel.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_count(channel: &Channel) -> u32 {
    if channel.ready() {
        firmware::count(channel)
    } else {
        1
    }
}

/// # Safety
/// Supply the board property channel outside its lock.
// SAFETY: The native owner queries the primary connector at boot.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_primary(channel: &Channel) -> Connector {
    firmware::primary(channel)
}

/// # Safety
/// Lend the boot-owned channel and display device outside both locks.
/// Supply the console snapshot with a zero address on query failure.
// SAFETY: Registration holds its local console until the choice is returned.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_boot_choice(
    channel: &Channel,
    device: &Device,
    console: &Console,
    boot: Mode,
    preferred: Mode,
    count: u32,
) -> Choice {
    console.choose(boot, preferred, count, channel, || device.supported())
}

/// # Safety
/// Supply the boot property channel outside its lock.
// SAFETY: The software framebuffer owner keeps its display lock throughout.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_firmware_flip(channel: &Channel, wait: bool, y: u32) {
    firmware::flip(channel, wait, y);
}

/// # Safety
/// Supply the unlocked channel and two disjoint writable output records.
// SAFETY: Registration runs before the hot-plug worker starts. The single
// worker alone uses the saved diagnostics after startup.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_allocate(
    channel: &Channel,
    requested: Mode,
    boot: bool,
    output: &mut MaybeUninit<Framebuffer>,
    diagnostic: &mut MaybeUninit<Diagnostic>,
) -> bool {
    firmware::allocate(
        channel,
        requested,
        boot,
        |record| {
            output.write(record);
        },
        |report| {
            diagnostic.write(report);
        },
    )
}

/// # Safety
/// Supply the unlocked channel and a null or separate writable EDID block.
// SAFETY: Native callers supply 128 bytes at minimum and need not initialize them.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_firmware_edid(
    channel: &Channel,
    output: Option<&mut [MaybeUninit<u8>; 128]>,
) -> bool {
    firmware::edid(channel, output)
}

/// # Safety
/// Supply the unlocked board property channel.
// SAFETY: The display owner releases the framebuffer and tint locks first.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_display_blank(
    channel: &Channel,
    selected: bool,
    index: u32,
    blank: bool,
) -> bool {
    firmware::blank(channel, selected, index, blank)
}
