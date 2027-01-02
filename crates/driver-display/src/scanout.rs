// SPDX-License-Identifier: MIT
//! Display policy for the two BCM2712 ports. C++ owns the IOSurface mappings,
//! presentation locks and the lifetime of the active list.

#![forbid(unsafe_code)]

use crate::{hdr, link};
use core::sync::atomic::{AtomicBool, Ordering};

pub mod direct;
#[cfg(test)]
mod tests;

#[repr(C)]
#[derive(Clone, Copy, Default, PartialEq, Eq)]
pub struct Rect {
    x: i32,
    y: i32,
    width: i32,
    height: i32,
}

impl Rect {
    fn fits(self, width: u32, height: u32) -> bool {
        self.x >= 0
            && self.y >= 0
            && self.width > 0
            && self.height > 0
            && self.x as u32 + self.width as u32 <= width
            && self.y as u32 + self.height as u32 <= height
    }

    pub fn extent(self, width: u32, height: u32) -> Self {
        if self.width != 0 && self.height != 0 {
            self
        } else {
            Self {
                x: 0,
                y: 0,
                width: width as i32,
                height: height as i32,
            }
        }
    }

    // QuartzCore centers underscan and letterboxing. The empty rectangle
    // represents the whole output.
    pub const fn inset(self, width: u32, height: u32) -> Self {
        if self.x < 0
            || self.y < 0
            || self.width <= 0
            || self.height <= 0
            || (self.x == 0 && self.y == 0)
            || 2 * self.x as i64 + self.width as i64 != width as i64
            || 2 * self.y as i64 + self.height as i64 != height as i64
        {
            Self {
                x: 0,
                y: 0,
                width: 0,
                height: 0,
            }
        } else {
            self
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Raster {
    width: u32,
    height: u32,
    pitch: u32,
}

impl Raster {
    const EMPTY: Self = Self {
        width: 0,
        height: 0,
        pitch: 0,
    };

    pub const fn scaled(self, output: Self) -> bool {
        self.width != output.width || self.height != output.height
    }

    pub const fn for_copy(w: u32, h: u32, output: Self, capacity: u32) -> Self {
        if w < 640 || w > 4096 || h < 400 || h > 2160 {
            return Self::EMPTY;
        }
        let pitch = if w == output.width && h == output.height {
            output.pitch
        } else {
            row_bytes(w)
        };
        if pitch < 4 * w
            || pitch > 0x1ffff
            || pitch & 3 != 0
            || pitch as u64 * h as u64 > capacity as u64
        {
            return Self::EMPTY;
        }
        Self {
            width: w,
            height: h,
            pitch,
        }
    }

    pub const fn for_direct(w: u32, h: u32, output: Self) -> Self {
        if w == output.width && h == output.height {
            return output;
        }
        Self::for_copy(w, h, output, output.pitch.saturating_mul(output.height))
    }

    fn valid_pitch(self) -> bool {
        self.pitch & 3 == 0 && self.width as u64 * 4 <= self.pitch as u64
    }
}

pub fn drawable(image: Raster, bytes: u64, target: Raster, from: Rect, to: Rect) -> bool {
    from.fits(image.width, image.height)
        && to.fits(target.width, target.height)
        && image.pitch as u64 * image.height as u64 <= bytes
        && image.valid_pitch()
        && target.valid_pitch()
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Samples {
    index: u32,
    step: u32,
    remainder: u32,
    denominator: u32,
    fraction: u32,
}

impl Samples {
    pub fn new(input: u32, output: u32) -> Self {
        Self {
            index: 0,
            step: input.checked_div(output).unwrap_or(0),
            remainder: input.checked_rem(output).unwrap_or(0),
            denominator: output,
            fraction: 0,
        }
    }

    // floor(i * input / output) without division in the pixel loop.
    pub fn advance(&mut self) {
        self.index = self.index.wrapping_add(self.step);
        self.fraction = self.fraction.wrapping_add(self.remainder);
        if self.fraction >= self.denominator {
            self.fraction -= self.denominator;
            self.index = self.index.wrapping_add(1);
        }
    }
}

fn channel(src: u32, dst: u32, weight: u32) -> u32 {
    let product = (dst & 255).wrapping_mul(weight).wrapping_add(128);
    let sum = (src & 255) + (product.wrapping_add(product >> 8) >> 8);
    sum.min(255)
}

fn over(src: u32, dst: u32) -> u32 {
    match 255 - (src >> 24) {
        255 => dst,
        0 => src,
        weight => {
            0xff00_0000
                | channel(src, dst, weight)
                | channel(src >> 8, dst >> 8, weight) << 8
                | channel(src >> 16, dst >> 16, weight) << 16
        }
    }
}

pub fn bgra(rgba: u32) -> u32 {
    (rgba & 0xff00_ff00) | ((rgba & 255) << 16) | ((rgba >> 16) & 255)
}

/// Rows may be device mappings. Access only the pixels used, in order, and
/// leave transparent destinations (including their alpha) untouched.
pub fn draw_row(
    input: u32,
    width: u32,
    opaque: bool,
    mut source: impl FnMut(u32) -> u32,
    mut destination: impl FnMut(u32) -> u32,
    mut write: impl FnMut(u32, u32),
    copy_opaque: impl FnOnce(u32),
) {
    if opaque && input == width {
        copy_opaque(width);
        return;
    }
    let mut samples = Samples::new(input, width);
    for x in 0..width {
        let pixel = source(samples.index);
        if opaque || pixel >> 24 == 255 {
            write(x, pixel | 0xff00_0000);
        } else if pixel >> 24 != 0 {
            write(x, over(pixel, destination(x)));
        }
        samples.advance();
    }
}

#[repr(C)]
pub struct Layer {
    slot: u32,
    surface: u32,
    crop: Rect,
    destination: Rect,
}

fn rect(words: &[u32], offset: usize) -> Rect {
    let Some([x, y, width, height]) = words.get(offset / 4..).and_then(|s| s.first_chunk::<4>())
    else {
        return Rect::default();
    };
    Rect {
        x: *x as i32,
        y: *y as i32,
        width: *width as i32,
        height: *height as i32,
    }
}

pub fn destination(record: &[u32; 0x154 / 4], layer: u32) -> Rect {
    rect(record, 0x10c + layer as usize * 16)
}

// The legacy software record has three slots. In mode 8 the sole populated
// base plane can be flagged as both updated and disabled.
pub fn software_frame(
    words: &[u32; 0x108 / 4],
    planes: &mut [Layer; 3],
    background: &mut u32,
) -> u32 {
    let updates = words[0xd8 / 4];
    let disabled = words[0xdc / 4];
    if updates & (1 << 31) != 0 {
        *background = words[0xe0 / 4];
    }
    let mask = if words[0x104 / 4] == 8 && updates == 1 && disabled == 1 {
        1
    } else {
        updates & !disabled
    };
    let mut output = planes.iter_mut();
    let mut count = 0;
    for slot in 0..3 {
        let surface = words[0x54 / 4 + slot];
        if surface != 0
            && mask & (1 << slot) != 0
            && let Some(plane) = output.next()
        {
            *plane = Layer {
                slot: slot as u32,
                surface,
                crop: rect(words, 0x60 + slot * 16),
                destination: rect(words, 0xa8 + slot * 16),
            };
            count += 1;
        }
    }
    count
}

// HVS6 linear RGB planes. The hardware walks a variable-length instruction
// stream. A scaled plane has a second size before its pointers.
const UNITY: u32 = 1 << 15;
const CONTEXT: u32 = 0xc0c0_c0c0;
const PORT_LINES: u32 = 512;
const DESKTOP_LINES: u32 = 384;

pub fn pointer_word(control: u32) -> u32 {
    if control & UNITY != 0 { 5 } else { 6 }
}

#[repr(u8)]
pub enum Latch {
    Pending,
    Uncertain,
    Confirmed,
}

// Read the live channel only as far as the current observation requires.
// The native driver owns the mapping and holds fb_lock throughout.
pub fn latch(
    later: bool,
    channel: u32,
    list_base: u32,
    address: u64,
    armed_frame: u32,
    mut read: impl FnMut(u32) -> u32,
) -> Latch {
    let regs = link::channel(later, channel);
    if (read(regs.status) >> 13) & 3 == 0 {
        // A disabled channel cannot tear. INIT, RUN and EOF are still live.
        return Latch::Uncertain;
    }
    let active = read(regs.active) & 0xfff;
    if active == read(regs.head) & 0xfff {
        let base = list_base.wrapping_add(active * 4);
        let pointer = base.wrapping_add(pointer_word(read(base)) * 4);
        let low = read(pointer.wrapping_add(4));
        if low == address as u32 {
            // Reuse needs only the low word. Count a confirmed flip only if
            // all 40 bits match and the same list is still active.
            let high = u64::from(read(pointer) & 0xff);
            return if (high << 32 | u64::from(low)) == address
                && read(regs.active) & 0xfff == active
            {
                Latch::Confirmed
            } else {
                Latch::Uncertain
            };
        }
    }
    // Two steps of the six-bit counter include at least one frame start.
    let frame = read(regs.status) >> 16;
    if frame.wrapping_sub(armed_frame) & 0x3f >= 2 {
        Latch::Uncertain
    } else {
        Latch::Pending
    }
}

#[repr(C)]
pub struct ScanoutArm {
    pub address: u64,
    pub ptr0: u32,
    pub ptr1: u32,
}

pub fn arm(index: u32, firmware: u64, second: u64, ptr0: u32) -> ScanoutArm {
    let address = if index == 0 { firmware } else { second };
    ScanoutArm {
        address,
        ptr0: (ptr0 & !0xff) | ((address >> 32) as u32 & 0xff),
        ptr1: address as u32,
    }
}

pub const fn coefficient_word(i: u32) -> u32 {
    if i == 5 {
        return 240 | (240 << 9);
    }
    let start = 3 * if i < 5 { i } else { 10u32.wrapping_sub(i) };
    let mut value = 0;
    let mut j = 0;
    while j < 3 {
        let tap = start + j;
        if tap >= 8 {
            value |= (16 + 32 * (tap - 8)) << (9 * j);
        }
        j += 1;
    }
    value
}

// sampling_grid::grid<65536, 2, 64>. The advance is relative to the
// previously floored origin, including when that origin is negative.
struct Grid {
    step: u32,
    boundary: i64,
    midpoint: i64,
}

impl Grid {
    fn new(input: u16, output: u16) -> Self {
        let ticks = u32::from(input) << 16;
        let step = ticks.checked_div(u32::from(output) * 2).unwrap_or(0) * 2;
        let twice = i64::from(ticks) - i64::from(output) * i64::from(step) - 65536;
        Self {
            step,
            boundary: twice >> 11,
            midpoint: (twice + i64::from(step)) >> 11,
        }
    }

    fn midpoint(&self, skip: u16) -> i64 {
        self.midpoint + ((i64::from(skip) * i64::from(self.step)) >> 10)
    }
}

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
enum Filter {
    Identity,
    Polyphase,
    Trapezoid,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Axis {
    input: u32,
    output: u32,
    filter: Filter,
    increment: u32,
    phase: u32,
}

impl Axis {
    fn identity(size: u32) -> Self {
        Self {
            input: size,
            output: size,
            filter: Filter::Identity,
            increment: 0,
            phase: 0,
        }
    }

    fn desktop(input: u32, output: u32) -> Self {
        if input == output {
            return Self::identity(input);
        }
        if input.wrapping_mul(2) > output.wrapping_mul(3) {
            let increment = (u64::from(input) << 16)
                .checked_div(u64::from(output))
                .unwrap_or(0);
            return Self {
                input,
                output,
                filter: Filter::Trapezoid,
                increment: increment as u32,
                phase: 0,
            };
        }
        let grid = Grid::new(input as u16, output as u16);
        Self {
            input,
            output,
            filter: Filter::Polyphase,
            increment: grid.step,
            phase: grid.boundary as u32 & 127,
        }
    }
}

#[repr(C)]
struct Span {
    offset: u32,
    axis: Axis,
}

// Build the 24-byte result directly in the caller. A freestanding memcpy
// may otherwise use XNU's reserved x18 to copy the temporary span.
#[inline(always)]
fn span(input: u32, output: u32, skip: u32, visible: u32) -> Span {
    if input == output {
        return Span {
            offset: skip,
            axis: Axis::identity(visible),
        };
    }
    if input == 2 * output {
        return Span {
            offset: 2 * skip,
            axis: Axis {
                input: 2 * visible,
                output: visible,
                filter: Filter::Trapezoid,
                increment: 2 << 16,
                phase: 0,
            },
        };
    }
    let grid = Grid::new(input as u16, output as u16);
    let center = grid.midpoint(skip as u16);
    let offset = center.max(0) as u32 >> 6;
    Span {
        offset,
        axis: Axis {
            input: input.wrapping_sub(offset),
            output: visible,
            filter: Filter::Polyphase,
            increment: grid.step,
            phase: center.wrapping_sub(i64::from(offset) * 64) as u32 & 127,
        },
    }
}

#[repr(C)]
pub struct Plane {
    words: [u32; 19],
    size: u32,
}

impl Plane {
    fn push(&mut self, word: u32) {
        if let Some(slot) = self.words.get_mut(self.size as usize) {
            *slot = word;
            self.size += 1;
        }
    }

    fn finish(&mut self) {
        self.push(1 << 31);
        self.words[0] = (self.words[0] & !(63 << 24)) | (self.size << 24);
    }

    fn compose(&mut self, base: &[u32; 8], x: Axis, y: Axis, lines: u32, address: u32) {
        use Filter::*;
        let scaled = x.filter != Identity || y.filter != Identity;
        let field = [[0, 5, 6], [4, 0, 2], [7, 1, 3]][x.filter as usize][y.filter as usize];
        let mode = if scaled {
            (field << 5) | (field << 8)
        } else {
            UNITY
        };
        self.push((base[0] & !(UNITY | (63 << 5))) | mode);
        self.push(base[1]);
        self.push(base[2]);
        if scaled {
            self.push((y.output.wrapping_sub(1) << 16) | x.output.wrapping_sub(1));
        }
        self.push((y.input.wrapping_sub(1) << 16) | x.input.wrapping_sub(1));
        self.push(CONTEXT);
        self.push(base[5]);
        self.push(base[6]);
        self.push(base[7]);
        if y.filter != Identity {
            self.push(lines);
        }
        // Group by filter first and axis second. Vertical scaling consumes
        // an extra context word. Mixed filters occupy all 19 words.
        for filter in [Polyphase, Trapezoid] {
            for (axis, vertical) in [(&x, false), (&y, true)] {
                if axis.filter != filter {
                    continue;
                }
                if filter == Polyphase {
                    self.push((1 << 30) | (axis.increment << 8) | axis.phase);
                } else {
                    self.push(axis.increment << 8);
                    self.push(u32::MAX.checked_div(axis.increment).unwrap_or(0));
                }
                if vertical {
                    self.push(CONTEXT);
                }
            }
        }
        if x.filter == Polyphase || y.filter == Polyphase {
            for _ in 0..4 {
                self.push(address);
            }
        }
        self.finish();
    }

    pub fn desktop(&mut self, base: &[u32; 8], source: Raster, output: Output, area: Rect) {
        let Output {
            width,
            height,
            port,
            filter,
        } = output;
        let image = if source.width != 0 {
            source
        } else {
            Raster {
                width,
                height,
                pitch: base[7] & 0x1ffff,
            }
        };
        let w = area.width as u32;
        let h = area.height as u32;
        let (x, y, position) = if w != 0 && image.width <= 2 * w && image.height <= 2 * h {
            (
                Axis::desktop(image.width, w),
                Axis::desktop(image.height, h),
                (area.y as u32) << 16 | area.x as u32,
            )
        } else if source.width == 0 || (source.width == width && source.height == height) {
            for &word in base {
                self.push(word);
            }
            self.words[4] = CONTEXT;
            self.finish();
            return;
        } else {
            let across = source.width * height;
            let down = source.height * width;
            let w = if across < down {
                (across + source.height / 2)
                    .checked_div(source.height)
                    .unwrap_or(0)
            } else {
                width
            };
            let h = if down < across {
                (down + source.width / 2) / source.width
            } else {
                height
            };
            let position = (((height - h) / 2) << 16) | ((width - w) / 2);
            (
                Axis::desktop(source.width, w),
                Axis::desktop(source.height, h),
                position,
            )
        };
        let words = [
            base[0],
            position,
            base[2],
            0,
            0,
            base[5],
            base[6],
            (base[7] & !0x1ffff) | image.pitch,
        ];
        self.compose(&words, x, y, port * PORT_LINES, filter);
    }

    pub fn cursor(&mut self, rect: Rect, source: Rect, output: Output, address: u64, control: u32) {
        let Output {
            width,
            height,
            port,
            filter,
        } = output;
        let x = i64::from(rect.x);
        let y = i64::from(rect.y);
        let left = x.max(0);
        let top = y.max(0);
        let right = (x + i64::from(rect.width)).min(i64::from(width));
        let bottom = (y + i64::from(rect.height)).min(i64::from(height));
        if left >= right || top >= bottom {
            return;
        }
        let across = span(
            source.width as u32,
            rect.width as u32,
            (left - x) as u32,
            (right - left) as u32,
        );
        let down = span(
            source.height as u32,
            rect.height as u32,
            (top - y) as u32,
            (bottom - top) as u32,
        );
        let pitch = row_bytes(source.width as u32);
        let address = address.wrapping_add(u64::from(down.offset * pitch + across.offset * 4));
        let words = [
            (control & !((3 << 18) | 31)) | 7,
            ((top << 16) | left) as u32,
            0x2000_fff0,
            0,
            0,
            link::prefetch(true, port) | (address >> 32) as u32 & 255,
            address as u32,
            pitch,
        ];
        self.compose(
            &words,
            across.axis,
            down.axis,
            port * PORT_LINES + DESKTOP_LINES,
            filter,
        );
    }
}

#[repr(C)]
pub struct Output {
    width: u32,
    height: u32,
    port: u32,
    filter: u32,
}

pub const fn row_bytes(width: u32) -> u32 {
    width.wrapping_mul(4).wrapping_add(63) & !63
}

const fn premultiply(pixel: u32) -> u32 {
    let alpha = pixel >> 24;
    let mut result = alpha << 24;
    let mut shift = 0;
    while shift < 24 {
        result |= (((pixel >> shift & 255) * alpha + 127) / 255) << shift;
        shift += 8;
    }
    result
}

pub fn cursor_pixel(pixel: u32, white: u32, tint: &Light) -> u32 {
    premultiply(if white != 0 {
        hdr::pointer(pixel, white, tint)
    } else {
        hdr::sdr_pointer(pixel, tint)
    })
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct Cursor {
    surface: u32,
    source: Rect,
    destination: Rect,
}

// The shadow always has the full source stride. An upload packs each
// visible row to a 64-byte boundary in one of three 64 KiB DMA banks.
const CURSOR_SIDE: usize = 128;
pub type CursorPixels = [u32; CURSOR_SIDE * CURSOR_SIDE];

#[repr(C)]
#[derive(Default)]
pub struct CursorShape {
    pub rect: Rect,
    pub width: i32,
    pub height: i32,
}

impl CursorShape {
    // A surface may acquire new pixels without changing its identifier.
    // Read its validated source rectangle while the owner still maps it.
    pub fn refresh(
        &mut self,
        shadow: &mut CursorPixels,
        cursor: &Cursor,
        pitch: u32,
        mut read: impl FnMut(u64) -> u32,
    ) -> u32 {
        let previous = self.rect;
        let (width, height) = (self.width, self.height);
        self.width = cursor.source.width;
        self.height = cursor.source.height;
        self.rect = cursor.destination;
        let mut changed = false;
        let first = cursor.source.y as u64 * u64::from(pitch) + cursor.source.x as u64 * 4;
        let rows = shadow
            .as_chunks_mut::<CURSOR_SIDE>()
            .0
            .iter_mut()
            .take(self.height as usize);
        for (y, row) in rows.enumerate() {
            let start = first + y as u64 * u64::from(pitch);
            for (x, pixel) in row.iter_mut().take(self.width as usize).enumerate() {
                let new = read(start + x as u64 * 4);
                if *pixel != new {
                    *pixel = new;
                    changed = true;
                }
            }
        }
        cursor.change(previous, width, height, changed)
    }

    pub fn upload(
        &self,
        shadow: &CursorPixels,
        white: u32,
        tint: &Light,
        mut store: impl FnMut(usize, u32),
    ) {
        let stride = (row_bytes(self.width as u32) / 4) as usize;
        let rows = shadow
            .as_chunks::<CURSOR_SIDE>()
            .0
            .iter()
            .take(self.height as usize);
        for (y, row) in rows.enumerate() {
            for (x, &pixel) in row.iter().take(self.width as usize).enumerate() {
                store(y * stride + x, cursor_pixel(pixel, white, tint));
            }
        }
    }
}

impl Cursor {
    pub fn read(words: &[u32; 0x154 / 4]) -> Self {
        if words[0x150 / 4] & 8 != 0 {
            return Self::default();
        }
        Self {
            surface: words[0xa8 / 4],
            source: rect(words, 0xdc),
            destination: destination(words, 3),
        }
    }

    pub fn accepts(&self, image: Raster, bytes: u64, format: u32) -> bool {
        let src = self.source;
        let dst = self.destination;
        format == 0x4247_5241
            && image.valid_pitch()
            && src.fits(image.width, image.height)
            && src.width <= 128
            && src.height <= 128
            && (src.y as u64 + src.height as u64 - 1) * image.pitch as u64
                + (src.x as u64 + src.width as u64) * 4
                <= bytes
            && (1..=512).contains(&dst.width)
            && (1..=512).contains(&dst.height)
            && src.width <= 2 * dst.width
            && src.height <= 2 * dst.height
    }

    pub fn change(&self, previous: Rect, width: i32, height: i32, changed: bool) -> u32 {
        if changed || width != self.source.width || height != self.source.height {
            2
        } else {
            u32::from(previous != self.destination)
        }
    }
}

pub fn available(images: &[u32; 3], live: u32, pending: u32) -> u32 {
    let mut next = 0;
    while images.get(live as usize) == Some(&next) || images.get(pending as usize) == Some(&next) {
        next += 1;
    }
    next
}

#[repr(u32)]
#[derive(Clone, Copy)]
pub enum ConversionEvent {
    Rejected,
    Copied,
    Failed,
    Expired,
    Superseded,
    Early,
    OtherHeld,
    Acquire,
}

#[repr(C)]
pub struct ConversionChange {
    invalid: bool,
    early_swap: bool,
    early_superseded: bool,
    redraw: bool,
}

// A rejected transfer never reached the GPU and cannot affect existing
// damage. Once submitted, even a failed copy may have changed pixels.
pub fn conversion(event: ConversionEvent, invalid: bool, early_swap: bool) -> ConversionChange {
    use ConversionEvent::*;
    let mut change = ConversionChange {
        invalid,
        early_swap,
        early_superseded: false,
        redraw: false,
    };
    match event {
        Rejected | OtherHeld => {}
        Copied | Failed | Expired => change.invalid = true,
        Early => change.early_swap = true,
        Superseded => change.early_superseded = early_swap,
        Acquire => {
            change.redraw = invalid;
            change.invalid = false;
            change.early_swap = false;
        }
    }
    change
}

pub fn draw_lost(current: bool, draw: u32) -> bool {
    draw != 2 && !(current && draw == 0)
}

pub fn resolve_us(hardware: u64, buffers: u64, total: u64) -> u64 {
    total.saturating_sub(hardware).saturating_sub(buffers)
}

pub fn sleep_us(left: u32, remaining: u64) -> u64 {
    remaining.min(if left != 0 { 200 } else { 20_000 })
}

pub fn woke(left: u32, interrupt: bool) -> u32 {
    if interrupt {
        10
    } else {
        left.saturating_sub(1)
    }
}

#[repr(C)]
pub struct Receipts {
    issued: u32,
    accepted: u32,
    history: u16,
    open: bool,
}

impl Receipts {
    pub fn begin(&mut self) -> u32 {
        if self.open {
            return 0;
        }
        self.issued = self.issued.wrapping_add(1);
        if self.issued == 0 {
            self.issued = 1;
            self.accepted = 0;
            self.history = 0;
        } else {
            self.history <<= 1;
        }
        self.open = true;
        self.issued
    }

    pub fn claim(&mut self, ticket: u64) -> bool {
        if !self.open || ticket != u64::from(self.issued) {
            return false;
        }
        self.open = false;
        true
    }

    // A cursor swap can overtake an earlier desktop swap.
    pub fn complete(&mut self, ticket: u32) {
        if ticket == 0 || ticket > self.issued {
            return;
        }
        self.accepted = self.accepted.max(ticket);
        self.history |= 1u16.checked_shl(self.issued - ticket).unwrap_or(0);
    }

    pub fn ready(&self, ticket: u64, mode: u64) -> bool {
        if ticket == 0 || ticket > u64::from(self.issued) || mode > u64::from(u32::MAX) {
            return false;
        }
        if mode != 0x8000_0000 && mode != 0x8000_0001 {
            return ticket == u64::from(self.accepted);
        }
        self.history & 1u16.checked_shl(self.issued - ticket as u32).unwrap_or(0) != 0
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Picture {
    ticket: u32,
    surface: u32,
    displays: u32,
}

#[repr(C)]
pub struct Awaited {
    pictures: [Picture; 8],
    count: u32,
    issued: u32,
}

impl Awaited {
    pub fn open(&mut self, surface: u32) -> u32 {
        let Some(slot) = self.pictures.get_mut(self.count as usize) else {
            return 0;
        };
        if surface == 0 {
            return 0;
        }
        self.issued = self.issued.wrapping_add(1).max(1);
        *slot = Picture {
            ticket: self.issued,
            surface,
            displays: 0,
        };
        self.count += 1;
        self.issued
    }

    // A swap belongs to the newest matching picture, but drawing takes
    // pictures in submission order.
    pub fn defer(&mut self, surface: u32, display: u32) -> bool {
        let Some(picture) = self
            .pictures
            .iter_mut()
            .take(self.count as usize)
            .rfind(|p| p.surface == surface)
        else {
            return false;
        };
        picture.displays |= 1u32.wrapping_shl(display);
        true
    }

    fn active(&self) -> impl Iterator<Item = &Picture> {
        self.pictures.iter().take(self.count as usize)
    }

    pub fn displays(&self, surface: u32) -> Option<u32> {
        self.active()
            .find(|p| p.surface == surface)
            .map(|p| p.displays)
    }

    pub fn waiting(&self, ticket: u32) -> bool {
        self.active()
            .find(|p| p.ticket == ticket)
            .is_some_and(|p| p.displays != 0)
    }

    pub fn close_into(&mut self, ticket: u32, displays: &mut u32) -> bool {
        let Some(mask) = self.close(ticket) else {
            return false;
        };
        *displays = mask;
        true
    }

    pub fn close(&mut self, ticket: u32) -> Option<u32> {
        let mut pictures = self.pictures.iter_mut().take(self.count as usize);
        let mut slot = pictures.find(|p| p.ticket == ticket)?;
        let displays = slot.displays;
        for next in pictures {
            *slot = *next;
            slot = next;
        }
        self.count -= 1;
        Some(displays)
    }
}

#[repr(C)]
struct Surface {
    surface: u32,
    display: u32,
    swaps: u32,
    last_use: u32,
}

#[repr(C)]
pub struct SurfaceDisplays {
    surfaces: [Surface; 16],
    clock: u32,
}

impl SurfaceDisplays {
    pub fn swapped(&mut self, surface: u32, display: u32) {
        if surface == 0 {
            return;
        }
        let [mut_slot, rest @ ..] = &mut self.surfaces;
        let mut slot = mut_slot;
        if slot.surface != surface {
            for candidate in rest {
                if candidate.surface == surface {
                    slot = candidate;
                    break;
                }
                if self.clock.wrapping_sub(candidate.last_use)
                    > self.clock.wrapping_sub(slot.last_use)
                {
                    slot = candidate;
                }
            }
        }
        if slot.surface != surface || slot.display != display {
            *slot = Surface {
                surface,
                display,
                swaps: 0,
                last_use: 0,
            };
        }
        if slot.swaps < 3 {
            slot.swaps += 1;
        }
        self.clock = self.clock.wrapping_add(1);
        slot.last_use = self.clock;
    }

    pub fn find(&self, surface: u32) -> u32 {
        self.surfaces
            .iter()
            .find(|s| surface != 0 && s.surface == surface)
            .filter(|s| s.swaps == 3)
            .map_or(u32::MAX, |s| s.display)
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
#[cfg_attr(test, derive(Default))]
pub struct Overscan {
    pub preferred: u8,
    pub computer: u8,
    pub television: u8,
}

impl Overscan {
    pub const PLAIN: Self = Self {
        preferred: 0,
        computer: 2,
        television: 2,
    };

    pub const fn timing(self, preferred: bool, vic: u8) -> u8 {
        if preferred && self.preferred != 0 {
            self.preferred
        } else if vic > 1 {
            self.television
        } else {
            self.computer
        }
    }

    pub fn read(cta: &[u8; 128]) -> Self {
        let mut sink = Self {
            preferred: 0,
            computer: 1,
            television: 1,
        };
        if cta[1] < 2 {
            return sink;
        }
        if cta[1] >= 3 && cta[2] <= 127 {
            let mut blocks = cta.get(4..usize::from(cta[2])).unwrap_or_default();
            while let [header, rest @ ..] = blocks {
                let Some((payload, next)) = rest.split_at_checked(usize::from(header & 31)) else {
                    break;
                };
                if header >> 5 == 7
                    && let [0, bits, ..] = payload
                {
                    sink = Self {
                        preferred: bits >> 4 & 3,
                        computer: bits >> 2 & 3,
                        television: bits & 3,
                    };
                }
                blocks = next;
            }
        }
        if cta[3] & 0x80 != 0 {
            sink.computer = 2;
        }
        sink
    }
}

// Verbose boot handoff from drivers/display/text_console.hpp at 11c64203.
// XNU resizes its character cache only when it acquires the screen. Reacquire
// it after each move so the new columns are cleared and redrawn.
pub struct TextConsole(AtomicBool);

impl TextConsole {
    const RELEASE: u32 = 5;

    pub const fn new() -> Self {
        Self(AtomicBool::new(false))
    }

    pub fn move_to<T>(&self, video: T, mut request: impl FnMut(Option<T>, u32)) {
        const TEXT_MODE: u32 = 2;
        const ACQUIRE: u32 = 4;
        request(None, Self::RELEASE);
        request(Some(video), TEXT_MODE);
        request(None, ACQUIRE);
        self.0.store(true, Ordering::Release);
    }

    // Only the first WindowServer presentation releases the text console.
    pub fn stop(&self, release: impl FnOnce(u32)) {
        if self.0.load(Ordering::Acquire) && self.0.swap(false, Ordering::AcqRel) {
            release(Self::RELEASE);
        }
    }
}

// Night Shift and Color Filters are signed 32.32 matrices in linear light.
#[repr(C)]
#[derive(Clone, Copy)]
pub struct Matrix {
    m: [i64; 9],
}

#[repr(u32)]
pub enum Request {
    Bad,
    Zero,
    Set,
}

impl Matrix {
    const ONE: i64 = 1 << 32;
    const LARGEST: i64 = 16 * Self::ONE;
    const IDENTITY: Self = Self {
        m: [Self::ONE, 0, 0, 0, Self::ONE, 0, 0, 0, Self::ONE],
    };

    // Aggregate matrix copies pull in the freestanding memcpy, which uses
    // XNU's reserved x18. Copy each coefficient in the bounded matrix.
    #[inline(never)]
    fn assign(&mut self, other: &Self) {
        for (out, value) in self.m.iter_mut().zip(&other.m) {
            if out != value {
                *out = *value;
            }
        }
    }

    // Decode one coefficient at a time. The 26B131 structure input can
    // start at any byte alignment and cannot use the kernel's memcpy.
    fn read(&mut self, words: &[[u8; 8]]) {
        #[inline(never)]
        fn coefficient(word: &[u8; 8]) -> i64 {
            i64::from_le_bytes(*word)
        }
        for (slot, word) in self.m.iter_mut().zip(words) {
            *slot = coefficient(word);
        }
    }

    pub fn receive(bytes: &[u8; 72], out: &mut Self) -> Request {
        let mut matrix = Self { m: [0; 9] };
        matrix.read(bytes.as_chunks::<8>().0);
        let request = matrix.request(9);
        if matches!(request, Request::Set) {
            out.assign(&matrix);
        }
        request
    }

    // Compare and assign each coefficient in place. Building a separate
    // 72-byte result here would introduce a freestanding memory call.
    pub fn after(&self, first: &Self, out: &mut Self) -> bool {
        let mut changed = false;
        let (rows, _) = self.m.as_chunks::<3>();
        let (dest, _) = out.m.as_chunks_mut::<3>();
        for (row, target) in rows.iter().zip(dest) {
            for (col, value) in target.iter_mut().enumerate() {
                let mut sum = 1i128 << 31;
                for (a, b) in row.iter().zip(first.m.iter().skip(col).step_by(3)) {
                    sum += i128::from(*a) * i128::from(*b);
                }
                let next = (sum >> 32) as i64;
                changed |= *value != next;
                *value = next;
            }
        }
        changed
    }

    pub fn request(&self, location: u64) -> Request {
        if location != 9
            || self
                .m
                .iter()
                .any(|v| !(-Self::LARGEST..=Self::LARGEST).contains(v))
        {
            Request::Bad
        } else if self.m.iter().all(|v| *v == 0) {
            Request::Zero
        } else {
            Request::Set
        }
    }
}

#[repr(C)]
pub struct ColorFilter {
    none: u8,
    unused: [u8; 7],
    before: [i64; 3],
    pub matrix: Matrix,
    behind: [i64; 3],
    pub location: u32,
    option: u32,
}

impl ColorFilter {
    pub fn receive(bytes: &[u8; 136], out: &mut Matrix) -> Request {
        let words = bytes.as_chunks::<8>().0;
        let end = bytes.as_chunks::<4>().0;
        let mut filter = Self {
            none: bytes[0],
            unused: [0; 7],
            before: [
                i64::from_le_bytes(words[1]),
                i64::from_le_bytes(words[2]),
                i64::from_le_bytes(words[3]),
            ],
            matrix: Matrix { m: [0; 9] },
            behind: [
                i64::from_le_bytes(words[13]),
                i64::from_le_bytes(words[14]),
                i64::from_le_bytes(words[15]),
            ],
            location: u32::from_le_bytes(end[32]),
            option: u32::from_le_bytes(end[33]),
        };
        filter.matrix.read(&words[4..13]);
        let request = filter.request();
        if matches!(request, Request::Set) {
            out.assign(&filter.matrix);
        }
        request
    }

    pub fn request(&mut self) -> Request {
        if self.location != 2 || self.option != 0 {
            return Request::Bad;
        }
        if self.none != 0 {
            self.matrix.assign(&Matrix::IDENTITY);
            return Request::Set;
        }
        if self.before.iter().chain(&self.behind).any(|v| *v != 0) {
            return Request::Bad;
        }
        self.matrix.request(9)
    }
}

// IOMobileFramebufferSetContrast sends a float in [0, 1]. Decode its bits
// directly, since the kernel does not save floating point registers.
pub fn contrast(bits: u32) -> Option<u32> {
    let bits = if bits == 1 << 31 { 0 } else { bits };
    if bits > 0x3f80_0000 {
        return None;
    }
    let down = 134 - (bits >> 23);
    Some(
        ((bits & 0x7f_ffff) | 0x80_0000)
            .checked_shr(down)
            .unwrap_or(0),
    )
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Colors {
    matrix: Matrix,
    pub contrast: u32,
    pub inverted: bool,
}

impl Colors {
    const DEFAULT: Self = Self {
        matrix: Matrix::IDENTITY,
        contrast: 0,
        inverted: false,
    };

    pub fn tone(&self) -> u32 {
        self.contrast | (u32::from(self.inverted) << 31)
    }

    pub fn same(&self, other: &Self) -> bool {
        self.matrix
            .m
            .iter()
            .zip(&other.matrix.m)
            .all(|(a, b)| a == b)
            && self.tone() == other.tone()
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct Light {
    pub m: [i32; 9],
    pub contrast: u32,
    pub inverted: bool,
    pub on: bool,
}

impl Light {
    pub fn set(&mut self, colors: &Colors) {
        self.contrast = colors.contrast;
        self.inverted = colors.inverted;
        self.on = !colors.same(&Colors::DEFAULT);
        for (out, value) in self.m.iter_mut().zip(colors.matrix.m.iter()) {
            *out = (*value >> 16) as i32;
        }
    }

    pub fn tone(&self, code: u32) -> u32 {
        let rest = 65536u32.wrapping_sub(self.contrast) as i32;
        let left = i64::from(rest.max(256));
        let from = (2 * i64::from(code) - 255) * if self.inverted { -65536 } else { 65536 };
        let out = 256 * left + from;
        (out / (2 * left)).clamp(0, 255) as u32
    }

    pub fn apply(&self, rgb: &mut [u32; 3]) {
        if !self.on {
            return;
        }
        let input = *rgb;
        let (rows, _) = self.m.as_chunks::<3>();
        for (row, part) in rows.iter().zip(rgb) {
            let mut sum = 0x8000;
            for (channel, coefficient) in input.iter().zip(row) {
                sum += i64::from(*channel) * i64::from(*coefficient);
            }
            *part = (sum >> 16).clamp(0, 65535) as u32;
        }
    }
}

#[repr(C)]
pub struct Display {
    from: [Matrix; 2],
    pub client: usize,
    pub colors: Colors,
    pub id: u32,
    surface: u32,
    shown: u32,
    change: u32,
    pub since: u64,
}

impl Display {
    pub fn stale(&self) -> bool {
        self.surface != 0 && self.shown != self.id
    }

    pub fn may_draw_again(&self, swaps: &Awaited, surface: u32) -> bool {
        self.stale() && self.surface == surface && swaps.displays(surface).is_none()
    }

    // The lock owner polls power only for a candidate and checks for a
    // busy back buffer only once WindowServer has had time to draw.
    pub fn candidate(&self, given_up: u32, now: u64) -> u32 {
        if !self.stale() || self.change == given_up {
            0
        } else if now.wrapping_sub(self.since) < 10_000 {
            1
        } else {
            2
        }
    }

    pub fn show(&mut self, surface: u32, id: u32, now: u64) {
        if !self.stale() {
            self.since = now;
        }
        self.surface = surface;
        self.shown = id;
    }
}

#[repr(C)]
pub struct Displays {
    display: [Display; 2],
    pub issued: u32,
}

// Paired-display redraws from drivers/display/tint.hpp at 3a0fe65a.
const NO_DISPLAY: u32 = 2;

#[derive(Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TintWait {
    Found,
    Closed,
    Interrupted,
}

pub fn wait_for_tint(
    which: &mut u32,
    mut owned: impl FnMut() -> bool,
    mut poll: impl FnMut() -> (u32, bool),
    mut sleep: impl FnMut(bool) -> bool,
) -> TintWait {
    loop {
        if !owned() {
            return TintWait::Closed;
        }
        let (display, soon) = poll();
        *which = display;
        if display != NO_DISPLAY {
            return TintWait::Found;
        }
        if !sleep(soon) {
            return TintWait::Interrupted;
        }
    }
}

impl Displays {
    // A powered-off display waits for an event. A powered display blocked
    // by macOS needs a timer, even if the other display can redraw now.
    pub fn next(
        &self,
        swaps: &Awaited,
        given_up: &[u32; 2],
        now: u64,
        mut on: impl FnMut(u32) -> bool,
        mut activity: impl FnMut(u32) -> (u32, u64),
    ) -> (u32, bool) {
        let mut soon = false;
        for (i, (display, &change)) in self.display.iter().zip(given_up).enumerate() {
            let which = i as u32;
            let candidate = display.candidate(change, now);
            if candidate == 0 || !on(which) {
                continue;
            }
            if candidate == 2 && swaps.displays(display.surface).is_none() {
                let (state, age) = activity(which);
                if free(state, age) {
                    return (which, soon);
                }
            }
            soon = true;
        }
        (NO_DISPLAY, soon)
    }

    fn changed(&mut self, which: u32, now: u64) {
        let [a, b] = &mut self.display;
        let (d, other) = if which == 0 { (a, b) } else { (b, a) };
        if !d.stale() {
            d.since = now;
        }
        d.change = d.change.wrapping_add(1);
        d.id = if d.colors.same(&Colors::DEFAULT) {
            0
        } else if d.colors.same(&other.colors) {
            other.id
        } else {
            self.issued = self.issued.wrapping_add(1).max(1);
            self.issued
        };
    }

    fn set(&mut self, which: u32, colors: &Colors, now: u64) -> bool {
        let Some(d) = self.display.get_mut(which as usize) else {
            return false;
        };
        if d.colors.same(colors) {
            return false;
        }
        d.colors.matrix.assign(&colors.matrix);
        d.colors.contrast = colors.contrast;
        d.colors.inverted = colors.inverted;
        self.changed(which, now);
        true
    }

    pub fn give_matrix(
        &mut self,
        which: u32,
        source: u32,
        matrix: &Matrix,
        client: usize,
        now: u64,
    ) -> bool {
        let Some(d) = self.display.get_mut(which as usize) else {
            return false;
        };
        let Some(slot) = d.from.get_mut(source as usize) else {
            return false;
        };
        slot.assign(matrix);
        d.client = client;
        if !d.from[0].after(&d.from[1], &mut d.colors.matrix) {
            return false;
        }
        self.changed(which, now);
        true
    }

    pub fn give_tone(
        &mut self,
        which: u32,
        source: u32,
        value: u32,
        client: usize,
        now: u64,
    ) -> bool {
        let Some(d) = self.display.get_mut(which as usize) else {
            return false;
        };
        d.client = client;
        let (contrast, inverted) = if source == 2 {
            (value, d.colors.inverted)
        } else {
            (d.colors.contrast, value != 0)
        };
        if d.colors.tone() == contrast | (u32::from(inverted) << 31) {
            return false;
        }
        d.colors.contrast = contrast;
        d.colors.inverted = inverted;
        self.changed(which, now);
        true
    }

    pub fn leave(&mut self, which: u32, client: usize, now: u64) -> bool {
        let Some(d) = self.display.get_mut(which as usize) else {
            return false;
        };
        if client == 0 || d.client != client {
            return false;
        }
        d.client = 0;
        for matrix in &mut d.from {
            matrix.assign(&Matrix::IDENTITY);
        }
        self.set(which, &Colors::DEFAULT, now)
    }

    pub fn drawn(&mut self, surface: u32) {
        for d in &mut self.display {
            if d.surface == surface {
                d.surface = 0;
            }
        }
    }
}

// State 3 is a swapped picture waiting only for its GPU job. After dropping
// the presentation lock to wait, the same sequence must still own the slot.
pub fn waiting_for_job(state: u32, sequence: u64, waited: Option<u64>) -> bool {
    state == 3 && waited.is_none_or(|job| job == sequence)
}

pub fn free(state: u32, age: u64) -> bool {
    state == 0 || age >= 1_000_000
}

#[repr(C)]
pub struct Again {
    drawing: bool,
    pub swapped: u32,
}

impl Again {
    pub fn waits(&self, state: u32, age: u64) -> bool {
        self.drawing && state == 1 && !free(state, age)
    }

    pub fn swap(&mut self, surface: u32, own: u32) {
        self.swapped = if surface == own { 0 } else { surface };
    }

    pub fn end(&mut self) -> u32 {
        let next = if self.drawing { self.swapped } else { 0 };
        self.drawing = false;
        self.swapped = 0;
        next
    }
}

// Compile-time layout and pixel checks from scanout_host_test.cpp and cursor.hpp.
const _: () = {
    assert!(row_bytes(128) * 128 <= 128 * 128 * 4);
    const HD: Raster = Raster {
        width: 1920,
        height: 1080,
        pitch: 7680,
    };
    const QHD: Raster = Raster {
        width: 2560,
        height: 1440,
        pitch: 10240,
    };
    const BYTES: u32 = 1280 * 720 * 4;
    assert!(Raster::for_copy(1280, 720, QHD, BYTES).pitch == 5120);
    assert!(Raster::for_copy(1280, 720, QHD, BYTES - 1).width == 0);
    assert!(Raster::for_copy(4097, 720, HD, u32::MAX).width == 0);
    assert!(Raster::for_copy(1280, 0, HD, u32::MAX).width == 0);
    assert!(Raster::for_copy(1281, 720, HD, u32::MAX).pitch == 5184);
    assert!(Raster::for_copy(1920, 1080, Raster { pitch: 8192, ..HD }, u32::MAX).pitch == 8192);
    let own = Raster::for_direct(1920, 1080, HD);
    let smaller = Raster::for_direct(1280, 720, HD);
    assert!(own.pitch == 7680 && !own.scaled(HD));
    assert!(
        smaller.width == 1280
            && smaller.height == 720
            && smaller.pitch == 5120
            && smaller.scaled(HD)
    );
    assert!(Raster::for_direct(1344, 756, HD).pitch == 5376);
    assert!(
        Raster::for_direct(2560, 1440, HD).width == 0
            && Raster::for_direct(320, 200, HD).width == 0
    );
    assert!(coefficient_word(5) == (240 | 240 << 9));
    assert!(
        Rect {
            x: 96,
            y: 54,
            width: 1728,
            height: 972
        }
        .inset(1920, 1080)
        .width
            == 1728
    );
    assert!(
        Rect {
            x: 240,
            y: 0,
            width: 1440,
            height: 1080
        }
        .inset(1920, 1080)
        .x == 240
    );
    assert!(Overscan::PLAIN.timing(true, 16) == 2);
    assert!(premultiply(0x5af1_f1f1) == 0x5a55_5555 && premultiply(0x00ff_ffff) == 0);
    assert!(premultiply(0xff33_77aa) == 0xff33_77aa && premultiply(0x8000_0000) == 0x8000_0000);
};
