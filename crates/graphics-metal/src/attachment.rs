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

fn resolves(store: usize) -> bool {
    matches!(store, RESOLVE | STORE_AND_RESOLVE)
}

fn stores_samples(store: usize) -> bool {
    matches!(store, STORE | STORE_AND_RESOLVE | UNKNOWN)
}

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
    let resolve = resolves(store);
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
        store: if color {
            !multisample || stores_samples(store)
        } else {
            matches!(store, STORE | UNKNOWN)
        },
        resolve: target && (resolve || store == UNKNOWN),
        error,
    }
}

// Late store actions from graphics/metal/device.m at 3d268fa. The pass may already
// have backing reserved by an Unknown action in the original descriptor.
#[repr(u8)]
pub(crate) enum ColorChange {
    Ignore,
    Apply,
    MissingAttachment,
    SingleSampleResolve,
}

#[repr(C)]
pub(crate) struct ColorStore {
    pub change: ColorChange,
    pub store: bool,
    pub resolve: bool,
    pub shader_resolve: u8,
}

pub(crate) fn color_store(
    action: usize,
    bound: bool,
    samples: u32,
    shader_bit: u8,
    shader_resolve: u8,
) -> ColorStore {
    let resolve = resolves(action);
    let change = if bound && samples == 4 {
        ColorChange::Apply
    } else if !resolve {
        ColorChange::Ignore
    } else if !bound {
        ColorChange::MissingAttachment
    } else {
        ColorChange::SingleSampleResolve
    };
    // A shader resolve needs stored samples and must not also run on the tile buffer.
    // Unlike descriptor setup, a late Unknown clears the resolve request.
    ColorStore {
        change,
        store: stores_samples(action) || (resolve && shader_bit != 0),
        resolve: resolve && shader_bit == 0,
        shader_resolve: if resolve {
            shader_resolve | shader_bit
        } else {
            shader_resolve & !shader_bit
        },
    }
}

#[repr(u8)]
pub(crate) enum AspectStore {
    Ignore,
    UnsupportedResolve,
    Store,
    Discard,
}

pub(crate) fn aspect_store(action: usize, bound: bool) -> AspectStore {
    if resolves(action) {
        AspectStore::UnsupportedResolve
    } else if !bound || action == UNKNOWN {
        AspectStore::Ignore
    } else if action == STORE {
        AspectStore::Store
    } else {
        AspectStore::Discard
    }
}

#[repr(C)]
pub(crate) struct Attachment {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub pixel_format: u32,
    pub slot: u8,
    pub target: bool,
    pub resolve: bool,
}

#[repr(C)]
pub(crate) struct Pass {
    pub width: u32,
    pub height: u32,
    pub samples: u32,
    pub mismatch: bool,
    pub shader_bit: u8,
    pub resolve_bit: u8,
}

impl Pass {
    // Depth and stencil participate in the sample check immediately, but their
    // sizes only constrain the render area after both attachments are accepted.
    pub(crate) fn include(mut self, attachment: Attachment) -> Self {
        let Attachment {
            width,
            height,
            samples,
            pixel_format,
            slot,
            target,
            resolve,
        } = attachment;
        self.mismatch = samples != 0 && self.samples != 0 && samples != self.samples;
        if samples != 0 {
            self.samples = samples;
        }
        if pixel_format != 0 {
            if self.width == 0 || width < self.width {
                self.width = width;
            }
            if self.height == 0 || height < self.height {
                self.height = height;
            }
        }
        // A resolve target reserves a shader slot even if the initial action
        // does not use it. The encoder may request a resolve before ending.
        self.shader_bit = if target && !pectin_graphics_layout::image::metal_resolves(pixel_format)
        {
            1_u8.checked_shl(u32::from(slot)).unwrap_or(0)
        } else {
            0
        };
        self.resolve_bit = if resolve { self.shader_bit } else { 0 };
        self
    }
}
