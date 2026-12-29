//! WindowServer fragment buffer 1 in graphics/metal/device.m::_rvDraw at 5e98037.
#![forbid(unsafe_code)]

use crate::draw::{Blend, Fragment, Operation, Texture};
use crate::math_ffi::finite;

#[repr(C)]
pub(crate) struct Fields {
    pub active: bool,
    pub arguments: bool,
    pub glass: bool,
    pub image: bool,
    pub blend: bool,
    pub texture: bool,
    pub matrix3: bool,
    pub sdf: bool,
}

impl Fields {
    pub(crate) fn select(
        fragment: i32,
        operation: i32,
        inputs: [i32; 2],
        texture_fn: i32,
        blend_fn: i32,
        tint: i32,
    ) -> Self {
        let generic = fragment == Fragment::Generic as i32;
        // RV_IN_HAS_ARG selects the two sampled distance fields, the rounded
        // Gaussian rectangle and the analytic rectangle distance field.
        let arguments = generic
            || (fragment == Fragment::Quartz as i32
                && inputs
                    .iter()
                    .any(|input| matches!(input, 15 | 16 | 22 | 24)));
        let glass = tint == 2;
        let image =
            generic || operation == Operation::Vcm as i32 || operation == Operation::Bvc as i32;
        let blend = generic || blend_fn == Blend::Vcm as i32;
        let texture = generic || texture_fn != Texture::None as i32;
        let sdf = generic || blend_fn == Blend::Sdf as i32;
        Self {
            active: arguments || glass || image || blend || texture || sdf,
            arguments,
            glass,
            image,
            blend,
            texture,
            matrix3: texture_fn == Texture::Matrix3 as i32
                || texture_fn == Texture::Matrix3Bias as i32,
            sdf,
        }
    }

    // Only inline uniforms of at least 384 bytes use the float layout.
    // A longer bound buffer still uses the half layout.
    pub(crate) fn layout(&self, length: usize, inline: bool) -> Layout {
        let floats = inline && length >= 384;
        let union = if floats {
            Source::Float(272)
        } else {
            Source::Half(208)
        };
        let blend = if floats {
            Source::Float(96)
        } else {
            Source::Half(96)
        };
        Layout {
            image: (self.image && length >= 252).then_some(union),
            blend: (self.blend && length >= 140).then_some(blend),
            texture: (self.texture && length >= 232).then_some(union),
            matrix: if self.texture && !floats && length >= 248 {
                if length >= 264 { 28 } else { 20 }
            } else {
                0
            },
            sdf: (self.sdf && length >= 98).then_some(blend),
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) enum Source {
    Half(usize),
    Float(usize),
}

pub(crate) struct Layout {
    pub image: Option<Source>,
    pub blend: Option<Source>,
    pub texture: Option<Source>,
    pub matrix: usize,
    pub sdf: Option<Source>,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Glass {
    pub width: f32,
    pub height: f32,
    pub radius: f32,
    pub present: bool,
    pub valid: bool,
}

impl Glass {
    pub(crate) fn decode(width: f32, height: f32, mut radius: f32) -> Self {
        let mut glass = Self {
            present: true,
            ..Self::default()
        };
        if finite(radius) && width > 0.5 && height > 0.5 && width < 16384.0 && height < 16384.0 {
            let limit = width.min(height);
            if radius < 0.0 {
                radius = 0.0;
            }
            if radius > limit {
                radius = limit;
            }
            glass.width = width;
            glass.height = height;
            glass.radius = radius;
            glass.valid = true;
        }
        glass
    }
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Colors {
    pub image: [f32; 2],
    pub blend: [f32; 2],
    pub sdf: f32,
    pub image_valid: bool,
    pub blend_valid: bool,
    pub texture_valid: bool,
    pub matrix_available: bool,
}

fn matrix(input: Option<[f32; 22]>, output: &mut [f32; 20]) -> Option<[f32; 2]> {
    let values = input?;
    if !values.iter().all(|x| x.abs() <= 8.0) {
        return None;
    }
    output.copy_from_slice(&values[..20]);
    Some([values[20], values[21]])
}

impl Colors {
    pub(crate) fn image(&mut self, input: Option<[f32; 22]>, output: &mut [f32; 20]) {
        if let Some(parameters) = matrix(input, output) {
            self.image_valid = true;
            self.image = parameters;
        } else {
            // The image transform starts from identity. An invalid blend
            // matrix instead leaves the zeroed blend coefficients untouched.
            *output = [0.; 20];
            for i in [0, 5, 10, 15] {
                output[i] = 1.0;
            }
        }
    }

    pub(crate) fn blend(&mut self, input: Option<[f32; 22]>, output: &mut [f32; 20]) {
        if let Some(parameters) = matrix(input, output) {
            self.blend_valid = true;
            self.blend = parameters;
        }
    }

    pub(crate) fn texture(
        &mut self,
        input: Option<[f32; 12]>,
        matrix3: bool,
        output: &mut [f32; 12],
    ) {
        if let Some(values) = input.filter(|v| v.iter().all(|x| x.abs() <= 64.0)) {
            *output = values;
            self.texture_valid = true;
        } else if matrix3 {
            *output = [0.; 12];
            for i in [0, 4, 8] {
                output[i] = 1.0;
            }
        } else {
            output[..4].copy_from_slice(&[0., 0., 1., 0.]);
        }
    }

    pub(crate) fn coefficients(&mut self, input: &[f32], output: &mut [f32; 28]) {
        // The optional last eight terms are sanitized but do not take
        // part in the check for a complete color matrix.
        self.matrix_available = input[..20].iter().copied().all(finite);
        for (out, &value) in output.iter_mut().zip(input) {
            *out = if finite(value) { value } else { 0.0 };
        }
    }

    pub(crate) fn smoothing(&mut self, value: f32) {
        if value > 0.0 && value < 1e4 {
            self.sdf = value;
        }
    }
}
