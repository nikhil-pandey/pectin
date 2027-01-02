// SPDX-License-Identifier: MIT
//! Native display startup and the legacy software page flip.
use crate::link_ffi::Device;
use crate::modes::Mode;
use crate::modes::firmware::{self, Choice, Connector, Console};
use core::mem::{align_of, offset_of, size_of};
use pectin_platform_mailbox_channel::Channel;

const _: () = {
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
