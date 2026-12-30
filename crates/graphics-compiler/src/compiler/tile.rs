//! Metal tile dispatch from graphics/metal/device.m. Pass compatibility is
//! checked before ending the current render pass. The kernel runs afterwards.
#![forbid(unsafe_code)]

use super::Usage;
use crate::pass::{Diagnostic, error};
use core::ffi::CStr;

const TARGETS: usize = 8;

#[repr(C)]
#[derive(Default)]
pub(crate) struct Layout {
    formats: [usize; TARGETS],
    mask: u32,
    pixel_bytes: u32,
    advertised: u32,
}

impl Layout {
    // Only tile descriptors supply a reader. The compute path accepts an
    // explicit imageblock but cannot dispatch a kernel using tile targets.
    pub(crate) fn configure<F: Fn(u32) -> usize>(
        &mut self,
        usage: &Usage,
        mask: u32,
        pixel_bytes: u32,
        attachments: Option<impl FnOnce() -> F>,
    ) -> Option<Diagnostic> {
        if let Some(attachments) = attachments {
            if pixel_bytes != 0 {
                return Some(error(format_args!(
                    "an explicit imageblock (tile memory kept across the render pass) has no equivalent between V3D's tile passes"
                )));
            }
            if mask >> TARGETS != 0 {
                return Some(error(format_args!(
                    "tile memory render target above {}",
                    TARGETS - 1
                )));
            }
            // Do not query the descriptor for an unsupported pipeline. For
            // a supported one, copy all formats up to the first missing slot.
            let format = attachments();
            for (index, slot) in self.formats.iter_mut().enumerate() {
                *slot = format(index as u32);
                if mask & (1 << index) != 0 && *slot == 0 {
                    return Some(error(format_args!(
                        "render target {index} of its tile memory has no pixel format"
                    )));
                }
            }
        } else if mask != 0 {
            return Some(error(format_args!(
                "a tile function (tile memory) runs in a tile render pipeline only (newRenderPipelineStateWithTileDescriptor:)"
            )));
        }
        self.mask = mask;
        self.pixel_bytes = pixel_bytes;
        self.advertised = usage.thread_limit(true);
        None
    }
}

#[repr(C)]
pub(crate) struct Pass {
    samples: u32,
    layers: u32,
    formats: [u32; TARGETS],
    pipeline: bool,
    color: bool,
    depth: bool,
    stencil: bool,
}

impl Pass {
    pub(crate) fn rejection(&self) -> Option<&'static CStr> {
        if !self.pipeline {
            Some(c"dispatchThreadsPerTile: without a tile render pipeline state")
        } else if !self.color {
            Some(c"dispatchThreadsPerTile: the pass has no colour attachment")
        } else if self.depth || self.stencil {
            Some(c"dispatchThreadsPerTile: depth/stencil attachments are unsupported")
        } else if self.samples == 4 {
            Some(c"dispatchThreadsPerTile: in a 4x pass (tile functions see one sample per pixel here)")
        } else if self.layers > 1 {
            Some(c"dispatchThreadsPerTile: in a layered pass (the tile function runs on one slice of each attachment here)")
        } else {
            None
        }
    }

    // A resumed render pass loads every attached color, including targets
    // the intervening tile function did not reference.
    pub(crate) fn resume(&self) -> impl Iterator<Item = u8> {
        (0..TARGETS as u8).filter(|&index| self.formats[index as usize] != 0)
    }
}

pub(crate) fn dimension(requested: u32) -> u32 {
    if requested == 0 { 32 } else { requested }
}

#[repr(C)]
pub(crate) struct Dispatch {
    threads: [usize; 3],
    width: u32,
    height: u32,
    tile_width: u32,
    tile_height: u32,
    attachments: u32,
    match_tile: bool,
}

#[repr(C)]
pub(crate) struct Attachment {
    level: usize,
    image: usize,
    format: usize,
    expected: usize,
    present: bool,
}

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct Binding {
    target: u8,
    slot: u8,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Plan {
    groups: [u32; 2],
    count: u32,
    bindings: [Binding; TARGETS],
}

impl Dispatch {
    pub(crate) fn plan(
        &self,
        usage: &Usage,
        mask: u32,
        read: impl Fn(u32) -> Attachment,
        plan: &mut Plan,
    ) -> Option<Diagnostic> {
        let [x, y, z] = self.threads;
        let (tw, th) = (self.tile_width, self.tile_height);
        let limit = usage.thread_limit(true);
        if self.width == 0 || self.height == 0 {
            return Some(error(format_args!("the pass has no render area")));
        }
        if x == 0
            || y == 0
            || z != 1
            || x > tw as usize
            || y > th as usize
            || x * y > limit as usize
        {
            return Some(error(format_args!(
                "{x}x{y}x{z} threads for a {tw}x{th} tile (at most {limit} threads)"
            )));
        }
        // air2nir's tile_thread uses Apple's 2x2-quad order.
        if x & 1 != 0 || y & 1 != 0 || x > 32 || y > 32 {
            return Some(error(format_args!(
                "{x}x{y} threads per tile (V3D runs tile functions with an even number of threads up to 32 in each direction, in Apple's 2x2-quad order)"
            )));
        }
        if self.match_tile && (x != tw as usize || y != th as usize) {
            return Some(error(format_args!(
                "threadgroupSizeMatchesTileSize, but {x}x{y} threads for a {tw}x{th} tile"
            )));
        }
        *plan = Plan::default();
        for i in 0..TARGETS as u32 {
            if mask & (1 << i) == 0 {
                continue;
            }
            let Some(target) = (i < self.attachments)
                .then(|| read(i))
                .filter(|a| a.present)
            else {
                let note = if self.attachments == 1 {
                    " (this render encoder keeps colour attachment 0 only)"
                } else {
                    ""
                };
                return Some(error(format_args!(
                    "render target {i} of its tile memory is not a colour attachment of the pass{note}"
                )));
            };
            if target.level != 0 {
                return Some(error(format_args!(
                    "colour attachment {i} is mipmap level {} (tile memory of level 0 only)",
                    target.level
                )));
            }
            if target.image != 0 {
                return Some(error(format_args!(
                    "colour attachment {i} is slice / depth plane {} (tile memory of the first image only)",
                    target.image
                )));
            }
            if target.format != target.expected {
                return Some(error(format_args!(
                    "colour attachment {i} has pixel format {}, the tile pipeline {}",
                    target.format, target.expected
                )));
            }
            plan.bindings[plan.count as usize] = Binding {
                target: i as u8,
                slot: 15 - i as u8,
            };
            plan.count += 1;
        }
        // Both tile axes are nonzero after the thread checks. Preserve the
        // uint32_t numerator, including wrap near the maximum render size.
        plan.groups = [
            self.width.wrapping_add(tw - 1) / tw,
            self.height.wrapping_add(th - 1) / th,
        ];
        None
    }
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Layout>() == 80 && align_of::<Layout>() == 8);
    assert!(offset_of!(Layout, formats) == 0 && offset_of!(Layout, mask) == 64);
    assert!(offset_of!(Layout, pixel_bytes) == 68 && offset_of!(Layout, advertised) == 72);
    assert!(size_of::<Pass>() == 44 && align_of::<Pass>() == 4);
    assert!(offset_of!(Pass, samples) == 0 && offset_of!(Pass, layers) == 4);
    assert!(offset_of!(Pass, formats) == 8 && offset_of!(Pass, pipeline) == 40);
    assert!(
        offset_of!(Pass, color) == 41
            && offset_of!(Pass, depth) == 42
            && offset_of!(Pass, stencil) == 43
    );
    assert!(size_of::<Dispatch>() == 48 && align_of::<Dispatch>() == 8);
    assert!(offset_of!(Dispatch, threads) == 0 && offset_of!(Dispatch, width) == 24);
    assert!(offset_of!(Dispatch, height) == 28 && offset_of!(Dispatch, tile_width) == 32);
    assert!(offset_of!(Dispatch, tile_height) == 36 && offset_of!(Dispatch, attachments) == 40);
    assert!(offset_of!(Dispatch, match_tile) == 44);
    assert!(size_of::<Attachment>() == 40 && align_of::<Attachment>() == 8);
    assert!(offset_of!(Attachment, level) == 0 && offset_of!(Attachment, image) == 8);
    assert!(offset_of!(Attachment, format) == 16 && offset_of!(Attachment, expected) == 24);
    assert!(offset_of!(Attachment, present) == 32);
    assert!(size_of::<Binding>() == 2 && align_of::<Binding>() == 1);
    assert!(offset_of!(Binding, target) == 0 && offset_of!(Binding, slot) == 1);
    assert!(size_of::<Plan>() == 28 && align_of::<Plan>() == 4);
    assert!(offset_of!(Plan, groups) == 0 && offset_of!(Plan, count) == 8);
    assert!(offset_of!(Plan, bindings) == 12);
};
