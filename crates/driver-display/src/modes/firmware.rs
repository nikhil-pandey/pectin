// SPDX-License-Identifier: MIT
//! Firmware display queries and boot framebuffer choice from
//! display_bcm2712.cpp and vc_mailbox.cpp at 34eecb81.
#![forbid(unsafe_code)]

use super::Mode;
use crate::hotplug::port_for_display_id;
use core::mem::MaybeUninit;
use pectin_platform_mailbox_channel::display::{self, Diagnostic, Framebuffer};
use pectin_platform_mailbox_channel::{Channel, Mailbox, Reply, property};

fn send(mailbox: &impl Mailbox) -> impl FnMut(&mut [u32]) -> bool {
    |words| matches!(mailbox.exchange(words), Reply::Received)
}

pub fn count(mailbox: &impl Mailbox) -> u32 {
    match property::request(0x40013, 0, 0, send(mailbox)) {
        Some([count, _]) if count != 0 => count,
        _ => 1,
    }
}

#[repr(C)]
pub struct Connector {
    pub id: u32,
    pub port: i32,
}

// Firmware indices are compacted. Index zero can select either DDC bus.
pub fn primary(mailbox: &impl Mailbox) -> Connector {
    match property::display_id(0, send(mailbox)) {
        Some(id) => Connector {
            id,
            port: port_for_display_id(id),
        },
        None => Connector { id: 0, port: -1 },
    }
}

#[repr(C)]
pub struct Console {
    pub address: u64,
    pub stride: u64,
    pub width: u64,
    pub height: u64,
    pub depth: u64,
}

#[repr(C)]
pub struct Choice {
    pub mode: Mode,
    pub adopt: bool,
}

fn physical_size(mailbox: &impl Mailbox) -> Option<Mode> {
    let [width, height] = property::request(0x40003, 0, 0, send(mailbox))?;
    let mode = Mode::new(width, height);
    mode.valid().then_some(mode)
}

impl Console {
    pub fn choose(
        &self,
        boot: Mode,
        preferred: Mode,
        count: u32,
        mailbox: &impl Mailbox,
        supported: impl FnOnce() -> bool,
    ) -> Choice {
        let low = self.address != 0 && self.address < 0x4000_0000;
        let packed = self.depth == 32 && self.stride >= self.width.wrapping_mul(4);
        let bounded =
            low && (640..=3840).contains(&self.width) && (480..=2160).contains(&self.height);
        let console = Mode::new(self.width as u32, self.height as u32);
        // Stage-1 precedes the firmware size query only at 1024x720 or
        // higher and with a valid 32-bit pitch. The later check is looser.
        let mode = if boot.width != 0 {
            boot
        } else if preferred.valid() {
            preferred
        } else if bounded && self.width >= 1024 && self.height >= 720 && packed {
            console
        } else if let Some(physical) = physical_size(mailbox) {
            physical
        } else if bounded {
            console
        } else {
            Mode::new(1920, 1080)
        };

        // Adoption has no upper resolution limit. Only a single display
        // with a different mode needs to enter the HDMI programming lock.
        let valid = low && self.width >= 640 && self.height >= 480 && packed;
        let matches = self.width == u64::from(mode.width) && self.height == u64::from(mode.height);
        let adopt = valid && (matches || count >= 2 || supported());
        Choice { mode, adopt }
    }
}

// A failed VSYNC request still permits the offset update. Each property
// acquires and releases the mailbox independently under the display lock.
pub fn flip(mailbox: &impl Mailbox, wait: bool, y: u32) {
    if wait {
        let _ = property::request(0x4800e, 0, 0, send(mailbox));
    }
    let _ = property::request(0x48009, 0, y, send(mailbox));
}

// Single buffering keeps the scanout within the legacy VideoCore heap.
// HVS6's second buffer lives in XNU DRAM. Preserve the last response even
// when the driver refuses a substituted mode or a range outside low RAM.
pub fn allocate(
    channel: &Channel,
    requested: Mode,
    boot: bool,
    mut publish: impl FnMut(Framebuffer),
    mut report: impl FnMut(Diagnostic),
) -> bool {
    let mut attempt = |mode: Mode| {
        if !channel.ready() {
            return false;
        }
        let Some(fb) = display::framebuffer(
            mode.width,
            mode.height,
            32,
            false,
            send(channel),
            &mut report,
        ) else {
            return false;
        };
        // The EL2 stub is at 0x40080000. Retain the 1 GiB boundary and
        // reject a silent firmware fallback such as 640x480 for an ultrawide.
        let accepted = fb.width == mode.width
            && fb.height == mode.height
            && fb.address != 0
            && fb.size != 0
            && fb.address + u64::from(fb.size) <= 0x4000_0000;
        publish(fb);
        accepted
    };
    let hd = Mode::new(1920, 1080);
    // Hot-plug already supplies individual candidates and logs each reply.
    attempt(requested)
        || (boot && ((requested != hd && attempt(hd)) || attempt(Mode::new(1024, 768))))
}

pub fn edid(mailbox: &impl Mailbox, output: Option<&mut [MaybeUninit<u8>; 128]>) -> bool {
    display::edid(0, output, send(mailbox))
}

pub fn blank(channel: &Channel, selected: bool, index: u32, blank: bool) -> bool {
    if selected {
        channel.blank_selected(index, blank)
    } else {
        property::request(0x40002, u32::from(blank), 0, send(channel)).is_some()
    }
}
