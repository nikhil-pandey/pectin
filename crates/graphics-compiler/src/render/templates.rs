//! Metal pipelines keep two serialized Mesa shaders. Publish both stages
//! together and release both scratch copies on any failed restoration.
#![forbid(unsafe_code)]

#[repr(C)]
#[derive(Clone, Copy)]
pub(crate) struct Header {
    vertex: u32,
    fragment: u32,
    varyings: u32,
    reserved: u32,
}

#[repr(u8)]
pub(crate) enum Step {
    Copy = 0,
    Clone = 1,
    Reset = 2,
    Release = 3,
    PackVertex = 4,
    PackFragment = 5,
    Store = 6,
}

impl Header {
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
