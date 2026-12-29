//! WindowServer vertex pulls from encoder/geometry.h and device.m at 577ec4d.
#![forbid(unsafe_code)]

pub(crate) mod project;

use crate::draw::Vertex;
use crate::encoder::{Geometry, geometry, record};
use core::ops::Range;

#[repr(C)]
pub(crate) struct Sources {
    pub position: i8,
    pub texture0: i8,
    pub texture1: i8,
    pub color: i8,
    pub transform: u8,
}

pub(crate) fn sources(shader: i32, formats: &[u8; 8], buffers: &[u8; 8]) -> Sources {
    let mut slots = Sources {
        position: -1,
        texture0: -1,
        texture1: -1,
        color: -1,
        transform: 1,
    };
    if shader == Vertex::Quartz as i32 {
        slots.position = 0;
        slots.texture0 = 1;
        slots.texture1 = 2;
        slots.color = 3;
        slots.transform = 2;
    } else if shader == Vertex::QuartzGeneric as i32 {
        slots.transform = 2;
    } else if shader == Vertex::SkyLightTexture as i32 {
        slots.position = 0;
        slots.texture0 = 1;
    } else if shader == Vertex::SkyLightColor as i32 {
        slots.position = 1;
        slots.color = 0;
    } else if shader == Vertex::Descriptor as i32 {
        slots.position = 0;
        for (index, (&format, &buffer)) in formats.iter().zip(buffers).enumerate() {
            if format != 0 && buffer == 1 {
                slots.transform = 2;
            }
            if index == 0 {
                continue;
            }
            if slots.texture0 < 0 && matches!(format, 29 | 25) {
                slots.texture0 = index as i8;
            } else if slots.color < 0 && matches!(format, 31 | 27 | 9 | 42) {
                slots.color = index as i8;
            }
        }
    }
    slots
}

// rv_half_to_float expands the NaN payload verbatim. The generic QuartzCore
// color path used a _Float16 conversion, which also quiets a signaling NaN.
pub(crate) fn half(bits: u16, color: bool) -> f32 {
    let sign = u32::from(bits & 0x8000) << 16;
    let exponent = u32::from(bits >> 10) & 31;
    let fraction = u32::from(bits & 1023);
    let magnitude = match exponent {
        0 => (fraction as f32 / 16_777_216.0).to_bits(),
        31 if color && fraction != 0 => 0x7fc0_0000 | fraction << 13,
        31 => 0x7f80_0000 | fraction << 13,
        _ => ((exponent + 112) << 23) | fraction << 13,
    };
    f32::from_bits(sign | magnitude)
}

// Supported MTLVertexFormat values. Only these bytes belong to the field,
// even when the backing buffer contains many more records.
pub(crate) fn width(format: usize) -> Option<usize> {
    match format {
        28..=31 => Some(4 * (format - 27)),
        25..=27 => Some(2 * (format - 23)),
        53 => Some(2),
        3 | 9 | 13 | 16 | 19 | 22 | 42 => Some(4),
        _ => None,
    }
}

fn floats(bytes: &[u8], out: &mut [f32]) {
    for (entry, &raw) in out.iter_mut().zip(bytes.as_chunks::<4>().0) {
        *entry = f32::from_ne_bytes(raw);
    }
}

fn channels(bytes: &[u8], out: &mut [f32; 4]) {
    for (entry, &byte) in out.iter_mut().zip(bytes) {
        *entry = f32::from(byte) * (1.0 / 255.0);
    }
}

pub(crate) fn attribute(format: usize, bytes: &[u8]) -> [f32; 4] {
    let mut out = [0., 0., 0., 1.];
    match format {
        28..=31 => floats(bytes, &mut out),
        25..=27 | 53 => {
            for (entry, &raw) in out.iter_mut().zip(bytes.as_chunks::<2>().0) {
                *entry = half(u16::from_ne_bytes(raw), false);
            }
        }
        9 | 42 => {
            channels(bytes, &mut out);
            if format == 42 {
                out.swap(0, 2);
            }
        }
        3 => {
            for (entry, &byte) in out.iter_mut().zip(bytes) {
                *entry = f32::from(byte);
            }
        }
        13 | 16 | 19 | 22 => {
            for (entry, &raw) in out.iter_mut().zip(bytes.as_chunks::<2>().0) {
                *entry = match format {
                    13 => f32::from(u16::from_ne_bytes(raw)),
                    16 => f32::from(i16::from_ne_bytes(raw)),
                    19 => f32::from(u16::from_ne_bytes(raw)) / 65535.,
                    _ => f32::from(i16::from_ne_bytes(raw)) / 32767.,
                };
            }
        }
        _ => {}
    }
    out
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Pulled {
    pub position: [f32; 4],
    pub texture0: [f32; 2],
    pub texture1: [f32; 2],
    pub color: [f32; 4],
    pub valid: bool,
}

impl Geometry {
    // A complete record is mandatory. Its trailing padding and the point
    // diameter between position and color are not part of the vertex read.
    pub(crate) fn fields(
        &self,
        bytes: usize,
        index: usize,
    ) -> Option<(Range<usize>, Range<usize>)> {
        let stride = self.stride as usize;
        let start = record(bytes, 0, index, stride, stride);
        if !start.valid || *self != geometry(self.kind as u8, self.packed) {
            return None;
        }
        let position_bytes = if self.kind == 0 { 32 } else { 8 };
        let color = start.offset + self.color_offset as usize;
        let color_bytes = if self.packed { 4 } else { 8 };
        Some((
            start.offset..start.offset + position_bytes,
            color..color + color_bytes,
        ))
    }

    pub(crate) fn pull(&self, coordinates: &[u8], color: &[u8]) -> Pulled {
        let mut values = [0.; 8];
        values[3] = 1.;
        floats(coordinates, &mut values);
        let mut rgba = [0.; 4];
        if self.packed {
            channels(color, &mut rgba);
        } else {
            for (entry, &raw) in rgba.iter_mut().zip(color.as_chunks::<2>().0) {
                *entry = half(u16::from_ne_bytes(raw), true);
            }
        }
        let [x, y, z, w, u0, v0, u1, v1] = values;
        Pulled {
            position: [x, y, z, w],
            texture0: [u0, v0],
            texture1: [u1, v1],
            color: rgba,
            valid: true,
        }
    }
}
