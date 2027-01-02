//! Integer RGGB10 conversion and exposure/white balance from cam_rp1_regs.hpp
//! and cam_uvc_proto.hpp. Keep the original order of rounding and subsampling.
#![forbid(unsafe_code)]

use core::num::NonZeroUsize;

use crate::sensor::{clamp_exposure, max_exposure};

// The first four bytes of each five-byte RAW10 group are the pixel MSBs.
// Read by value since the capture ring stays under hardware ownership.
pub trait Raw10 {
    fn group(&self, row: usize, group: usize) -> Option<[u8; 4]>;
}

#[repr(C)]
#[derive(Default)]
pub struct Stats {
    pub red: u32,
    pub green: u32,
    pub blue: u32,
    pub luma: u32,
    pub samples: u32,
}

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct Controller {
    pub exposure: u32,
    pub gain: u32,
    pub red_gain: u32,
    pub blue_gain: u32,
    pub frames: u32,
    pub auto: bool,
}

fn white_balance(gain: &mut u32, green: u32, channel: u32) {
    if channel >= 8 {
        let target = (green * 256 / channel).clamp(140, 480);
        *gain = gain.wrapping_mul(3).wrapping_add(target + 2) >> 2;
    }
}

impl Controller {
    pub fn reset(&mut self, vts: u16) {
        self.exposure = clamp_exposure(u32::from(vts) / 2, vts).into();
        self.gain = 256;
        self.red_gain = 256;
        self.blue_gain = 256;
        self.frames = 0;
        self.auto = true;
    }

    pub fn update(&mut self, stats: &Stats, vts: u16) -> (bool, bool) {
        if stats.samples == 0 {
            return (false, false);
        }
        self.frames = self.frames.wrapping_add(1);
        if self.frames & 3 != 0 {
            return (false, false);
        }
        if (16..=235).contains(&stats.green) {
            white_balance(&mut self.red_gain, stats.green, stats.red);
            white_balance(&mut self.blue_gain, stats.green, stats.blue);
        }
        if !self.auto || (112..=136).contains(&stats.luma) {
            return (false, false);
        }
        let old_exposure = self.exposure;
        let old_gain = self.gain;
        let current = old_exposure.wrapping_mul(old_gain);
        let target = (current / stats.luma.max(8)).wrapping_mul(124);
        let low = current.wrapping_mul(70) / 100;
        let high = current.wrapping_mul(145) / 100;
        let next = current.wrapping_add(target.max(low).min(high)) >> 1;
        let limit = max_exposure(vts);
        if next <= limit * 256 {
            self.exposure = (next / 256).max(10).min(limit);
            self.gain = 256;
        } else {
            self.exposure = limit;
            self.gain = (next / limit).clamp(256, 2048);
        }
        (self.exposure != old_exposure, self.gain != old_gain)
    }
}

fn clamp(value: i32) -> u8 {
    value.clamp(0, 255) as u8
}

pub fn bt601(red: u8, green: u8, blue: u8) -> [u8; 3] {
    let [r, g, b] = [red, green, blue].map(i32::from);
    [
        clamp(((66 * r + 129 * g + 25 * b + 128) >> 8) + 16),
        clamp(((-38 * r - 74 * g + 112 * b + 128) >> 8) + 128),
        clamp(((112 * r - 94 * g - 18 * b + 128) >> 8) + 128),
    ]
}

fn average(a: u8, b: u8) -> u8 {
    ((u16::from(a) + u16::from(b)) >> 1) as u8
}

fn yuy2_pair([y0, u0, v0]: [u8; 3], [y1, u1, v1]: [u8; 3]) -> [u8; 4] {
    [y0, average(u0, u1), y1, average(v0, v1)]
}

fn quads(raw: &impl Raw10, row: usize, group: usize) -> Option<[[u8; 4]; 2]> {
    let [r0, gr0, r1, gr1] = raw.group(row, group)?;
    let [gb0, b0, gb1, b1] = raw.group(row + 1, group)?;
    Some([[r0, gr0, gb0, b0], [r1, gr1, gb1, b1]])
}

pub struct Plane<'a> {
    pub data: &'a mut [u8],
    pub stride: NonZeroUsize,
}

pub fn half_yuy2(raw: &impl Raw10, width: usize, output: Plane<'_>) -> Option<()> {
    for (row, dst) in output
        .data
        .chunks_exact_mut(output.stride.get())
        .enumerate()
    {
        for (group, pixels) in dst
            .as_chunks_mut::<4>()
            .0
            .iter_mut()
            .take(width / 4)
            .enumerate()
        {
            let [left, right] =
                quads(raw, row * 2, group)?.map(|[r, gr, gb, b]| bt601(r, average(gr, gb), b));
            *pixels = yuy2_pair(left, right);
        }
    }
    Some(())
}

#[cfg(test)]
pub fn nv12(raw: &impl Raw10, width: usize, luma: Plane<'_>, chroma: Plane<'_>) -> Option<()> {
    let mut lines = luma.data.chunks_exact_mut(luma.stride.get());
    for (row, uv) in chroma
        .data
        .chunks_exact_mut(chroma.stride.get())
        .enumerate()
    {
        let mut top = lines.next()?.as_chunks_mut::<2>().0.iter_mut();
        let mut bottom = lines.next()?.as_chunks_mut::<2>().0.iter_mut();
        let mut colors = uv.as_chunks_mut::<2>().0.iter_mut();
        for group in 0..width / 4 {
            for [r, gr, gb, b] in quads(raw, row * 2, group)? {
                let [y, u, v] = bt601(r, average(gr, gb), b);
                let [y1, u1, v1] = bt601(r, gr, b);
                let [y2, u2, v2] = bt601(r, gb, b);
                *top.next()? = [y, y1];
                *bottom.next()? = [y2, y];
                let mean = |a, b, c| ((u16::from(a) * 2 + u16::from(b) + u16::from(c)) >> 2) as u8;
                *colors.next()? = [mean(u, u1, u2), mean(v, v1, v2)];
            }
        }
    }
    Some(())
}

pub struct Adjustments {
    pub red: u32,
    pub blue: u32,
    pub brightness: i32,
}

pub fn yuy2(
    raw: &impl Raw10,
    width: usize,
    output: Plane<'_>,
    adjust: Adjustments,
    stats: &mut Stats,
) -> Option<()> {
    let mut lines = output.data.chunks_exact_mut(output.stride.get());
    let mut samples = 0u32;
    let (mut red, mut green, mut blue, mut luma) = (0u64, 0u64, 0u64, 0u64);
    let gain =
        |value, scale| (u32::from(value).wrapping_mul(scale).wrapping_add(128) >> 8).min(255) as u8;
    let mut row = 0;
    while let Some(line) = lines.next() {
        let mut top = line.as_chunks_mut::<4>().0.iter_mut();
        let mut bottom = lines.next()?.as_chunks_mut::<4>().0.iter_mut();
        for group in 0..width / 4 {
            for (index, [r, gr, gb, b]) in quads(raw, row, group)?.into_iter().enumerate() {
                let g = average(gr, gb);
                let r_wb = gain(r, adjust.red);
                let b_wb = gain(b, adjust.blue);
                let pixel = |channel| {
                    let [y, u, v] = bt601(r_wb, channel, b_wb);
                    [clamp(i32::from(y).wrapping_add(adjust.brightness)), u, v]
                };
                let middle = pixel(g);
                *top.next()? = yuy2_pair(middle, pixel(gr));
                *bottom.next()? = yuy2_pair(pixel(gb), middle);
                // Statistics use the raw colors and the adjusted top-left luma.
                if row & 14 == 0 && group & 3 == 0 && index == 0 {
                    red += u64::from(r);
                    green += u64::from(g);
                    blue += u64::from(b);
                    luma += u64::from(middle[0]);
                    samples = samples.wrapping_add(1);
                }
            }
        }
        row += 2;
    }
    let mean = |sum: u64| sum.checked_div(samples.into()).unwrap_or(0) as u32;
    *stats = Stats {
        red: mean(red),
        green: mean(green),
        blue: mean(blue),
        luma: mean(luma),
        samples,
    };
    Some(())
}

pub fn colorbars(output: &mut [u8], width: u32, frame: u32) {
    const BARS: [[u8; 3]; 8] = [
        [235, 128, 128],
        [210, 16, 146],
        [170, 166, 16],
        [145, 54, 34],
        [106, 202, 222],
        [81, 90, 240],
        [41, 240, 110],
        [16, 128, 128],
    ];
    if width == 0 {
        return;
    }
    let bar_width = (width / 8).max(1);
    let shift = frame.wrapping_mul(4) % width;
    for row in output.chunks_exact_mut(width as usize * 2) {
        for (pair, pixels) in row.as_chunks_mut::<4>().0.iter_mut().enumerate() {
            let x = (pair as u32 * 2).wrapping_add(shift) % width;
            let [y, u, v] = BARS[((x / bar_width) & 7) as usize];
            *pixels = [y, u, y, v];
        }
    }
}
