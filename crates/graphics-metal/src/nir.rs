//! Borrow a single Mesa builder and its ralloc tree for each recipe.
#![allow(
    unsafe_code,
    reason = "native/nir.c exposes Mesa's generated inline builders"
)]

use core::cell::Cell;
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;

mod compiler;
pub(crate) use compiler::{Compiler, Program};

type Ptr = *mut c_void;
type Scope<'a> = PhantomData<fn(&'a ()) -> &'a ()>;

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Def<'a>(Ptr, Scope<'a>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Predicate<'a>(Ptr, Scope<'a>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Variable<'a>(Ptr, Scope<'a>);

#[repr(u32)]
#[derive(Clone, Copy, PartialEq)]
pub(crate) enum Stage {
    Vertex = 0,
    Fragment = 1,
    Compute = 2,
}

#[repr(u32)]
pub(crate) enum Output {
    Position,
    Varying0,
    Varying1,
    Varying2,
    Pixel,
}

// The Mesa compiler consumes the builder once, freeing its owning shader.
pub(crate) struct Shader {
    stage: Stage,
    builder: Ptr,
}

#[derive(Clone, Copy)]
pub(crate) struct Builder<'a> {
    raw: Ptr,
    reads: &'a Cell<u32>,
    writes: &'a Cell<u32>,
    scope: Scope<'a>,
}

// SAFETY: All signatures match native/nir.c. No callback retains Rust data.
// Only names with static storage are exposed to Mesa.
unsafe extern "C" {
    fn pectin_fixed_begin(
        stage: Stage,
        name: *const c_char,
        ubos: u32,
        ssbos: u32,
        width: u32,
    ) -> Ptr;
    fn pectin_fixed_input(b: Ptr, name: *const c_char, slot: u32, width: u32, index: u32) -> Ptr;
    fn pectin_fixed_output(b: Ptr, name: *const c_char, slot: Output, index: u32) -> Ptr;
    fn pectin_fixed_store(b: Ptr, var: Variable<'_>, value: Def<'_>);
    fn pectin_fixed_write(b: Ptr, value: Def<'_>, offset: Def<'_>);
    fn pectin_fixed_push_if(b: Ptr, predicate: Predicate<'_>);
    fn pectin_fixed_pop_if(b: Ptr);
}

impl Shader {
    pub(crate) fn build(
        stage: Stage,
        name: &'static CStr,
        ubos: u32,
        ssbos: u32,
        width: u32,
        emit: impl for<'a> FnOnce(Builder<'a>),
    ) -> Self {
        // SAFETY: Mesa's process-wide type singleton is live during compilation.
        // The C adapter ties the builder lifetime to its newly allocated shader.
        let builder = unsafe { pectin_fixed_begin(stage, name.as_ptr(), ubos, ssbos, width) };
        assert!(!builder.is_null());
        emit(Builder {
            raw: builder,
            reads: &Cell::new(0),
            writes: &Cell::new(0),
            scope: PhantomData,
        });
        Self { stage, builder }
    }
}

impl<'a> Builder<'a> {
    // Driver locations are dense even when the linked pipeline skips a varying.
    pub(crate) fn input(self, name: &'static CStr, slot: u32, width: u32) -> Variable<'a> {
        let index = self.reads.get();
        self.reads.set(index + 1);
        // SAFETY: The adapter checks the width and slot and allocates in this shader.
        let raw = unsafe { pectin_fixed_input(self.raw, name.as_ptr(), slot, width, index) };
        Variable(raw, PhantomData)
    }

    pub(crate) fn output(self, name: &'static CStr, slot: Output) -> Variable<'a> {
        let index = self.writes.get();
        self.writes.set(index + 1);
        // SAFETY: The adapter maps this output to a vec4 variable in this shader.
        let raw = unsafe { pectin_fixed_output(self.raw, name.as_ptr(), slot, index) };
        Variable(raw, PhantomData)
    }

    pub(crate) fn store(self, variable: Variable<'a>, value: Def<'a>) {
        // SAFETY: Same shader. The adapter checks output mode and vec4 width.
        unsafe { pectin_fixed_store(self.raw, variable, value) };
    }

    pub(crate) fn write_if(self, test: Predicate<'a>, value: impl FnOnce() -> (Def<'a>, Def<'a>)) {
        // SAFETY: The predicate belongs to this builder. Only this method opens
        // control flow, so the store and pop always address the same innermost if.
        unsafe { pectin_fixed_push_if(self.raw, test) };
        let (word, offset) = value();
        // SAFETY: The value and byte offset are definitions in this shader.
        unsafe {
            pectin_fixed_write(self.raw, word, offset);
            pectin_fixed_pop_if(self.raw);
        }
    }
}

macro_rules! builders {
    ($($op:ident($($arg:ident: $ty:ty),*) -> $result:ident;)*) => {
        // SAFETY: Signatures match the named inline wrappers in native/nir.c.
        unsafe extern "C" {
            $(
                #[link_name = concat!("pectin_fixed_", stringify!($op))]
                fn $op<'a>(b: Ptr, $($arg: $ty),*) -> Ptr;
            )*
        }

        impl<'a> Builder<'a> {
            $(
                pub(crate) fn $op(self, $($arg: $ty),*) -> $result<'a> {
                    // SAFETY: All handle operands are invariant in this shader's scope.
                    // The native adapter validates swizzles and constant buffer widths.
                    let raw = unsafe { $op(self.raw, $($arg),*) };
                    assert!(!raw.is_null());
                    $result(raw, PhantomData)
                }
            )*
        }
    };
}

builders! {
    load(variable: Variable<'a>) -> Def;
    constant(offset: u32, size: u32) -> Def;
    buffer(index: u32, address: Def<'a>) -> Def;
    gid() -> Def;
    sample(uv: Def<'a>) -> Def;
    channel(value: Def<'a>, index: u32) -> Def;
    vec3(x: Def<'a>, y: Def<'a>, z: Def<'a>) -> Def;
    vec4(x: Def<'a>, y: Def<'a>, z: Def<'a>, w: Def<'a>) -> Def;
    zero() -> Def;
    float(value: f32) -> Def;
    int(value: i32) -> Def;
    f2i32(x: Def<'a>) -> Def;
    ffloor(x: Def<'a>) -> Def;
    frsq(x: Def<'a>) -> Def;
    fsat(x: Def<'a>) -> Def;
    u2f32(x: Def<'a>) -> Def;
    unpack_half_2x16(x: Def<'a>) -> Def;
    fadd(x: Def<'a>, y: Def<'a>) -> Def;
    fdot3(x: Def<'a>, y: Def<'a>) -> Def;
    feq(x: Def<'a>, y: Def<'a>) -> Predicate;
    flt(x: Def<'a>, y: Def<'a>) -> Predicate;
    fmax(x: Def<'a>, y: Def<'a>) -> Def;
    fmin(x: Def<'a>, y: Def<'a>) -> Def;
    fmul(x: Def<'a>, y: Def<'a>) -> Def;
    fmul_imm(x: Def<'a>, y: f32) -> Def;
    fpow(x: Def<'a>, y: Def<'a>) -> Def;
    fsub(x: Def<'a>, y: Def<'a>) -> Def;
    iadd(x: Def<'a>, y: Def<'a>) -> Def;
    iadd_imm(x: Def<'a>, y: i32) -> Def;
    iand_imm(x: Def<'a>, y: u32) -> Def;
    imax(x: Def<'a>, y: Def<'a>) -> Def;
    imin(x: Def<'a>, y: Def<'a>) -> Def;
    imul(x: Def<'a>, y: Def<'a>) -> Def;
    ine_imm(x: Def<'a>, y: u32) -> Predicate;
    ishl_imm(x: Def<'a>, bits: u32) -> Def;
    ult(x: Def<'a>, y: Def<'a>) -> Predicate;
    ushr(x: Def<'a>, shift: Def<'a>) -> Def;
    ushr_imm(x: Def<'a>, bits: u32) -> Def;
    bcsel(test: Predicate<'a>, yes: Def<'a>, no: Def<'a>) -> Def;
    flrp(x: Def<'a>, y: Def<'a>, t: Def<'a>) -> Def;
}
