//! Render stages share the draw's UBO table and one zero-filled allocation per pass.
use crate::compiler::BUFFERS;
use crate::texture::SLOTS;
use core::mem::offset_of;

#[repr(u8)]
#[derive(Clone, Copy)]
pub(crate) enum Source {
    Upload,
    Buffer,
    AllocateZero,
    Zero,
    Texture,
}

#[repr(C)]
pub(crate) struct Binding {
    source: Source,
    slot: u8,
    index: u8,
    binning: bool,
    no_sync: bool,
    shared_read: bool,
}

const _: () = {
    assert!(BUFFERS == 31 && SLOTS == 16);
    assert!(size_of::<Binding>() == 6 && align_of::<Binding>() == 1);
    assert!(offset_of!(Binding, source) == 0 && offset_of!(Binding, slot) == 1);
    assert!(offset_of!(Binding, index) == 2 && offset_of!(Binding, binning) == 3);
    assert!(offset_of!(Binding, no_sync) == 4 && offset_of!(Binding, shared_read) == 5);
};

#[repr(u8)]
pub(crate) enum Status {
    Ready,
    UploadFailed,
    WrapFailed,
}

pub(crate) struct TextureFlags {
    pub clean: bool,
    pub owned: bool,
}

pub(crate) struct Stage {
    pub buffers: u32,
    pub textures: u32,
    pub vertex: bool,
    pub read_only: bool,
    pub has_zero: bool,
}

impl Stage {
    pub(crate) fn bind(
        mut self,
        upload_length: impl Fn(usize) -> u32,
        has_buffer: impl Fn(usize) -> bool,
        texture: impl Fn(usize) -> Option<TextureFlags>,
        mut perform: impl FnMut(Binding) -> bool,
    ) -> Status {
        // Slot 31 holds the parameter block. Fragment buffers start after
        // the vertex texture slots, leaving the same gap before their textures.
        let base = if self.vertex { 0 } else { 48 };
        for slot in 0..BUFFERS {
            if self.buffers & (1 << slot) == 0 {
                continue;
            }
            let source = if upload_length(slot) != 0 {
                Source::Upload
            } else if has_buffer(slot) {
                Source::Buffer
            } else if self.has_zero {
                Source::Zero
            } else {
                self.has_zero = true;
                Source::AllocateZero
            };
            if !perform(Binding {
                source,
                slot: slot as u8,
                index: base + slot as u8,
                binning: false,
                no_sync: false,
                shared_read: self.read_only,
            }) {
                return match source {
                    Source::Buffer => Status::WrapFailed,
                    _ => Status::UploadFailed,
                };
            }
        }
        for slot in 0..SLOTS {
            if self.textures & (1 << slot) == 0 {
                continue;
            }
            let Some(t) = texture(slot) else {
                continue;
            };
            // Sampling preserves the known producer state for a later TFU source.
            // A CPU-dirty alias still clears no_sync when the wrappers merge.
            if !perform(Binding {
                source: Source::Texture,
                slot: slot as u8,
                index: base + 32 + slot as u8,
                binning: self.vertex,
                no_sync: t.clean,
                shared_read: t.owned && self.read_only,
            }) {
                return Status::WrapFailed;
            }
        }
        Status::Ready
    }
}
