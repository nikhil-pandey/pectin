// SPDX-License-Identifier: MIT
//! Software scanout and centered boot copies from drivers/display/{scanout,
//! software_frame,display_firmware_scanout}.hpp at bffb5666.
#![forbid(unsafe_code)]

use super::{Layer, Raster, Rect, Samples, bgra, drawable, over, software_frame};

// Offsets are bytes. The native owner keeps both mappings and performs
// the shared accesses, including bulk copies and volatile background fills.
pub enum Access {
    Source(u64),
    Destination(u64),
    Write(u64, u32),
    Copy32 {
        from: u64,
        to: u64,
        count: u32,
        alpha: u32,
    },
    Copy64 {
        from: u64,
        to: u64,
        count: u32,
        alpha: u64,
    },
    Clear32 {
        to: u64,
        count: u32,
        pixel: u32,
    },
    Clear64 {
        to: u64,
        count: u32,
        pixel: u64,
    },
}

pub struct Canvas {
    pub source: Raster,
    pub target: Raster,
    pub bytes: u64,
    pub input: usize,
    pub output: usize,
}

const ALPHA: u32 = 0xff00_0000;
const PAIR: u64 = 0x1_0000_0001;

impl Canvas {
    // A clear leaves an odd last pixel alone. A padded row may alternate
    // between word and doubleword alignment on consecutive lines.
    pub fn clear(&self, rgba: u32, access: &mut impl FnMut(Access) -> u32) {
        if self.output == 0 {
            return;
        }
        let pixel = bgra(rgba);
        for y in 0..self.target.height {
            let to = u64::from(y) * u64::from(self.target.pitch);
            if self.output.wrapping_add(to as usize) & 7 != 0 {
                access(Access::Clear32 {
                    to,
                    count: self.target.width & !1,
                    pixel,
                });
            } else {
                access(Access::Clear64 {
                    to,
                    count: self.target.width / 2,
                    pixel: u64::from(pixel) * PAIR,
                });
            }
        }
    }

    fn opaque_row(
        &self,
        mut from: u64,
        mut to: u64,
        mut width: u32,
        access: &mut impl FnMut(Access) -> u32,
    ) {
        let src = self.input.wrapping_add(from as usize);
        let dst = self.output.wrapping_add(to as usize);
        if (src | dst) & 7 == 0 {
            let count = width / 2;
            if count != 0 {
                access(Access::Copy64 {
                    from,
                    to,
                    count,
                    alpha: u64::from(ALPHA) * PAIR,
                });
            }
            if width & 1 == 0 {
                return;
            }
            let complete = u64::from(count) * 8;
            from += complete;
            to += complete;
            width = 1;
        }
        access(Access::Copy32 {
            from,
            to,
            count: width,
            alpha: ALPHA,
        });
    }

    pub fn draw(
        &self,
        from: Rect,
        to: Rect,
        opaque: bool,
        background: Option<u32>,
        access: &mut impl FnMut(Access) -> u32,
    ) -> bool {
        if self.input == 0
            || self.output == 0
            || (self.input | self.output) & 3 != 0
            || !drawable(self.source, self.bytes, self.target, from, to)
        {
            return false;
        }
        let width = to.width as u32;
        let height = to.height as u32;
        if let Some(rgba) = background
            && (width != self.target.width || height != self.target.height)
        {
            self.clear(rgba, access);
        }
        let mut vertical = Samples::new(from.height as u32, height);
        for y in 0..height {
            let src = u64::from(from.y as u32 + vertical.index) * u64::from(self.source.pitch)
                + from.x as u64 * 4;
            let dst = u64::from(to.y as u32 + y) * u64::from(self.target.pitch) + to.x as u64 * 4;
            if opaque && from.width == to.width {
                self.opaque_row(src, dst, width, access);
            } else {
                let mut horizontal = Samples::new(from.width as u32, width);
                for x in 0..width {
                    let pixel = access(Access::Source(src + u64::from(horizontal.index) * 4));
                    let out = dst + u64::from(x) * 4;
                    if opaque || pixel >> 24 == 255 {
                        access(Access::Write(out, pixel | ALPHA));
                    } else if pixel >> 24 != 0 {
                        let old = access(Access::Destination(out));
                        access(Access::Write(out, over(pixel, old)));
                    }
                    horizontal.advance();
                }
            }
            vertical.advance();
        }
        true
    }

    // Align centers without scaling. DMA allocation already cleared the margins.
    pub fn copy_boot_frame(&self, access: &mut impl FnMut(Access) -> u32) -> bool {
        let width = self.source.width.min(self.target.width);
        let height = self.source.height.min(self.target.height);
        let center = |raster: Raster| Rect {
            x: (raster.width / 2 - width / 2) as i32,
            y: (raster.height / 2 - height / 2) as i32,
            width: width as i32,
            height: height as i32,
        };
        self.draw(center(self.source), center(self.target), true, None, access)
    }
}

#[repr(C)]
#[derive(Default)]
pub struct SoftwareFrame {
    pub planes: [Layer; 3],
    pub count: u32,
    pub background: u32,
    pub painted: bool,
}

impl SoftwareFrame {
    // The routed 26B131 record has different offsets. Never interpret it
    // as a legacy frame or borrow an incomplete request prefix.
    pub fn decode<'a>(&mut self, bytes: u32, input: impl FnOnce() -> Option<&'a [u32; 0x108 / 4]>) {
        self.count = 0;
        self.painted = false;
        if bytes >= 0x108
            && bytes != 0x6e0
            && let Some(words) = input()
        {
            self.count = software_frame(words, &mut self.planes, &mut self.background);
        }
    }

    // Only the first accepted plane clears the background and makes the
    // frame eligible for a page flip.
    pub fn paint(
        &mut self,
        canvas: &Canvas,
        plane: &Layer,
        access: &mut impl FnMut(Access) -> u32,
    ) -> bool {
        let from = plane.crop.extent(canvas.source.width, canvas.source.height);
        let to = plane
            .destination
            .extent(canvas.target.width, canvas.target.height);
        let ok = canvas.draw(
            from,
            to,
            !self.painted,
            (!self.painted).then_some(self.background),
            access,
        );
        self.painted |= ok;
        ok
    }
}
