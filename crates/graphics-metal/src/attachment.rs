//! Application render-pass attachment decisions from graphics/metal/device.m at 1c256e0.
#![forbid(unsafe_code)]

use crate::texture::level_images;

#[repr(C)]
pub(crate) enum ImageError {
    None,
    VolumeSlice,
    DepthPlane,
    Image,
    Layers,
}

#[repr(C)]
pub(crate) struct Image {
    pub index: usize,
    pub error: ImageError,
}

pub(crate) fn image(
    images: usize,
    volume: bool,
    level: usize,
    slice: usize,
    plane: usize,
    layers: usize,
) -> Image {
    let index = if volume { plane } else { slice };
    let count = level_images(images, volume, level);
    let error = if volume && slice != 0 {
        ImageError::VolumeSlice
    } else if !volume && plane != 0 {
        ImageError::DepthPlane
    } else if index >= count {
        ImageError::Image
    } else if layers > 1 && index.wrapping_add(layers) > count {
        // Preserve the NSUInteger comparison pending P083. The caller checks the
        // mip before reporting this error and never uses the sum as an address.
        ImageError::Layers
    } else {
        ImageError::None
    };
    Image { index, error }
}

// MTLStoreAction in the SDK's MTLRenderPass.h.
const STORE: usize = 1;
const RESOLVE: usize = 2;
const STORE_AND_RESOLVE: usize = 3;
const UNKNOWN: usize = 4;

#[repr(C)]
pub(crate) enum ActionError {
    None,
    DepthStencilResolve,
    SingleSampleResolve,
    MissingResolve,
}

#[repr(C)]
pub(crate) struct Action {
    pub samples: u32,
    pub store: bool,
    pub resolve: bool,
    pub error: ActionError,
}

pub(crate) fn action(color: bool, multisample: bool, target: bool, store: usize) -> Action {
    let resolve = matches!(store, RESOLVE | STORE_AND_RESOLVE);
    let error = if target && !color {
        ActionError::DepthStencilResolve
    } else if target && !multisample {
        ActionError::SingleSampleResolve
    } else if !target && resolve {
        ActionError::MissingResolve
    } else {
        ActionError::None
    };
    // Unknown reserves backing until the encoder sets the action. A single-sample
    // color attachment may be stored even for Don't Care.
    Action {
        samples: if multisample { 4 } else { 1 },
        store: matches!(store, STORE | UNKNOWN)
            || (color && (!multisample || store == STORE_AND_RESOLVE)),
        resolve: target && (resolve || store == UNKNOWN),
        error,
    }
}

#[repr(C)]
pub(crate) struct Pass {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub mismatch: bool,
}

impl Pass {
    // Depth and stencil participate in the sample check immediately, but their
    // sizes only constrain the render area after both attachments are accepted.
    pub(crate) fn include(mut self, samples: u32, size: Option<(u32, u32)>) -> Self {
        self.mismatch = samples != 0 && self.samples != 0 && samples != self.samples;
        if samples != 0 {
            self.samples = samples;
        }
        if let Some((width, height)) = size {
            if self.width == 0 || width < self.width {
                self.width = width;
            }
            if self.height == 0 || height < self.height {
                self.height = height;
            }
        }
        self
    }
}
