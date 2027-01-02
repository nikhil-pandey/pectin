//! Exercise the loaded render encoder. Read copies directly from the ivars
//! so this check is independent of the device's inline accessor.
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

#[path = "recording_ffi/inline.rs"]
mod inline;

use inline::InlineData;

fn check(pass: &mut host::Encoder) {
    let mut bytes = [0u8; 4096];
    for (step, length) in [512, 513, 3552, 736, 4096, 8, 513].into_iter().enumerate() {
        let data = &mut bytes[..length];
        for (i, byte) in data.iter_mut().enumerate() {
            *byte = (i * 7 + 3) as u8;
        }
        pass.set_vertex(data, 1);
        data.fill(0x37);
        pass.set_fragment(data, 1);
        data.fill(0);

        let vertex = pass.vertex(1);
        let fragment = pass.fragment(1);
        assert_eq!(vertex.length(), length);
        assert_eq!(fragment.length(), length);
        let v = vertex.active().unwrap();
        let f = fragment.active().unwrap();
        for i in 0..length {
            assert_eq!(v[i], (i * 7 + 3) as u8);
            assert_eq!(f[i], 0x37);
        }
        if step == 0 {
            assert!(!vertex.has_allocation() && !fragment.has_allocation());
        }
    }
    pass.set_fragment(&bytes[..736], 11);
    pass.set_vertex(&bytes[..3552], 7);
    pass.clear_vertex(1);
    assert!(pass.vertex(1).active().is_none());
    assert_eq!(pass.fragment(1).length(), 513);
    pass.clear_fragment(1);
    assert!(pass.fragment(1).active().is_none());
    assert_eq!(pass.vertex(7).length(), 3552);
    assert_eq!(pass.fragment(11).length(), 736);
}

#[allow(
    unsafe_code,
    reason = "Borrow the ARC fixture's Metal encoder and inspect its ivars"
)]
mod host {
    use super::InlineData;
    use core::ffi::c_void;

    type Object = *mut c_void;
    unsafe extern "C" {
        fn pectin_test_set_vertex(pass: Object, data: *const u8, len: usize, index: usize);
        fn pectin_test_set_fragment(pass: Object, data: *const u8, len: usize, index: usize);
        fn pectin_test_clear_vertex(pass: Object, index: usize);
        fn pectin_test_clear_fragment(pass: Object, index: usize);
    }

    pub(super) struct Encoder {
        pass: Object,
        vertex: *const [InlineData; 8],
        fragment: *const [InlineData; 12],
    }

    impl Encoder {
        pub(super) fn set_vertex(&mut self, bytes: &[u8], index: usize) {
            // SAFETY: Metal copies the entire slice synchronously.
            unsafe { pectin_test_set_vertex(self.pass, bytes.as_ptr(), bytes.len(), index) }
        }

        pub(super) fn set_fragment(&mut self, bytes: &[u8], index: usize) {
            // SAFETY: Metal copies the entire slice synchronously.
            unsafe { pectin_test_set_fragment(self.pass, bytes.as_ptr(), bytes.len(), index) }
        }

        pub(super) fn clear_vertex(&mut self, index: usize) {
            // SAFETY: The caller keeps the receiver alive for this nil binding.
            unsafe { pectin_test_clear_vertex(self.pass, index) }
        }

        pub(super) fn clear_fragment(&mut self, index: usize) {
            // SAFETY: The caller keeps the receiver alive for this nil binding.
            unsafe { pectin_test_clear_fragment(self.pass, index) }
        }

        pub(super) fn vertex(&self, index: usize) -> Slot<'_> {
            // SAFETY: No setter may run during the borrow of this ivar.
            Slot(unsafe { &(*self.vertex)[index] })
        }

        pub(super) fn fragment(&self, index: usize) -> Slot<'_> {
            // SAFETY: No setter may run during the borrow of this ivar.
            Slot(unsafe { &(*self.fragment)[index] })
        }
    }

    pub(super) struct Slot<'a>(&'a InlineData);

    impl Slot<'_> {
        pub(super) fn length(&self) -> usize {
            self.0.length
        }

        pub(super) fn has_allocation(&self) -> bool {
            !self.0.large.is_null()
        }

        pub(super) fn active(&self) -> Option<&[u8]> {
            let slot = self.0;
            if slot.length == 0 {
                return None;
            }
            let data = if slot.length <= slot.local.len() {
                slot.local.as_ptr().cast()
            } else {
                assert!(!slot.large.is_null() && slot.length <= slot.capacity);
                slot.large.cast_const()
            };
            // SAFETY: Only inspect copies of this fixture's initialized bytes.
            // The slot borrow ends before its next setter or the encoder teardown.
            Some(unsafe { core::slice::from_raw_parts(data, slot.length) })
        }
    }

    /// # Safety
    /// The ARC caller supplies a fresh, live encoder and the addresses of
    /// its two zeroed slot arrays. No other caller may mutate it concurrently.
    // SAFETY: Only tests/metal/inline_data.m links this entry point.
    #[unsafe(no_mangle)]
    unsafe extern "C" fn pectin_test_inline(
        pass: Object,
        vertex: *const [InlineData; 8],
        fragment: *const [InlineData; 12],
    ) {
        super::check(&mut Encoder {
            pass,
            vertex,
            fragment,
        });
        println!("PASSED complete inline vertex and fragment copies, replacement and ownership");
    }
}
