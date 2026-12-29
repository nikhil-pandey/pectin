//! Synchronous Mesa operations supplied by graphics/compiler/mfcs_imageblock.h.

use super::{Builder, Def, Ptr};
use crate::coarsen::hoist;
use crate::coarsen_ffi::hoist::Step;
use core::mem::offset_of;

#[repr(C)]
struct Ops<'a> {
    formats: &'a [[[u32; 4]; 2]; 2],
    step: unsafe extern "C" fn(Def<'a>, u32) -> Step<Def<'a>>,
    invocation: unsafe extern "C" fn(Ptr) -> Option<Def<'a>>,
    udiv: unsafe extern "C" fn(Ptr, Def<'a>, Def<'a>) -> Option<Def<'a>>,
    load: unsafe extern "C" fn(Ptr, Def<'a>, u32, u32, u32, bool) -> Option<Def<'a>>,
    pad: unsafe extern "C" fn(Ptr, Def<'a>) -> Option<Def<'a>>,
    begin_loop: unsafe extern "C" fn(Ptr, Def<'a>, Def<'a>, *mut Ptr) -> Option<Def<'a>>,
    end_loop: unsafe extern "C" fn(Ptr, Ptr, Def<'a>),
}

#[repr(C)]
pub(crate) struct Flush<'a> {
    pub(crate) builder: Builder<'a>,
    ops: &'a Ops<'a>,
    pub(crate) dst_size: Def<'a>,
    pub(crate) member: Def<'a>,
    pub(crate) origin: Def<'a>,
    pub(crate) lod: Def<'a>,
    pub(crate) format: u32,
    pub(crate) physical: u32,
    pub(crate) width: u32,
    pub(crate) base: u32,
    pub(crate) pixel_bytes: u32,
    pub(crate) coherent: bool,
}

const _: () = {
    assert!(size_of::<Ops>() == 64 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, formats) == 0);
    assert!(offset_of!(Ops, step) == 8);
    assert!(offset_of!(Ops, invocation) == 16);
    assert!(offset_of!(Ops, udiv) == 24);
    assert!(offset_of!(Ops, load) == 32);
    assert!(offset_of!(Ops, pad) == 40);
    assert!(offset_of!(Ops, begin_loop) == 48);
    assert!(offset_of!(Ops, end_loop) == 56);
    assert!(size_of::<Flush>() == 128 && align_of::<Flush>() == 8);
    assert!(offset_of!(Flush, builder) == 0);
    assert!(offset_of!(Flush, ops) == 64);
    assert!(offset_of!(Flush, dst_size) == 72);
    assert!(offset_of!(Flush, member) == 80);
    assert!(offset_of!(Flush, origin) == 88);
    assert!(offset_of!(Flush, lod) == 96);
    assert!(offset_of!(Flush, format) == 104);
    assert!(offset_of!(Flush, physical) == 108);
    assert!(offset_of!(Flush, width) == 112);
    assert!(offset_of!(Flush, base) == 116);
    assert!(offset_of!(Flush, pixel_bytes) == 120);
    assert!(offset_of!(Flush, coherent) == 124);
};

impl<'a> Flush<'a> {
    pub(crate) fn formats(&self) -> &[[[u32; 4]; 2]; 2] {
        self.ops.formats
    }

    pub(crate) fn constant(&self, value: Def<'a>, channel: u32) -> Option<u32> {
        hoist::constant(value, channel, 0, |def, channel| {
            // SAFETY: ib_step checks the channel of each live producer.
            // Mixed-width inputs stay inside this read-only walk.
            unsafe { (self.ops.step)(def, channel) }
        })
    }

    pub(crate) fn invocation(&self) -> Def<'a> {
        // SAFETY: This builder is exclusively borrowed from the compute shader.
        unsafe { (self.ops.invocation)(self.builder.nir) }
            .expect("Mesa returned null for the local invocation index")
    }

    pub(crate) fn udiv(&self, x: Def<'a>, y: Def<'a>) -> Def<'a> {
        // SAFETY: Both definitions are 32-bit operands in this shader.
        unsafe { (self.ops.udiv)(self.builder.nir, x, y) }.expect("Mesa returned null for udiv")
    }

    pub(crate) fn shared(
        &self,
        offset: Def<'a>,
        count: u32,
        bits: u32,
        align: u32,
        float: bool,
        pad: bool,
    ) -> Def<'a> {
        assert!((1..=4).contains(&count));
        assert!(matches!(bits, 16 | 32) && matches!(align, 4 | 8));
        // SAFETY: The shader owns the offset and receives a valid load shape.
        // ib_load widens 16-bit elements before returning.
        let v = unsafe { (self.ops.load)(self.builder.nir, offset, count, bits, align, float) }
            .expect("Mesa returned null for the imageblock load");
        if !pad {
            return v;
        }
        // SAFETY: The definition has the checked count of 1..=4 components.
        unsafe { (self.ops.pad)(self.builder.nir, v) }.expect("Mesa returned null for pad_vec4")
    }

    pub(crate) fn pixel_loop(
        &self,
        start: Def<'a>,
        total: Def<'a>,
        step: u32,
        body: impl FnOnce(Def<'a>),
    ) {
        let b = self.builder;
        let mut counter = core::ptr::null_mut();
        // SAFETY: Both operands belong to this builder. ib_begin_loop writes
        // a shader-owned variable to the stack slot and retains no pointer to it.
        let i = unsafe { (self.ops.begin_loop)(b.nir, start, total, &mut counter) }
            .expect("Mesa could not begin the imageblock loop");
        assert!(!counter.is_null());
        body(i);
        let next = b.iadd_imm(i, step as i32 as u64);
        // SAFETY: Only this scope can use the counter or end this loop. All
        // nested branches and loops have closed on return from the callback.
        unsafe { (self.ops.end_loop)(b.nir, counter, next) }
    }
}

#[cfg(feature = "comparison")]
/// # Safety
/// The caller must provide the immutable request and callback tables from
/// mfcs_imageblock.h, borrowing the live shader exclusively as described by
/// pectin_sample_lower. The four 32-bit sources must belong to the shader
/// and have the component counts emitted by pectin_nir_slice_store. All
/// callbacks run synchronously and must not unwind or retain stack pointers.
// SAFETY: Sole export for pectin_imageblock_flush in mfcs_imageblock.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_imageblock_flush(flush: &Flush<'_>) -> bool {
    flush.lower()
}
