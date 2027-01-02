//! Mesa storage shared by the standalone NIR comparisons.
use super::{Builder, PhantomData};
use core::ffi::c_void;
#[cfg(not(native_unordered_test))]
use core::ffi::{CStr, c_char};
use core::ptr::NonNull;
#[cfg(not(native_unordered_test))]
use core::slice;

// The test section of air_math_abi.c owns each shader and its serialized
// bytes. The builder is the first field of that allocation.
unsafe extern "C" {
    fn glsl_type_singleton_init_or_ref();
    fn glsl_type_singleton_decref();
    #[cfg(not(any(native_unordered_test, native_unroll_test)))]
    fn pectin_test_fragment(name: *const c_char, unstructured: bool) -> *mut c_void;
    #[cfg(not(native_unordered_test))]
    fn pectin_test_serialize(
        shader: *mut c_void,
        op: *const c_char,
        length: &mut usize,
    ) -> *const u8;
    #[cfg(native_lower_test)]
    fn pectin_test_set_flags(b: Builder<'_>, preserve: bool) -> u32;
    #[cfg(any(native_lower_test, native_math_test))]
    fn pectin_test_flags(b: Builder<'_>) -> u32;
    fn pectin_test_finish(shader: *mut c_void);
}

pub(super) fn with_glsl(compare: impl FnOnce() -> i32) -> i32 {
    // SAFETY: Each executable runs one comparison on its main thread.
    unsafe { glsl_type_singleton_init_or_ref() };
    let result = compare();
    // SAFETY: The comparison returns only an exit status after all shaders drop.
    unsafe { glsl_type_singleton_decref() };
    result
}

#[cfg(any(native_lower_test, native_math_test))]
pub(super) fn flags(b: Builder<'_>) -> u32 {
    // SAFETY: The adapter reads only this live builder's FP controls.
    unsafe { pectin_test_flags(b) }
}

pub(super) struct Shader(NonNull<c_void>);

impl Shader {
    /// # Safety
    /// Take sole ownership of a fresh test_shader allocation through its first field.
    #[cfg(any(native_unordered_test, native_unroll_test))]
    pub(super) unsafe fn from_raw(raw: *mut c_void) -> Self {
        Self(NonNull::new(raw).expect("Mesa compute shader"))
    }

    #[cfg(not(any(native_unordered_test, native_unroll_test)))]
    pub(super) fn fragment(name: &'static CStr, unstructured: bool) -> Self {
        // SAFETY: The comparison holds the GLSL singleton and the static name
        // is terminated. Only this owner releases the resulting allocation.
        let raw = unsafe { pectin_test_fragment(name.as_ptr(), unstructured) };
        Self(NonNull::new(raw).expect("Mesa fragment shader"))
    }

    #[cfg(native_lower_test)]
    pub(super) fn set_flags(&mut self, preserve: bool) -> u32 {
        // SAFETY: This live builder is the first field of a test_shader.
        unsafe { pectin_test_set_flags(self.builder(), preserve) }
    }

    pub(super) fn builder(&mut self) -> Builder<'_> {
        Builder(self.0.as_ptr(), PhantomData)
    }

    #[cfg(not(native_unordered_test))]
    pub(super) fn serialize(&mut self, label: Option<&'static CStr>) -> Option<&[u8]> {
        let mut len = 0;
        let op = label.map_or(core::ptr::null(), CStr::as_ptr);
        // SAFETY: The shader is exclusive and len writable. A null label
        // omits validation when the reference was checked before its passes.
        let bytes = unsafe { pectin_test_serialize(self.0.as_ptr(), op, &mut len) };
        if bytes.is_null() || len == 0 || len > isize::MAX as usize {
            return None;
        }
        // SAFETY: Mesa filled len bytes. The exclusive borrow of self
        // prevents serialization or destruction while the slice is borrowed.
        Some(unsafe { slice::from_raw_parts(bytes, len) })
    }
}

impl Drop for Shader {
    fn drop(&mut self) {
        // SAFETY: This is the only owner. All builder and blob borrows ended.
        unsafe { pectin_test_finish(self.0.as_ptr()) };
    }
}
