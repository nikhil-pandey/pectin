//! Exercise the pass adapter with initialized wrapper, parameter and counter storage.
use super::{
    Texture, Textures, binding_plan, compute_params, read_visibility, render_param_bytes,
    render_params,
};
use crate::pass::counter;
use crate::resources::{Binding, retirement::InputWait};
use core::mem::{MaybeUninit, offset_of};

// The complete 72-byte mf_bo record is compared after every merge. The
// fixture owns even those bytes the production wrapper leaves opaque.
#[repr(C, align(8))]
#[derive(Clone, Copy, Default, Debug, PartialEq)]
pub(crate) struct Wrapper {
    pub handle: u32,
    pub offset: u32,
    pub size: u32,
    pub mapping: [u8; 12],
    pub no_sync: bool,
    pub no_post_sync: bool,
    pub client: u8,
    pub shared_read: bool,
    pub binning: bool,
    pub padding: [u8; 3],
    pub upload_bytes: u32,
    pub name: [u8; 32],
    pub surface_id: u32,
}

const _: () = {
    assert!(size_of::<Wrapper>() == 72 && align_of::<Wrapper>() == 8);
    assert!(offset_of!(Wrapper, handle) == 0 && offset_of!(Wrapper, offset) == 4);
    assert!(offset_of!(Wrapper, size) == 8 && offset_of!(Wrapper, no_sync) == 24);
    assert!(offset_of!(Wrapper, no_post_sync) == 25 && offset_of!(Wrapper, shared_read) == 27);
    assert!(offset_of!(Wrapper, upload_bytes) == 32 && offset_of!(Wrapper, name) == 36);
    assert!(offset_of!(Wrapper, binning) == 28 && offset_of!(Wrapper, surface_id) == 68);
};

impl Wrapper {
    pub(crate) fn bindings(wrappers: &[Self]) -> &[Binding] {
        // SAFETY: The asserted wrapper layout matches Binding, including
        // every boolean. All opaque bytes are initialized.
        unsafe { core::slice::from_raw_parts(wrappers.as_ptr().cast(), wrappers.len()) }
    }

    pub(crate) fn merge(
        wrappers: &mut [Self],
        access: crate::resources::Access,
        size: u32,
        no_sync: bool,
        no_post: bool,
    ) -> Option<u32> {
        // SAFETY: The same layout holds for this exclusive borrow. merge
        // writes only the initialized size and synchronization fields.
        let bindings = unsafe {
            core::slice::from_raw_parts_mut(wrappers.as_mut_ptr().cast::<Binding>(), wrappers.len())
        };
        access.merge(bindings, size, no_sync, no_post)
    }
}

pub(crate) fn input_waits(wrappers: &[Wrapper; 5]) -> Vec<InputWait> {
    let mut plan = [const { MaybeUninit::uninit() }; 5];
    // SAFETY: The initialized five-wrapper input and disjoint five-slot
    // output stay live for the synchronous projection.
    let count = unsafe {
        binding_plan(
            Wrapper::bindings(wrappers).as_ptr(),
            5,
            plan.as_mut_ptr(),
            Binding::input_wait,
        )
    };
    plan.into_iter()
        .take(count as usize)
        .map(|slot| {
            // SAFETY: binding_plan initialized the returned prefix.
            unsafe { slot.assume_init() }
        })
        .collect()
}

pub(crate) fn parameters(
    inputs: &[Texture; 32],
    grid: [u32; 3],
    trial: u32,
    mask: u32,
    base: i32,
    bytes: u32,
) -> ([u32; 1128], [u32; 2240]) {
    let vs: Textures = core::array::from_fn(|i| MaybeUninit::new(inputs[i]));
    let fs: Textures = core::array::from_fn(|i| MaybeUninit::new(inputs[i + 16]));
    let pitch = |t: *const Texture| {
        // SAFETY: The closure receives only slots of the two initialized arrays.
        let texture = unsafe { &*t };
        if texture.pixel_format == 253 {
            0x80000000 | texture.height
        } else {
            texture.pitch
        }
    };
    let mut compute = [0; 1128];
    let mut render = [0; 2240];
    assert_eq!(render_param_bytes(mask), bytes);
    assert!(bytes as usize <= size_of_val(&render));
    // SAFETY: Both zeroed outputs cover every selected word. The adapter
    // borrows only initialized bindings and retains no pointers.
    unsafe {
        compute_params(&mut compute, &grid, trial, 17, mask, &vs, pitch);
        render_params(render.as_mut_ptr(), base, mask, &vs, &fs, pitch);
    }
    (compute, render)
}

pub(crate) fn counters() {
    for i in 0..32768 {
        let offset = i * 8;
        let local = i % 1024;
        let c = counter(offset, offset as usize + 8).unwrap();
        assert_eq!(
            (c.buffer, c.offset),
            (i / 1024, local / 16 * 1024 + local % 16 * 4)
        );
        assert!(counter(offset, offset as usize + 7).is_none());
        assert!(counter(offset + 1, usize::MAX).is_none());
    }
    assert!(counter(32768 * 8, usize::MAX).is_none());
    assert!(counter(u32::MAX - 7, usize::MAX).is_none());
    let mut gpu = [0u8; 65536];
    let modes = core::array::from_fn(|i| (i % 3) as u8);
    for add in [false, true] {
        let mut results = [0xff; 8194];
        let mut expected = results;
        for (i, mode) in modes.into_iter().enumerate() {
            let count = if i % 5 != 0 { i as u32 * 7 } else { 0 };
            let at = i / 16 * 1024 + i % 16 * 4;
            gpu[at..at + 4].copy_from_slice(&count.to_ne_bytes());
            if mode == 0 {
                continue;
            }
            let mut value = if add { u64::MAX } else { 0 };
            if mode == 1 {
                value |= u64::from(count != 0);
            } else {
                value = value.wrapping_add(count.into());
            }
            expected[1 + 8 * i..9 + 8 * i].copy_from_slice(&value.to_ne_bytes());
        }
        // SAFETY: The middle 8192 bytes are initialized and writable, with
        // a sentinel byte on each side of the deliberately unaligned results.
        unsafe { read_visibility(&modes, &gpu, results[1..].as_mut_ptr(), add) };
        assert_eq!(results, expected);
    }
}

pub(crate) fn vertices(
    count: u32,
    indices: &[u8; 16],
    layouts: [super::VertexLayout; 31],
    uploads: bool,
    fail: bool,
) -> (super::VertexSlots, Vec<(u8, u32)>) {
    use super::Buffer;
    let buffers = core::array::from_fn(|index| {
        let mut source = Buffer::default();
        if uploads {
            if index == 0 {
                source.handle = 42;
                source.bytes_len = 99;
            }
            if index == 1 {
                source.handle = 43;
                source.bytes = indices.as_ptr().cast();
                source.bytes_len = 16;
            }
        } else {
            source.handle = 1;
            source.bytes = indices.as_ptr().cast();
            source.bytes_len = (index & 1) as u32;
            source.attr_stride = 512 + index as u32;
        }
        MaybeUninit::new(source)
    });
    let mut calls = Vec::new();
    // SAFETY: Layouts and all selected buffer fields are initialized. The
    // trace borrows no upload storage and the index array remains live.
    let slots = unsafe {
        super::bind_vertices(
            count,
            indices,
            &layouts.map(MaybeUninit::new),
            &buffers,
            |buffer, slot, stride, bytes| {
                assert_eq!(slot as usize, calls.len());
                assert!(slot < 5);
                assert_eq!(bytes != 0, buffer & 1 != 0);
                calls.push((buffer, stride));
                bytes == 0 || !fail
            },
        )
    };
    (slots, calls)
}
