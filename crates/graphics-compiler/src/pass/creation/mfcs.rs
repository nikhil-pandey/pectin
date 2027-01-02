//! Standalone AIR captures construct the complete native pass descriptor.
use super::{Attachment, Descriptor};

impl Descriptor {
    pub(crate) fn capture(width: u32, height: u32) -> Self {
        Self {
            width,
            height,
            ..Self::default()
        }
    }

    pub(crate) fn color_target(
        &mut self,
        slot: usize,
        pixel_format: u32,
        (handle, va): (u32, u32),
        pitch: u32,
        load: u8,
        store: u8,
    ) {
        self.color[slot] = Attachment {
            pixel_format,
            handle,
            va,
            pitch,
            width: self.width,
            height: self.height,
            load,
            store,
            ..Attachment::default()
        };
    }

    pub(crate) fn samples(&mut self, count: u32) {
        self.samples = count;
    }

    pub(crate) fn resolve(&mut self, (handle, va): (u32, u32), pitch: u32) {
        let target = &mut self.color[0];
        target.resolve = 1;
        target.resolve_handle = handle;
        target.resolve_va = va;
        target.resolve_pitch = pitch;
    }

    pub(crate) fn layers(&mut self, count: u32, stride: u32) {
        self.layers = count;
        self.color[0].layer_stride = stride;
    }

    pub(crate) fn clear_color(&mut self, slot: usize, clear: [f64; 4]) {
        self.color[slot].clear = clear;
    }

    pub(crate) fn clear_depth(&mut self, format: u32, value: f64) {
        self.depth.pixel_format = format;
        self.depth.load = 2;
        self.depth.clear[0] = value;
    }

    pub(crate) fn transient_depth_stencil(&mut self, depth: u32, stencil: u32) {
        if depth != 0 {
            self.depth.pixel_format = depth;
            self.depth.load = 2;
        }
        if stencil != 0 {
            self.stencil.pixel_format = stencil;
            self.stencil.load = 2;
        }
    }
}
