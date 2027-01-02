// SPDX-License-Identifier: MIT
//! Cached display register windows from drivers/display/{display_apertures,
//! display_session}.hpp at 8d93c49b. The shared HDMI lock covers all access.
#![forbid(unsafe_code)]

use super::drive::Engine;

pub trait Mapper {
    type Window;

    // Shared order is HVS, HD, DVP controller. Each connector then maps
    // its PixelValve, HDMI, DVP, PHY, rate manager, packet RAM and CSC.
    fn shared(&self) -> &[Self::Window; 3];
    fn ports(&self) -> &[[Self::Window; 7]; 2];
    fn chip_id(&self) -> u32;
    fn valid(&self, window: &Self::Window) -> bool;
    fn map(&self, window: &Self::Window) -> bool;
}

fn ensure<B: Mapper>(io: &B, window: &B::Window) -> bool {
    // A successful map with no usable view must remain retryable.
    io.valid(window) || (io.map(window) && io.valid(window))
}

fn shared(io: &impl Mapper) -> bool {
    io.shared().iter().all(|window| ensure(io, window))
}

impl Engine {
    pub fn supported(&mut self, io: &impl Mapper) -> bool {
        if self.chip == 0 {
            if !ensure(io, &io.shared()[0]) {
                return false;
            }
            self.chip = io.chip_id() as u8;
        }
        matches!(self.chip, 0x53 | 0x54) && shared(io)
    }

    pub fn request(&mut self, io: &impl Mapper, port: u32) -> bool {
        let Some(windows) = io.ports().get(port as usize) else {
            return false;
        };
        // The original per-port acquisition rechecked all shared views
        // after the silicon query. Preserve this order on retries.
        if !self.supported(io) || !shared(io) {
            return false;
        }
        let ready = windows.iter().all(|window| ensure(io, window));
        self.ready[port as usize] = ready;
        ready
    }
}
