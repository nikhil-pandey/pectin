//! Metal pipelines keep two serialized Mesa shaders. Publish both stages
//! together and release both scratch copies on any failed restoration.
#![forbid(unsafe_code)]

#[cfg(test)]
pub(crate) mod parity;

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Header {
    vertex: u32,
    fragment: u32,
    pub(crate) varyings: u32,
    reserved: u32,
}

#[repr(u8)]
#[cfg_attr(test, derive(Debug, PartialEq, Clone, Copy))]
pub(crate) enum Step {
    Copy = 0,
    Clone = 1,
    Reset = 2,
    Release = 3,
    PackVertex = 4,
    PackFragment = 5,
    Store = 6,
    DiskKey = 7,
    Read = 8,
    Hit = 9,
    Lock = 10,
    Vertex = 11,
    Fragment = 12,
    NullFragment = 13,
    Unlock = 14,
    StagesReady = 15,
    Validate = 16,
    ValidateVertexOnly = 17,
    Inspect = 18,
    PackFailed = 19,
}

impl Header {
    pub(crate) fn lengths(self) -> [usize; 2] {
        [self.vertex as usize, self.fragment as usize]
    }

    pub(crate) fn restore_pair(
        bytes: &[u8],
        mut step: impl FnMut(Step, [&[u8]; 2]) -> bool,
    ) -> bool {
        // rp_disk_pair starts with this header, then two native AIR info
        // records. Read only their stage words before validating the payload.
        // Other bytes can include padding and are never typed as Rust fields.
        let Some((pair, payload)) = bytes.split_at_checked(1424) else {
            return false;
        };
        let word = |offset: usize| {
            u32::from_ne_bytes(pair[offset..offset + 4].try_into().expect("pair word"))
        };
        let header = Self {
            vertex: word(0),
            fragment: word(4),
            varyings: word(8),
            reserved: word(12),
        };
        header.restore(payload.len(), word(16) as i32, word(720) as i32, |op| {
            // The length check precedes every callback, including Reset.
            let (vertex, fragment) = payload.split_at(header.vertex as usize);
            step(op, [vertex, fragment])
        })
    }

    pub(crate) fn restore(
        self,
        payload: usize,
        vertex: i32,
        fragment: i32,
        mut step: impl FnMut(Step) -> bool,
    ) -> bool {
        // The reserved word was padding in earlier files. Ignore it on read.
        if self.vertex == 0
            || self.fragment == 0
            || self.vertex as usize + self.fragment as usize != payload
            || vertex != 0
            || fragment != 4
            || self.varyings > 32
        {
            return false;
        }
        if step(Step::Copy) && step(Step::Clone) {
            return true;
        }
        step(Step::Reset);
        false
    }

    pub(crate) fn store(vertex: usize, fragment: usize, varyings: u32) -> Option<Self> {
        if vertex.wrapping_add(fragment) > 8 << 20 {
            return None;
        }
        Some(Self {
            vertex: vertex as u32,
            fragment: fragment as u32,
            varyings,
            reserved: 0,
        })
    }
}

pub(crate) fn finish(hit: bool, cacheable: bool, mut step: impl FnMut(Step) -> bool) -> bool {
    if hit {
        step(Step::Release);
    } else {
        if !step(Step::PackVertex) || !step(Step::PackFragment) {
            return false;
        }
        if cacheable {
            // Failure to populate the disk cache does not fail compilation.
            step(Step::Store);
        }
    }
    true
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<Header>() == 16 && align_of::<Header>() == 4);
    assert!(offset_of!(Header, vertex) == 0 && offset_of!(Header, fragment) == 4);
    assert!(offset_of!(Header, varyings) == 8 && offset_of!(Header, reserved) == 12);
    assert!(size_of::<usize>() == 8);
};

pub(crate) type Names = [[u8; 128]; 2];

// Keep the terminator and the original bytes, including non-UTF-8 names.
// A failed length check skips allocation and takes the original OOM path.
pub(crate) fn save_names(names: [&[u8]; 2], storage: &mut Names) -> bool {
    for (name, slot) in names.into_iter().zip(storage) {
        let Some(dst) = slot.get_mut(..name.len()) else {
            return false;
        };
        dst.copy_from_slice(name);
    }
    true
}

// The first byte-identical local key wins. The registry lock pins the list
// through the subsequent retain or publication of a new pipeline.
pub(crate) fn shared_pipeline<'a, P>(
    key: &[u8],
    mut candidates: impl Iterator<Item = (P, &'a [u8])>,
) -> Option<P> {
    candidates.find_map(|(pipeline, bytes)| (bytes == key).then_some(pipeline))
}

/// Presence of AIR modules and linked functions in one pipeline descriptor.
pub(crate) struct Stages {
    pub vertex: bool,
    pub fragment: bool,
    pub vertex_linked: bool,
    pub fragment_linked: bool,
}

pub(crate) enum Create<'a> {
    VertexOnly,
    Reject(core::fmt::Arguments<'a>),
    Allocate(&'a super::Samples),
    Colors(&'a super::ColorPlan),
    Free,
    Defer,
    Translate,
    Destroy,
}

impl Stages {
    pub(crate) fn create(
        &self,
        state: &super::PipelineState,
        deferred: bool,
        mut step: impl FnMut(Create<'_>) -> bool,
    ) -> bool {
        use Create::*;
        let samples = super::samples(
            state.sample_count,
            state.alpha_to_coverage != 0,
            state.has_sample_mask != 0,
        );
        let rasterize = state.rasterization_enabled != 0;
        if !rasterize && self.fragment {
            step(VertexOnly);
        }
        if samples.count == 0 {
            step(Reject(format_args!(
                "{} samples per pixel: V3D rasterises 1 or 4 (rasterSampleCount)",
                state.sample_count
            )));
            return false;
        }
        if !step(Allocate(&samples)) {
            return false;
        }
        // Allocation failure takes precedence over an invalid attachment.
        let colors = super::color_plan(
            &state.color,
            rasterize && self.fragment,
            samples.msaa,
            state.alpha_to_one != 0,
            pectin_graphics_layout::image::blends,
        );
        let i = usize::from(colors.failed);
        let accepted = match colors.error {
            super::ColorError::None => step(Colors(&colors)),
            super::ColorError::Format => step(Reject(format_args!(
                "colour attachment {i}: pixel format {} is not supported as a render target",
                state.color[i].pixel_format
            ))),
            super::ColorError::Xr => step(Reject(format_args!(
                "BGR10_XR requires single-sample colour 0 without fixed blending or alpha-to-one"
            ))),
            super::ColorError::Blend => step(Reject(format_args!(
                "colour attachment {i}: unknown blend factor or operation"
            ))),
        };
        if !accepted {
            step(Free);
            return false;
        }
        if deferred && rasterize && self.fragment {
            if self.vertex_linked || self.fragment_linked {
                step(Reject(format_args!(
                    "linked functions are not taken with deferred translation"
                )));
                step(Free);
                return false;
            }
            // The queue takes ownership, including cleanup on failure.
            return step(Defer);
        }
        // Validate application AIR now. Draws request compiled variants later.
        if !step(Translate) {
            step(Destroy);
            return false;
        }
        true
    }

    pub(crate) fn translate(
        &self,
        state: &super::PipelineState,
        mut apply: impl FnMut(Step) -> bool,
    ) -> bool {
        use Step::*;
        let cacheable = self.vertex
            && self.fragment
            && !self.vertex_linked
            && !self.fragment_linked
            && apply(DiskKey);
        let hit = cacheable && apply(Read);
        if hit {
            apply(Hit);
        } else {
            apply(Lock);
            if apply(Vertex) {
                apply(if self.fragment {
                    Fragment
                } else {
                    NullFragment
                });
            }
            apply(Unlock);
        }
        if !apply(StagesReady) {
            return false;
        }
        let validate = if state.rasterization_enabled == 0 {
            ValidateVertexOnly
        } else {
            Validate
        };
        if !apply(validate) {
            return false;
        }
        // Both fresh and restored shaders must still be live for inspection.
        apply(Inspect);
        if !finish(hit, cacheable, &mut apply) {
            apply(PackFailed);
            return false;
        }
        true
    }

    // These two inspected 26B131 shaders return buffer(2)'s float4x4 times
    // attribute(0) as position. Require the exact AIR as well as its layout.
    pub(crate) fn fixed_position<'a>(
        &self,
        state: &super::PipelineState,
        first: u8,
        buffers: u32,
        size: usize,
        name: impl Fn() -> Option<&'a [u8]>,
        digest: impl FnOnce() -> [u8; 32],
    ) -> Option<bool> {
        let attr = &state.attr[0];
        let layout = &state.layout[1];
        if !self.vertex
            || self.vertex_linked
            || first != 0
            || attr.format != 31
            || attr.buffer != 1
            || attr.offset != 0
            || layout.stride != 48
            || layout.step_function != 1
            || layout.step_rate != 1
            || buffers & 4 == 0
        {
            return None;
        }
        let expected = match size {
            11536 if name()? == b"fixed_vert_lph_spc" => [
                0x2f, 0x96, 0xbd, 0xab, 0x73, 0xe9, 0x05, 0x34, 0x35, 0x7d, 0x2b, 0xdd, 0x96, 0x98,
                0x9d, 0xd4, 0x06, 0xd5, 0x0d, 0x1d, 0xe3, 0x59, 0xe9, 0x54, 0x48, 0x33, 0xbd, 0x01,
                0xc7, 0x0e, 0xcc, 0xb6,
            ],
            3952 if name()? == b"variable_blur_vert_lph" => [
                0x58, 0x45, 0xf0, 0x5c, 0x46, 0x83, 0xa0, 0x10, 0xe5, 0x1d, 0x05, 0xdf, 0xdb, 0xc2,
                0x03, 0xdd, 0x43, 0x2c, 0x21, 0xa3, 0x8f, 0x3f, 0x43, 0xb7, 0x19, 0xf1, 0xe0, 0x0a,
                0x1f, 0x24, 0xb2, 0x3d,
            ],
            _ => return None,
        };
        Some(digest() == expected)
    }
}
