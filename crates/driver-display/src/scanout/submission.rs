// SPDX-License-Identifier: MIT
//! The 26B131 four-layer swap record from display_bcm2712.cpp and
//! cursor.hpp at 143a8a5f. The native owner retains the IOSurface mappings.
#![forbid(unsafe_code)]

use super::{Cursor, CursorShape, Raster, Rect, destination};

const CURSOR: usize = 3;
const LAYERS: usize = CURSOR + 1;
const _: () = {
    assert!(0x9c + 4 * LAYERS == 0xac);
    assert!(0x10c + 16 * LAYERS == 0x14c);
};

#[repr(C)]
pub struct Submission {
    pub updates: u32,
    pub surfaces: [u32; LAYERS],
    pub desktop: Rect,
    pub cursor: Cursor,
    pub move_cursor: bool,
}

impl Submission {
    pub fn decode(&mut self, record: &[u32; 0x154 / 4], routed: bool) -> bool {
        self.updates = record[0x14c / 4];
        let enabled = self.updates & !record[0x150 / 4];
        for (layer, surface) in self.surfaces.iter_mut().enumerate() {
            *surface = if enabled & (1 << layer) != 0 {
                record[0x9c / 4 + layer]
            } else {
                0
            };
            // Only the desktop and the cursor have hardware planes.
            if routed && layer != 0 && layer != CURSOR && *surface != 0 {
                return false;
            }
        }
        if self.surfaces[0] != 0 {
            self.desktop = destination(record, 0);
        }
        // A desktop-only flip keeps the previous image. An explicit
        // disable still submits a cursor with no surface to hide the plane.
        self.move_cursor = self.updates & (1 << CURSOR) != 0;
        if self.move_cursor {
            self.cursor = Cursor::read(record);
        }
        true
    }

    // The client lock may have been dropped during desktop presentation.
    // Preserve the live IDs of all layers untouched by this submission.
    pub fn remember(&self, previous: &mut [u32; LAYERS]) {
        for (layer, surface) in previous.iter_mut().enumerate() {
            if self.updates & (1 << layer) != 0 {
                *surface = self.surfaces[layer];
            }
        }
    }
}

impl Cursor {
    pub fn visible(&self, address: usize, image: Raster, bytes: u64, format: u32) -> bool {
        self.surface != 0 && address != 0 && address & 3 == 0 && self.accepts(image, bytes, format)
    }
}

impl CursorShape {
    // Preserve the cached pixels and source dimensions across a hide.
    pub fn hide(&mut self) -> u32 {
        if self.rect.width == 0 {
            return 0;
        }
        self.rect = Rect::default();
        1
    }
}

impl Rect {
    pub fn place(&mut self, area: Rect, width: u32, height: u32, native: bool) -> bool {
        // Firmware modes may not map logical coordinates to output pixels 1:1.
        let inset = if native {
            area.inset(width, height)
        } else {
            Rect::default()
        };
        if *self == inset {
            return false;
        }
        *self = inset;
        true
    }
}
