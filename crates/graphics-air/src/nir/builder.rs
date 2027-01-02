//! AIR builder access from graphics/compiler/air2nir.c at 37a253b.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h}, compiler/shader_info.h.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom, © 2016 Intel Corporation.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{Builder, Def, Pred, math};
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};

type Ptr = *mut c_void;

// Mesa returns the builder by value. Keep the cursor opaque, including its
// padding, and access only the checked fields in its shader and function.
#[repr(C, align(8))]
struct ShaderPrefix {
    _info: [MaybeUninit<u8>; 376],
    workgroup: [u16; 3],
}

#[repr(C, align(8))]
struct Implementation {
    _header: [MaybeUninit<u8>; 80],
    end_block: Ptr,
    _metadata: [MaybeUninit<u8>; 64],
    structured: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Cursor([MaybeUninit<u64>; 2]);

#[repr(C)]
pub(crate) struct State {
    cursor: Cursor,
    _fold_and_padding: [MaybeUninit<u8>; 4],
    controls: u32,
    shader: *mut ShaderPrefix,
    implementation: *mut Implementation,
}

const _: () = {
    assert!(size_of::<ShaderPrefix>() == 384 && align_of::<ShaderPrefix>() == 8);
    assert!(offset_of!(ShaderPrefix, workgroup) == 376);
    assert!(size_of::<Implementation>() == 160 && align_of::<Implementation>() == 8);
    assert!(offset_of!(Implementation, end_block) == 80);
    assert!(offset_of!(Implementation, structured) == 152);
    assert!(size_of::<Cursor>() == 16 && align_of::<Cursor>() == 8);
    assert!(size_of::<State>() == 40 && align_of::<State>() == 8);
    assert!(offset_of!(State, cursor) == 0 && offset_of!(State, controls) == 20);
    assert!(offset_of!(State, shader) == 24 && offset_of!(State, implementation) == 32);
};

// SAFETY: air_math_abi.c checks the layouts and takes the addresses of
// Mesa's inline helpers. A nop's instruction is its first member.
unsafe extern "C" {
    fn mf_nir_options(device: Ptr) -> *const c_void;
    fn nir_builder_init_simple_shader(
        stage: i32,
        options: *const c_void,
        format: *const c_char,
        ...
    ) -> State;
    fn nir_def_instr_noninline(value: Ptr) -> Ptr;
    safe static pectin_air_inline_before_impl: unsafe extern "C" fn(*mut Implementation) -> Cursor;
    safe static pectin_air_inline_after_instr: unsafe extern "C" fn(Ptr) -> Cursor;
    safe static pectin_air_inline_start_block: unsafe extern "C" fn(*mut Implementation) -> Ptr;
    safe static pectin_air_inline_nop: unsafe extern "C" fn(Ptr) -> Ptr;
    safe static pectin_air_inline_def_block: unsafe extern "C" fn(Ptr) -> Ptr;
}

impl State {
    /// # Safety
    /// Supply a live device and checked stage. The shader is separately
    /// owned and must outlive all builder operations.
    pub(crate) unsafe fn new(device: Ptr, name: &CStr, stage: i32, workgroup_x: u16) -> Self {
        // SAFETY: Mesa copies the name. Only compute has a nonzero width.
        unsafe {
            let state = nir_builder_init_simple_shader(
                stage,
                mf_nir_options(device),
                c"%s".as_ptr(),
                name.as_ptr(),
            );
            if workgroup_x != 0 {
                (*state.shader).workgroup = [workgroup_x, 1, 1];
            }
            state
        }
    }

    pub(crate) fn shader(&self) -> Ptr {
        self.shader.cast()
    }

    pub(crate) fn borrow(&mut self) -> Builder<'_> {
        Builder((self as *mut Self).cast(), PhantomData)
    }
}

const PRESERVE_INF: u32 = 2;
const PRESERVE_NAN: u32 = 4;
const PRESERVE_SZ_INF_NAN: u32 = 7;
const EXACT: u32 = 56;

impl<'a> Builder<'a> {
    fn state(self) -> *mut State {
        self.0.cast()
    }

    pub(super) fn shader_ptr(self) -> Ptr {
        // SAFETY: The borrowed builder remains bound to its live shader.
        unsafe { (*self.state()).shader.cast() }
    }

    pub(super) fn implementation(self) -> Ptr {
        // SAFETY: The current shader owns this implementation during emission.
        unsafe { (*self.state()).implementation.cast() }
    }

    pub(crate) fn preserve(self, nan: bool, inf: bool) {
        // SAFETY: Only the requested two bits of this live builder change.
        unsafe {
            let flags = &mut (*self.state()).controls;
            *flags &= !(PRESERVE_NAN | PRESERVE_INF);
            if nan {
                *flags |= PRESERVE_NAN;
            }
            if inf {
                *flags |= PRESERVE_INF;
            }
        }
    }

    fn with_controls<T>(self, flags: u32, emit: impl FnOnce() -> T) -> T {
        // SAFETY: The enclosing controls are copied before nested emissions,
        // with no Rust reference to the builder spanning the callback.
        let saved = unsafe { (*self.state()).controls };
        // SAFETY: Only this builder owns these controls during emission.
        unsafe { (*self.state()).controls = saved | flags };
        let result = emit();
        // SAFETY: The builder remains live through synchronous emission.
        unsafe { (*self.state()).controls = saved };
        result
    }

    pub(crate) fn exact<T>(self, emit: impl FnOnce() -> T) -> T {
        self.with_controls(EXACT, emit)
    }

    pub(crate) fn precise<T>(self, emit: impl FnOnce() -> T) -> T {
        self.with_controls(EXACT | PRESERVE_SZ_INF_NAN, emit)
    }

    pub(crate) fn at_constant<T>(self, after: Option<Def<'a>>, emit: impl FnOnce() -> T) -> T {
        // SAFETY: A base definition belongs to this implementation. With no
        // base, insert at the top of the entry block to dominate every use.
        let saved = unsafe {
            let saved = (*self.state()).cursor;
            (*self.state()).cursor = match after {
                Some(def) => pectin_air_inline_after_instr(def.instruction()),
                None => pectin_air_inline_before_impl((*self.state()).implementation),
            };
            saved
        };
        let result = emit();
        // SAFETY: Emission only inserts instructions. The old cursor stays live.
        unsafe { (*self.state()).cursor = saved };
        result
    }

    pub(crate) fn start_block(self, multi: bool) -> Ptr {
        // SAFETY: A new implementation has a first block. Only a multi-block
        // AIR function uses unstructured branch lowering.
        unsafe {
            let implementation = (*self.state()).implementation;
            if multi {
                (*implementation).structured = false;
            }
            pectin_air_inline_start_block(implementation)
        }
    }

    /// # Safety
    /// The block must belong to this implementation.
    pub(crate) unsafe fn begin_block(self, block: Ptr) {
        // SAFETY: The block is a live member of the graph under construction.
        unsafe { math::pectin_nir_after_block(self, block) };
    }

    pub(crate) fn end_marker(self) -> Ptr {
        // SAFETY: Mesa returns a new intrinsic with its instruction at offset zero.
        unsafe { pectin_air_inline_nop(self.0) }
    }

    /// # Safety
    /// Pass a live end marker inserted by this builder.
    pub(crate) unsafe fn after_marker(self, marker: Ptr) {
        // SAFETY: The marker belongs to the same function and is still linked.
        unsafe { (*self.state()).cursor = pectin_air_inline_after_instr(marker) };
    }

    /// # Safety
    /// Each non-null target belongs to the current function. A second
    /// target requires a matching scalar condition from this shader.
    pub(crate) unsafe fn jump(self, target: Ptr, condition: Ptr, other: Ptr) {
        // SAFETY: Return edges use the function's end block. The caller
        // mapped both successors and resolved any condition before branching.
        unsafe {
            let target = if target.is_null() {
                (*(*self.state()).implementation).end_block
            } else {
                target
            };
            if other.is_null() {
                math::pectin_nir_goto(self, target);
            } else {
                math::pectin_nir_goto_if(self, target, Pred(condition, PhantomData), other);
            }
        }
    }
}

impl Def<'_> {
    pub(super) fn instruction(self) -> Ptr {
        // SAFETY: Mesa owns this definition and its enclosing instruction.
        unsafe { nir_def_instr_noninline(self.0) }
    }

    pub(crate) fn block(self) -> Ptr {
        // SAFETY: The containing instruction belongs to this live shader.
        unsafe { pectin_air_inline_def_block(self.0) }
    }
}
