//! Render stages share the draw's UBO table and one zero-filled allocation per pass.
use crate::compiler::BUFFERS;
use crate::texture::SLOTS;
use core::mem::offset_of;

// Slot 31 holds the parameter block. Each stage reserves the same gap
// between its Metal buffers and textures in the shared draw table.
const TEXTURE_BASE: u8 = BUFFERS as u8 + 1;
const FRAGMENT_BASE: u8 = TEXTURE_BASE + SLOTS as u8;

// Only fragment [[buffer(n)]] loads need a new index. Leave the parameter
// block and all other UBO references untouched.
pub(crate) fn fragment_ubo(index: u32) -> u32 {
    if index < BUFFERS as u32 {
        u32::from(FRAGMENT_BASE) + index
    } else {
        index
    }
}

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
    pub(crate) source: Source,
    pub(crate) slot: u8,
    pub(crate) index: u8,
    pub(crate) binning: bool,
    pub(crate) no_sync: bool,
    pub(crate) shared_read: bool,
}

const _: () = {
    assert!(BUFFERS == 31 && SLOTS == 16);
    assert!(TEXTURE_BASE == 32 && FRAGMENT_BASE == 48);
    assert!(FRAGMENT_BASE + TEXTURE_BASE == 80);
    assert!(size_of::<Binding>() == 6 && align_of::<Binding>() == 1);
    assert!(offset_of!(Binding, source) == 0 && offset_of!(Binding, slot) == 1);
    assert!(offset_of!(Binding, index) == 2 && offset_of!(Binding, binning) == 3);
    assert!(offset_of!(Binding, no_sync) == 4 && offset_of!(Binding, shared_read) == 5);
};

pub(crate) enum Status {
    Ready,
    UploadFailed,
    WrapFailed,
}

pub(crate) struct TextureFlags {
    pub clean: bool,
    pub owned: bool,
    pub span: u32,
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
        mut perform: impl FnMut(Binding, Option<u32>, u32) -> bool,
    ) -> Status {
        let base = if self.vertex { 0 } else { FRAGMENT_BASE };
        for slot in 0..BUFFERS {
            if self.buffers & (1 << slot) == 0 {
                continue;
            }
            let length = upload_length(slot);
            let (source, upload) = if length != 0 {
                (Source::Upload, Some(length))
            } else if has_buffer(slot) {
                (Source::Buffer, None)
            } else if self.has_zero {
                (Source::Zero, None)
            } else {
                self.has_zero = true;
                (Source::AllocateZero, Some(16 << 10))
            };
            if !perform(
                Binding {
                    source,
                    slot: slot as u8,
                    index: base + slot as u8,
                    binning: false,
                    no_sync: false,
                    shared_read: self.read_only,
                },
                upload,
                0,
            ) {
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
            if !perform(
                Binding {
                    source: Source::Texture,
                    slot: slot as u8,
                    index: base + TEXTURE_BASE + slot as u8,
                    binning: self.vertex,
                    no_sync: t.clean,
                    shared_read: t.owned && self.read_only,
                },
                None,
                t.span,
            ) {
                return Status::WrapFailed;
            }
        }
        Status::Ready
    }
}
