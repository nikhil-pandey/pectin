//! Mirror transfers at compute dispatch and render pass completion.
#![forbid(unsafe_code)]

use core::ffi::c_void;

#[repr(u8)]
pub(crate) enum Upload {
    Compute,
    Application,
    Window,
}

impl Upload {
    pub(crate) fn run<T>(&self, buffers: &[T], uploaded: &mut usize, mut upload: impl FnMut(&T)) {
        // Splits can already have submitted GPU stores to the first buffers.
        // Uploading them a second time would overwrite those stores.
        if matches!(self, Self::Compute) {
            buffers.iter().for_each(upload);
            return;
        }
        while let Some(buffer) = buffers.get(*uploaded) {
            upload(buffer);
            *uploaded += 1;
        }
        // A tile dispatch can start another pass with the same application
        // resources. WindowServer still needs the uploaded prefix for bounds.
        if matches!(self, Self::Application) {
            *uploaded = 0;
        }
    }
}

#[repr(C)]
pub(crate) struct Stores<'a> {
    pub colors: &'a [*mut c_void; 8],
    pub resolves: &'a [*mut c_void; 8],
    pub aspects: &'a [*mut c_void; 2],
    pub store: [u8; 8],
    pub resolve: [u8; 8],
    pub depth: u8,
    pub stencil: u8,
}

impl Stores<'_> {
    pub(crate) fn visit(&self, mut write: impl FnMut(*mut c_void)) {
        for i in 0..self.colors.len() {
            if self.store[i] != 0 {
                write(self.colors[i]);
            }
            if self.resolve[i] != 0 {
                write(self.resolves[i]);
            }
        }
        let [depth, stencil] = *self.aspects;
        if self.depth != 0 {
            write(depth);
        }
        // The native copy compares texture identities, even when only
        // stencil is stored. Notification uses a separate condition.
        if self.stencil != 0 && stencil != depth {
            write(stencil);
        }
    }
}

// A client may wrap read-only constant data. Compare exactly the original
// 4096-byte chunks and the short final chunk before allowing a write.
pub(crate) fn chunks(length: usize) -> impl Iterator<Item = (usize, usize)> {
    const CHUNK: usize = 4096;
    (0..length)
        .step_by(CHUNK)
        .map(move |offset| (offset, CHUNK.min(length - offset)))
}
