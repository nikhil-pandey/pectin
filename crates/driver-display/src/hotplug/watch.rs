// SPDX-License-Identifier: MIT
//! Monitor scheduling and connector probes from drivers/display/display_bcm2712.cpp.
#![forbid(unsafe_code)]

use super::{CONFIRM, Event, Identity, Monitor, State};
use crate::modes::Mode;

const STAND_IN_PORTS: u32 = 2;

#[repr(C)]
pub struct Schedule {
    pub interval_ms: u32,
    pub ports: [u8; 2],
    pub count: u8,
    pub stand_in: bool,
}

#[repr(C)]
pub struct Connector {
    pub desktop: Mode,
    pub port: u32,
    pub elapsed_ms: u32,
    pub edid_len: u32,
    pub secondary: bool,
    pub from_ddc: bool,
    pub has_edid: bool,
}

#[repr(C)]
pub struct Observation {
    pub id: Identity,
    pub event: Event,
    pub id_port: u8,
    pub stand_in: bool,
    pub confirm_base: bool,
}

// The first detailed timing starts at byte 54. The upper nibble of each
// combined active/blanking byte holds the top four active-pixel bits.
pub fn desktop_size(base: &[u8; 128]) -> Mode {
    let active = |lo: u8, hi: u8| u32::from(lo) | (u32::from(hi & 0xf0) << 4);
    Mode::new(active(base[56], base[58]), active(base[59], base[61]))
}

impl Monitor {
    fn stand_in(&self) -> bool {
        self.id.valid && u32::from(self.id.port) >= STAND_IN_PORTS
    }

    pub fn schedule(&self, peer: Option<&Monitor>, irq: bool, last: u32, known: bool) -> Schedule {
        let settled = self.settled() && peer.is_none_or(Monitor::settled);
        let connected = self.state == State::Connected;
        let interval_ms = if irq && settled {
            15_000
        } else if peer.is_none() && connected {
            2_000
        } else {
            1_000
        };
        // A firmware-driven display must first acquire an identity on its known port.
        let pinned = known && connected && !self.id.valid;
        let first = (last & 1) as u8;
        Schedule {
            interval_ms,
            ports: [first, first ^ 1],
            count: if pinned { 1 } else { 2 },
            stand_in: self.stand_in(),
        }
    }

    // Keep the returned identity in the ABI caller. An out-of-line result
    // buffer pulls in the freestanding memcpy, which clobbers XNU's x18.
    #[inline(always)]
    pub fn connector(
        &mut self,
        input: &Connector,
        head: Option<&[u8; 18]>,
        addon: Option<&[u8; 128]>,
    ) -> Observation {
        // An add-on first stands in when its size differs from the desktop.
        // Once active it can stay at the same size, even if its identity changes.
        let stand_in = head.is_none()
            && addon.is_some_and(|base| self.stand_in() || desktop_size(base) != input.desktop);
        let mut port = input.port;
        let identity = if stand_in {
            port = port.wrapping_add(STAND_IN_PORTS);
            addon.and_then(|base| base.first_chunk())
        } else {
            head
        };
        let id = Identity::read(identity, port);
        let event = self.probe(id.valid, id, input.elapsed_ms);
        let confirm_base = event == Event::None
            && head.is_some()
            && !input.secondary
            && !input.from_ddc
            && input.has_edid
            && input.edid_len == 128
            && self.state == State::Connected
            && self.ok_streak >= CONFIRM;

        Observation {
            id,
            event,
            id_port: port as u8,
            stand_in,
            confirm_base,
        }
    }
}
