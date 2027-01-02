//! Mesa exposes the NIR builders as C inline functions. Use opaque, scoped
//! handles for the definitions belonging to this builder.
#![allow(
    unsafe_code,
    reason = "Mesa generated NIR builders, air_bc.h and air_math.h"
)]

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

// SAFETY: The wrappers in air_nir_abi.c and air_math_abi.c borrow b and its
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

builders! {
    "pectin_nir_bc_";
    imm_false() -> Pred;
    imm_float(value: f32) -> Def;
    imm_vec3(x: f32, y: f32, z: f32) -> Def;
    b2f32(x: Pred<'a>) -> Def;
    u2f32(x: Def<'a>) -> Def;
    i2f32(x: Def<'a>) -> Def;
    inot(x: Pred<'a>) -> Pred;
    fmul_imm(x: Def<'a>, value: f64) -> Def if x.float_width();
    iadd_imm(x: Def<'a>, value: i64) -> Def;
    imul_imm(x: Def<'a>, value: i64) -> Def;
    isub_imm(value: u64, x: Def<'a>) -> Def;
    iand_imm(x: Def<'a>, value: u64) -> Def;
    ieq_imm(x: Def<'a>, value: u64) -> Pred;
    uge_imm(x: Def<'a>, value: u64) -> Pred;
    ult_imm(x: Def<'a>, value: u64) -> Pred;
    ishl_imm(x: Def<'a>, bits: u32) -> Def;
    ushr_imm(x: Def<'a>, bits: u32) -> Def;
    channel(x: Def<'a>, index: u32) -> Def;
    replicate3(x: Def<'a>) -> Def;
    ubitfield_extract_imm(x: Def<'a>, offset: u32, width: u32) -> Def;
    ibitfield_extract_imm(x: Def<'a>, offset: u32, width: u32) -> Def;
    insert_alpha(x: Def<'a>, element: Def<'a>) -> Def;
    iand(x: Pred<'a>, y: Pred<'a>) -> Pred;
    ior(x: Def<'a>, y: Def<'a>) -> Def;
    ishl(x: Def<'a>, y: Def<'a>) -> Def;
    ushr(x: Def<'a>, y: Def<'a>) -> Def;
    uge(x: Def<'a>, y: Def<'a>) -> Pred;
    ilt(x: Def<'a>, y: Def<'a>) -> Pred;
    fmul(x: Def<'a>, y: Def<'a>) -> Def;
    fmax(x: Def<'a>, y: Def<'a>) -> Def;
    flrp(x: Def<'a>, y: Def<'a>, t: Def<'a>) -> Def;
    bcsel(cond: Pred<'a>, x: Def<'a>, y: Def<'a>) -> Def;
    vec3(x: Def<'a>, y: Def<'a>, z: Def<'a>) -> Def;
    vec4(x: Def<'a>, y: Def<'a>, z: Def<'a>, w: Def<'a>) -> Def;
}

// The BC expression recorder uses only 32-bit numbers.
#[cfg(test)]
impl Def<'_> {
    fn float_width(self) -> bool {
        true
    }
}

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
#[cfg(all(not(test), feature = "comparison"))]
mod call;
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
mod imageblock;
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
mod pointer;
#[cfg(not(test))]
pub(crate) mod simd;
#[cfg(not(test))]
pub(crate) mod texture;
#[cfg(not(test))]
pub(crate) mod values;
#[cfg(not(test))]
pub(crate) use math::{Local, LocalType, MAX_COMPONENTS};

/// # Safety
/// Supply an exclusive builder and live 32-bit NIR definitions in its shader.
/// As specified in air_bc.h, BC1/4 require two words and BC2/3/5 four.
/// Both coordinate arguments must be scalar texel indices in 0..4.
// SAFETY: Sole implementation of the mf_bc_texel declaration in air_bc.h.
#[cfg(feature = "compiler-test")]
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_bc_texel(
    b: *mut c_void,
    kind: u32,
    signed: bool,
    block: *mut c_void,
    x: *mut c_void,
    y: *mut c_void,
) -> *mut c_void {
    crate::bc::texel(
        Builder(b, PhantomData),
        kind,
        signed,
        Def(block, PhantomData),
        Def(x, PhantomData),
        Def(y, PhantomData),
    )
    .0
}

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
