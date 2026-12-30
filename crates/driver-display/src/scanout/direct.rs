// SPDX-License-Identifier: MIT
//! WindowServer direct scanout requests and responses on the V3D connection.
use super::Colors;
use core::mem::MaybeUninit;

// The original framebuffer and flip selectors predate the WindowServer
// protocol. A flip can succeed without output and either query defaults
// to the primary display unless the full 64-bit argument equals one.
#[repr(C)]
pub struct Request {
    pub argument: u64,
    pub words: u32,
    pub valid: bool,
}

impl Request {
    pub fn decode(selector: u32, input: Option<u64>, capacity: u32) -> Self {
        const FRAMEBUFFER_INFO: u32 = 9;
        const FRAMEBUFFER_VA: u32 = 10;
        const ACQUIRE: u32 = 16;
        const FLIP: u32 = 17;
        let (argument, words) = match (selector, input) {
            (FRAMEBUFFER_INFO, port) if capacity >= 5 => {
                (u64::from(port == Some(1)), capacity.min(6))
            }
            (FRAMEBUFFER_VA, port) if capacity >= 3 => (u64::from(port == Some(1)), 3),
            (ACQUIRE, Some(timeout)) if capacity >= 4 => (timeout.min(200_000), capacity.min(5)),
            (FLIP, Some(index)) => (u64::from(index as u32), capacity.min(1)),
            _ => {
                return Self {
                    argument: 0,
                    words: 0,
                    valid: false,
                };
            }
        };
        Self {
            argument,
            words,
            valid: true,
        }
    }
}

#[repr(C)]
pub struct Framebuffer {
    pub physical: u64,
    pub width: u32,
    pub height: u32,
    pub stride: u32,
    pub size: u32,
    pub hdr_white: u32,
}

impl Framebuffer {
    // Clients use the generation to detect a replaced framebuffer. Never
    // publish the physical address in its place.
    pub fn reply(&self, generation: u32, out: &mut [MaybeUninit<u64>]) {
        if let [id, width, height, stride, size, extra @ ..] = out {
            id.write(generation.into());
            width.write(self.width.into());
            height.write(self.height.into());
            stride.write(self.stride.into());
            size.write(self.size.into());
            if let Some(white) = extra.first_mut() {
                white.write(self.hdr_white.into());
            }
        }
    }
}

#[repr(u32)]
pub enum Action {
    Acquire,
    Drawn,
    Failed,
    Untouched,
    Forget,
    Open,
    Close,
    Swapped,
    Display,
    WaitTint,
    Again,
    Tint,
    Redisplay,
}

#[repr(C)]
pub struct Command {
    pub action: Action,
    pub surface: u32,
    // Width, height and pitch for acquisition. The same wire positions carry
    // the ticket, completion sequence or conversion information in other calls.
    pub value: u32,
    pub argument: u32,
    pub detail: u32,
    pub display: u32,
}

pub fn decode(input: &[u64], capacity: u32, out: &mut MaybeUninit<Command>) -> Option<()> {
    use Action::*;

    if input.len() < 3 {
        return None;
    }
    // All six positions are checked even for operations using only three.
    // Later words are ignored. Optional positions default to zero.
    let mut words = [0; 6];
    for (word, &value) in words.iter_mut().zip(input) {
        *word = u32::try_from(value).ok()?;
    }
    let [op, surface, value, argument, detail, port] = words;
    let (action, display) = match op {
        0 if input.len() >= 5 && capacity >= 15 => (Acquire, port),
        1 => (Drawn, detail),
        2 if argument == 1 => (Untouched, detail),
        2 => (Failed, detail),
        3 => (Forget, 0),
        4 if capacity >= 1 => (Open, 0),
        5 => (Close, 0),
        6 if capacity >= 1 => (Swapped, 0),
        7 if capacity >= 1 => (Display, 0),
        8 if input.len() >= 4 && capacity >= 3 => (WaitTint, 0),
        9 if input.len() >= 5 && capacity >= 15 => (Again, port),
        10 if input.len() >= 5 && capacity >= 12 => (Tint, detail),
        11 if input.len() >= 6 => (Redisplay, port),
        _ => return None,
    };
    out.write(Command {
        action,
        surface,
        value,
        argument,
        detail,
        display,
    });
    Some(())
}

impl Colors {
    // Write straight to the IOKit output. Copying a temporary array can
    // pull in a compiler memcpy that uses the kernel's reserved x18.
    fn write_color(&self, words: &mut [MaybeUninit<u64>; 10]) {
        let (rows, _) = self.matrix.m.as_chunks::<3>();
        let (output, _) = words.as_chunks_mut::<3>();
        for ([r, g, b], &[red, green, blue]) in output.iter_mut().zip(rows) {
            r.write(red as u64);
            g.write(green as u64);
            b.write(blue as u64);
        }
        words[9].write(self.tone().into());
    }

    pub fn tint_reply(&self, tint: u32, white: u32, out: &mut [MaybeUninit<u64>; 12]) {
        let [id, nits, color @ ..] = out;
        id.write(tint.into());
        nits.write(white.into());
        self.write_color(color);
    }
}

#[repr(C)]
pub struct ScanoutBuffer {
    pub index: u32,
    pub front: u32,
    pub physical: u64,
    pub size: u32,
    pub hdr_white: u32,
    pub tint: u32,
    pub colors: Colors,
}

impl ScanoutBuffer {
    pub fn acquired(&self, address: u32, handle: u32, out: &mut [MaybeUninit<u64>]) {
        if let [index, gpu_va, size, front, extra @ ..] = out {
            index.write(self.index.into());
            gpu_va.write(address.into());
            size.write(self.size.into());
            front.write(self.front.into());
            if let Some(bo) = extra.first_mut() {
                bo.write(handle.into());
            }
        }
    }

    pub fn reply(&self, lost: bool, address: u32, handle: u32, out: &mut [MaybeUninit<u64>; 15]) {
        let [header, gpu_va, size, bo, tint, color @ ..] = out;
        // The original header is packed in 32 bits before extending it.
        header.write((self.index | (u32::from(lost) << 8) | (self.hdr_white << 16)).into());
        gpu_va.write(address.into());
        size.write(self.size.into());
        bo.write(handle.into());
        tint.write(self.tint.into());
        self.colors.write_color(color);
    }
}
