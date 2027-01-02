// SPDX-License-Identifier: MIT
//! Firmware scanout and secondary cursor admission from
//! drivers/display/display_bcm2712.cpp at c3478aad.
#![forbid(unsafe_code)]

use super::{Mode, Plane, Settings, disjoint, firmware_scanout};
use crate::hotplug::port_for_display_id;
use crate::link::{LIST_BASE, channel};
use crate::scanout::direct::Framebuffer;
use pectin_platform_mailbox_channel::{Mailbox, Reply, property};

const LIST_MASK: u32 = 0xfff;
const END: u32 = 1 << 31;
const VALID: u32 = 1 << 30;
const ENABLED: u32 = 1 << 31;
const _: () = {
    assert!(LIST_BASE + 32 * 4 == 0x4080);
    // Firmware snapshots fit in list RAM. The cursor probe reads eight
    // contiguous words even when the candidate begins at the final index.
    assert!(LIST_BASE + (LIST_MASK + 8) * 4 <= 0x1a000);
};

#[repr(C)]
pub struct Snapshot {
    pub control: u32,
    pub head: u32,
    pub status: u32,
    pub list: u32,
}

pub fn snapshot(read: &impl Fn(u32) -> u32, port: u32) -> Snapshot {
    let registers = channel(false, port);
    Snapshot {
        control: read(registers.control0),
        head: read(registers.head) & LIST_MASK,
        status: read(registers.status),
        list: read(registers.active) & LIST_MASK,
    }
}

// The cursor probe at 01db47e5 samples status before LPTRS. Unlike the
// firmware path, it rejects an out-of-range active head instead of masking it.
pub fn cursor_snapshot(read: &impl Fn(u32) -> u32, later: bool, index: u32) -> Snapshot {
    let registers = channel(later, index);
    let control = read(registers.control0);
    let status = read(registers.status);
    let head = read(registers.head) & LIST_MASK;
    let list = read(registers.active);
    Snapshot {
        control,
        head,
        status,
        list,
    }
}

#[repr(C)]
pub struct Primary {
    pub words: [u32; 8],
    pub head: u32,
    pub restore: bool,
}

#[repr(u32)]
pub enum Sample {
    Control,
    Head,
    Active,
    Frame,
}

pub fn sample(read: &impl Fn(u32) -> u32, later: bool, index: u32, field: Sample) -> u32 {
    let registers = channel(later, index);
    match field {
        Sample::Control => read(registers.control0),
        Sample::Head => read(registers.head),
        Sample::Active => read(registers.active),
        Sample::Frame => (read(registers.status) >> 16) & 0x3f,
    }
}

impl Snapshot {
    pub fn cursor_primary(
        &self,
        read: &impl Fn(u32) -> u32,
        framebuffer: u32,
        second: u32,
        last: &mut u32,
        primary: &mut Primary,
    ) -> bool {
        if self.control & ENABLED == 0 {
            return false;
        }
        for (index, head) in [self.list, self.head].into_iter().enumerate() {
            if head > LIST_MASK || (index == 1 && head == self.list) {
                continue;
            }
            let base = LIST_BASE + 4 * head;
            for (i, word) in primary.words.iter_mut().enumerate() {
                *word = read(base + 4 * i as u32);
            }
            let low = primary.words[6];
            *last = low;
            // Firmware can use a VideoCore bus alias for the framebuffer.
            // The second scanout must match all 32 low address bits.
            let first = low == framebuffer || (low & 0x3fff_ffff) == (framebuffer & 0x3fff_ffff);
            let alternate = second != 0 && low == second;
            if primary.words[0] & VALID != 0 && (first || alternate) {
                primary.head = head;
                primary.restore = alternate && !first;
                return true;
            }
        }
        false
    }

    // The firmware scanout must be linear, unscaled RGBA8888. Preserve the
    // first control word for diagnostics even if the subsequent reads fail.
    pub fn linear_plane(
        &self,
        read: &impl Fn(u32) -> u32,
        port: u32,
        control: &mut u32,
    ) -> Option<Plane> {
        const ADDRESS_MODE: u32 = 7 << 20;
        const UNITY: u32 = 1 << 15;
        const FORMAT: u32 = 0x1f;
        const RGBA8888: u32 = 7;
        const AXIS_MASK: u32 = 0x1fff;
        const WORDS: u32 = 8;

        if self.control & ENABLED == 0
            || (self.status >> 13) & 3 < 2
            || self.list > LIST_MASK + 1 - WORDS
        {
            return None;
        }
        let base = LIST_BASE + 4 * self.list;
        *control = read(base);
        let next = (*control >> 24) & 0x3f;
        if *control & (END | VALID | ADDRESS_MODE | UNITY | FORMAT) != VALID | UNITY | RGBA8888
            || next < WORDS
        {
            return None;
        }

        let size = read(base + 3 * 4);
        let high = read(base + 5 * 4);
        let low = read(base + 6 * 4);
        let pitch = read(base + 7 * 4) & 0x1ffff;
        // Re-read all four channel registers before checking the descriptor.
        if snapshot(read, port).list != self.list || read(base) != *control {
            return None;
        }
        Some(Plane {
            address: (u64::from(high & 0xff) << 32) | u64::from(low),
            mode: Mode::new((size & AXIS_MASK) + 1, ((size >> 16) & AXIS_MASK) + 1),
            pitch,
        })
    }
}

// GET_DISPLAY_SETTINGS from crates/platform-mailbox/src/display.rs at
// c3478aad. A zero request length and an index select the firmware entry
// without changing the current SET_DISPLAY_NUM selection.
fn settings(mailbox: &impl Mailbox, index: u32) -> Option<Settings> {
    const TAG: u32 = 0x40014;
    const CAPACITY: u32 = 64;
    let mut words = [0; 6 + CAPACITY as usize / 4];
    words[5] = index;
    if !property::single(&mut words, TAG, 0, false, |w| {
        matches!(mailbox.exchange(w), Reply::Received)
    }) || !property::frame(&words, TAG, CAPACITY, 7 * 4)
        || words[4] & 0x7fff_ffff > CAPACITY
        || words[5] != index
    {
        return None;
    }
    Some(Settings {
        mode: Mode::new(words[6], words[7]),
        depth: words[8],
        pitch: words[9],
        virtual_size: Mode::new(words[10], words[11]),
    })
}

#[repr(C)]
pub struct BootScanout {
    pub fb: Framebuffer,
    pub index: u32,
    pub id: u32,
}

pub enum Failure {
    Metadata(u32),
    Identity(u32, u32),
    Plane(u32, u32, u32),
    Console,
    Overlap,
}

pub fn capture(
    read: &impl Fn(u32) -> u32,
    mailbox: &impl Mailbox,
    primary: u32,
    console: &Framebuffer,
    page: u32,
    scanouts: &mut [BootScanout; 2],
) -> Result<(), Failure> {
    for index in 0..2 {
        let id = property::display_id(index, |w| matches!(mailbox.exchange(w), Reply::Received))
            .ok_or(Failure::Metadata(index))?;
        let mode = settings(mailbox, index).ok_or(Failure::Metadata(index))?;
        let port = port_for_display_id(id) as u32;
        let Some(target) = scanouts.get_mut(port as usize).filter(|s| s.id == 0) else {
            return Err(Failure::Identity(index, id));
        };

        // On BCM2712 the HDMI port number selects the matching HVS channel.
        let channel = snapshot(read, port);
        let mut control = 0;
        target.fb = channel
            .linear_plane(read, port, &mut control)
            .and_then(|plane| firmware_scanout(&mode, &plane, page))
            .ok_or(Failure::Plane(port, channel.status, control))?;
        target.index = index;
        target.id = id;
    }

    let Some(first) = scanouts.get(primary as usize) else {
        return Err(Failure::Console);
    };
    if first.index != 0
        || first.fb.physical != console.physical
        || first.fb.width != console.width
        || first.fb.height != console.height
        || first.fb.stride != console.stride
    {
        return Err(Failure::Console);
    }
    let [a, b] = scanouts;
    if !disjoint(a.fb.physical, a.fb.size, b.fb.physical, b.fb.size, page) {
        return Err(Failure::Overlap);
    }
    Ok(())
}

// The primary cursor may already own the preceding three slots. Inspect
// both lists, even if their start addresses are equal.
pub fn slots_free(
    read: &impl Fn(u32) -> u32,
    secondary_dram: bool,
    secondary_port: u32,
    first: u32,
    end: u32,
) -> bool {
    for port in 0..3 {
        if secondary_dram && port == secondary_port {
            continue;
        }
        let channel = snapshot(read, port);
        if channel.control & ENABLED == 0 {
            continue;
        }
        for start in [channel.head, channel.list] {
            let mut word = start;
            let mut terminated = false;
            for _ in 0..16 {
                if word > LIST_MASK {
                    break;
                }
                if word >= first && word < end {
                    return false;
                }
                let control = read(LIST_BASE + word * 4);
                if control & END != 0 || control & VALID == 0 {
                    terminated = true;
                    break;
                }
                let length = (control >> 24) & 0x3f;
                if length == 0 || (word < end && word + length > first) {
                    return false;
                }
                word += length;
            }
            if !terminated {
                return false;
            }
        }
    }
    true
}
