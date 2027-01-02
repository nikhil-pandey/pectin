//! Typed Mesa 26.3.2 builders for the compositor. The original shader
//! controls lived in graphics/compositor/color_nir.h at a7a38fee.
#![allow(
    unsafe_code,
    reason = "Mesa shader ownership, bitfields and inline builders"
)]

use crate::params::shader::{OFFSETS, Offsets};
use crate::v3d::ShaderBuilder;
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use primitives::require;

mod primitives;
mod texture;

type Ptr = *mut c_void;
type Shader<'a> = PhantomData<fn(&'a ()) -> &'a ()>;

// Keep each definition bound to its shader. In particular, NIR's one-bit
// predicates must never reach a floating-point immediate builder.
#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Def<'a>(Ptr, Shader<'a>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Pred<'a>(Ptr, Shader<'a>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Half<'a>(Ptr, Shader<'a>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Variable<'a>(Ptr, Shader<'a>);

pub(crate) enum VariableKind {
    Varying,
    Color,
    Uint,
    Index,
    Sum,
    Attribute2,
    Attribute4,
    Position,
    VertexVarying,
}

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Builder<'a> {
    nir: Ptr,
    shader: Shader<'a>,
}

// SAFETY: The builder and variable identifiers are checked in compositor_abi.c.
// Use only the addresses of the opaque GLSL type singletons.
unsafe extern "C" {
    static glsl_type_builtin_vec4: u8;
    static glsl_type_builtin_uint: u8;
    static glsl_type_builtin_int: u8;
    fn glsl_vec_type(width: u32) -> *const c_void;
    fn nir_local_variable_create(
        implementation: Ptr,
        ty: *const c_void,
        name: *const c_char,
    ) -> Ptr;
    fn pectin_color_location(variable: Ptr, location: u32, smooth: bool);
    fn pectin_color_storage(variable: Ptr, mode: &mut u32) -> u32;
    safe static pectin_color_store: unsafe extern "C" fn(Ptr, Ptr, Ptr, u32);
    safe static pectin_color_demote_if: unsafe extern "C" fn(Ptr, Ptr) -> Ptr;
    safe static pectin_color_break_if: unsafe extern "C" fn(Ptr, Ptr);
    fn nir_push_if(b: Ptr, condition: Ptr) -> Ptr;
    fn nir_push_else(b: Ptr, branch: Ptr) -> Ptr;
    fn nir_pop_if(b: Ptr, branch: Ptr);
    fn nir_if_phi(b: Ptr, left: Ptr, right: Ptr) -> Ptr;
    fn nir_push_loop(b: Ptr) -> Ptr;
    fn nir_pop_loop(b: Ptr, node: Ptr);
}

impl<'a> Builder<'a> {
    /// # Safety
    /// Hold a GLSL singleton reference. Keep the returned shader alive
    /// through emission and transfer its root once, after the builder borrow.
    pub(crate) unsafe fn stage(device: Ptr, fragment: bool) -> ShaderBuilder {
        let (stage, name) = if fragment {
            (4, c"mfws_fs")
        } else {
            (0, c"mfws_vs")
        };
        // SAFETY: These are the checked Mesa stage IDs and permanent names.
        unsafe { ShaderBuilder::for_stage(device, stage, name) }
    }

    pub(crate) fn new(storage: &'a mut ShaderBuilder) -> Self {
        Self {
            nir: core::ptr::from_mut(storage).cast(),
            shader: PhantomData,
        }
    }

    fn shader(self) -> Ptr {
        // SAFETY: The builder borrow keeps its storage live and stationary.
        unsafe { (*self.nir.cast::<ShaderBuilder>()).shader() }
    }

    pub(crate) fn demote_if(self, predicate: Pred<'a>) {
        predicate.scalar();
        // SAFETY: Mesa requires a scalar one-bit predicate.
        unsafe { pectin_color_demote_if(self.nir, predicate.0) };
    }

    pub(crate) fn variable(
        self,
        kind: VariableKind,
        slot: u32,
        name: &'static CStr,
    ) -> Variable<'a> {
        use VariableKind::*;
        let vec4 = (&raw const glsl_type_builtin_vec4).cast();
        let uint = (&raw const glsl_type_builtin_uint).cast();
        let int = (&raw const glsl_type_builtin_int).cast();
        let attribute = matches!(kind, Attribute2 | Attribute4);
        require(slot < if attribute { 3 } else { 2 });
        let (input, ty, location) = match kind {
            Attribute2 => {
                // SAFETY: The shader's type reference covers the vec2 singleton.
                (true, unsafe { glsl_vec_type(2) }, 15 + slot)
            }
            Attribute4 => (true, vec4, 15 + slot),
            Position => (false, vec4, 0),
            VertexVarying => (false, vec4, 32 + slot),
            Varying => (true, vec4, 32 + slot),
            Color => (false, vec4, 4 + slot),
            Uint => (false, uint, 4 + slot),
            Index | Sum => {
                let ty = if matches!(kind, Index) { int } else { vec4 };
                // SAFETY: The implementation belongs to this live builder. Mesa
                // copies the terminated name and owns the local until teardown.
                let ptr = unsafe {
                    let implementation = (*self.nir.cast::<ShaderBuilder>()).implementation();
                    nir_local_variable_create(implementation, ty, name.as_ptr())
                };
                assert!(!ptr.is_null());
                return Variable(ptr, PhantomData);
            }
        };
        // SAFETY: The storage borrow and type reference cover allocation.
        // The name is permanent and the slot and role were checked above.
        let ptr = unsafe { (*self.nir.cast::<ShaderBuilder>()).varying(input, ty, name.as_ptr()) };
        assert!(!ptr.is_null());
        // SAFETY: Only this builder can access the newly allocated variable.
        unsafe { pectin_color_location(ptr, location, matches!(kind, Varying)) };
        Variable(ptr, PhantomData)
    }

    pub(crate) fn store(self, var: Variable<'a>, value: Def<'a>) {
        let mut mode = 0;
        // SAFETY: The variable and its type belong to the active shader.
        let width = unsafe { pectin_color_storage(var.0, &mut mode) };
        require(mode != 4 && width == value.shape().0);
        // SAFETY: The matching writable scalar or vector receives every lane.
        unsafe { pectin_color_store(self.nir, var.0, value.0, (1 << width) - 1) };
    }

    // Keep Mesa's mutable control-flow nodes private. Each closure emits NIR
    // once. The resulting shader performs the branch or loop at draw time.
    pub(crate) fn if_else(
        self,
        test: Pred<'a>,
        yes: impl FnOnce() -> Def<'a>,
        no: impl FnOnce() -> Def<'a>,
    ) -> Def<'a> {
        test.scalar();
        // SAFETY: Only this method holds the live node. Both closures finish
        // any nested structures before returning.
        let branch = unsafe { nir_push_if(self.nir, test.0) };
        assert!(!branch.is_null());
        let left = yes();
        // SAFETY: The matching if is still open and its first arm is complete.
        unsafe { nir_push_else(self.nir, branch) };
        let right = no();
        // SAFETY: Both arms are complete. Close this branch exactly once.
        unsafe { nir_pop_if(self.nir, branch) };
        require(left.shape() == right.shape());
        // SAFETY: Both values have the same shape and reach this merge.
        let ptr = unsafe { nir_if_phi(self.nir, left.0, right.0) };
        assert!(!ptr.is_null());
        Def(ptr, PhantomData)
    }

    pub(crate) fn index_loop(
        self,
        index: Variable<'a>,
        done: impl FnOnce(Def<'a>) -> Pred<'a>,
        body: impl FnOnce(Def<'a>),
    ) {
        // SAFETY: This builder owns the loop. Its handle never leaves this
        // method, so inner loops and branches cannot close the outer loop.
        let node = unsafe { nir_push_loop(self.nir) };
        assert!(!node.is_null());
        let k = self.load(index);
        let predicate = done(k);
        predicate.scalar();
        // SAFETY: The loop is open and the predicate is scalar.
        unsafe { pectin_color_break_if(self.nir, predicate.0) };
        body(k);
        self.store(index, self.iadd_imm(k, 1));
        // SAFETY: Nested structures have closed. Pop the matching node once.
        unsafe { nir_pop_loop(self.nir, node) };
    }

    // Mesa masks its unsigned immediate down to the operand width.
    pub(crate) fn iadd_imm(self, x: Def<'a>, delta: i32) -> Def<'a> {
        self.iadd_bits(x, delta as u64)
    }

    pub(crate) fn offsets(self) -> &'static Offsets {
        &OFFSETS
    }
}

#[cfg(native_color_test)]
mod test_ffi;
