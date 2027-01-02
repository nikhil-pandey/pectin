//! Mesa exposes the NIR builders as C inline functions. Use opaque, scoped
//! handles for the definitions belonging to this builder.
#![allow(unsafe_code, reason = "Mesa generated NIR builders")]

use core::ffi::c_void;
use core::marker::PhantomData;

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Def<'a>(*mut c_void, PhantomData<fn(&'a ()) -> &'a ()>);

// Mesa uses one-bit predicates. Passing one to a numeric immediate builder
// reaches an unreachable path in nir_const_value_for_float.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Pred<'a>(*mut c_void, PhantomData<fn(&'a ()) -> &'a ()>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Builder<'a>(*mut c_void, PhantomData<fn(&'a ()) -> &'a ()>);

// SAFETY: The wrappers in air_math_abi.c borrow the builder and its
// definitions synchronously. Results remain owned by the same shader.
macro_rules! builders {
    ($prefix:literal; $($name:ident($($arg:ident: $ty:ty),*) -> $out:ident $(if $check:expr)?;)*) => {
        impl<'a> Builder<'a> {
            $(
                pub(crate) fn $name(self, $($arg: $ty),*) -> $out<'a> {
                    unsafe extern "C" {
                        #[link_name = concat!($prefix, stringify!($name))]
                        fn emit<'a>(b: *mut c_void, $($arg: $ty),*) -> $out<'a>;
                    }
                    $(assert!($check);)?
                    // SAFETY: Only this module can construct handles. All
                    // definitions in this call borrow the same shader.
                    let result = unsafe { emit(self.0, $($arg),*) };
                    assert!(!result.0.is_null());
                    result
                }
            )*
        }
    };
}

#[macro_use]
mod primitives;
#[cfg(not(test))]
mod air2nir;
#[cfg(not(test))]
pub(crate) mod atomic;
#[cfg(any(
    native_bc_test,
    native_lower_test,
    native_math_test,
    native_module_test,
    native_reflection_test,
    native_unordered_test,
    native_unroll_test,
))]
pub(crate) fn with_glsl(compare: impl FnOnce() -> i32) -> i32 {
    unsafe extern "C" {
        fn glsl_type_singleton_init_or_ref();
        fn glsl_type_singleton_decref();
    }
    // SAFETY: Each executable runs one comparison on its main thread.
    unsafe { glsl_type_singleton_init_or_ref() };
    let result = compare();
    // SAFETY: The comparison returns only an exit status after all shaders drop.
    unsafe { glsl_type_singleton_decref() };
    result
}

#[cfg(native_bc_test)]
mod bc_workload;
#[cfg(not(test))]
pub(crate) mod builder;
#[cfg(not(test))]
pub(crate) mod calls;
#[cfg(any(
    native_lower_test,
    native_math_test,
    native_bc_test,
    native_reflection_test,
    native_unordered_test,
    native_unroll_test
))]
mod fixture;
#[cfg(not(test))]
pub(crate) mod imageblock;
#[cfg(not(test))]
mod instruction;
#[cfg(not(test))]
pub(crate) mod interface;
#[cfg(native_reflection_test)]
pub(crate) mod reflection;
#[cfg(not(test))]
pub(crate) use instruction::vector_width;
#[cfg(native_lower_test)]
mod lower_workload;
#[cfg(not(test))]
mod math;
#[cfg(not(test))]
mod memory;
#[cfg(not(test))]
pub(crate) mod memory_call;
#[cfg(native_module_test)]
mod module_workload;
#[cfg(not(test))]
pub(crate) use memory::PrivateArray;
#[cfg(not(test))]
pub(crate) mod offset;
#[cfg(not(test))]
mod opencl;
#[cfg(not(test))]
pub(crate) mod passes;
#[cfg(not(test))]
pub(crate) mod simd;
#[cfg(not(test))]
pub(crate) mod texture;
#[cfg(not(test))]
pub(crate) mod values;
#[cfg(not(test))]
pub(crate) use math::{Local, LocalType, MAX_COMPONENTS};

/// # Safety
/// Borrow one exclusive NIR builder and three live 32-bit definitions from
/// its shader. Coordinates must be texel indices within a single 4x4 block.
#[cfg(not(test))]
pub unsafe fn block_texel(
    builder: *mut c_void,
    kind: u32,
    signed: bool,
    block: *mut c_void,
    x: *mut c_void,
    y: *mut c_void,
) -> *mut c_void {
    let [block, x, y] = [block, x, y].map(|value| Def(value, PhantomData));
    assert!((1..=5).contains(&kind));
    assert_eq!(
        block.components(),
        if matches!(kind, 1 | 4) { 2 } else { 4 }
    );
    assert_eq!(x.components(), 1);
    assert_eq!(y.components(), 1);
    crate::bc::texel(Builder(builder, PhantomData), kind, signed, block, x, y).0
}
