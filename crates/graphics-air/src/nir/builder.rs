//! AIR builder access from graphics/compiler/air2nir.c at 37a253b.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h,nir_shader_compiler_options.h}, compiler/shader_info.h.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom, © 2016 Intel Corporation.
//! Mesa src/compiler/list.h, Copyright © 2008, 2010 Intel Corporation.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt and third_party/licenses/mesa-runtime.txt.
use super::{Builder, Def, Pred};
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};

type Ptr = *mut c_void;

// Loop passes read a temporary copy of the complete options record.
// Preserve the untouched fields and any padding without interpreting them.
#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Options {
    _features: [MaybeUninit<u64>; 22],
    pub(super) max_unroll_iterations: u32,
    _limits: [MaybeUninit<u8>; 156],
}

// Mesa returns the builder by value. Keep the cursor opaque, including its
// padding, and access only the checked fields in its shader and function.
#[repr(C, align(8))]
pub(super) struct ShaderPrefix {
    _variables: [MaybeUninit<u64>; 5],
    pub(super) options: *const Options,
    _info: [MaybeUninit<u8>; 64],
    // The three consecutive eight-bit stages follow the specialization
    // string and precede the previous stage's transform-feedback flag.
    pub(super) stage: u8,
    _stages_and_counts: [MaybeUninit<u8>; 7],
    pub(super) images: u8,
    _metadata: [MaybeUninit<u8>; 243],
    pub(super) shared_size: u32,
    _sizes: [MaybeUninit<u8>; 8],
    workgroup: [u16; 3],
    _subgroups_and_uniforms: [MaybeUninit<u8>; 18],
    clip_and_uniforms: u8,
    _bit_sizes: [MaybeUninit<u8>; 4],
    memory_flags: u8,
    shared_flags: u8,
    _pipeline: [MaybeUninit<u8>; 10],
    sample_flags: u8,
    _interlock: MaybeUninit<u8>,
    depth_flags: u8,
}

// The node is the first member of both a block and an implementation.
// Mesa owns the links and list sentinels and updates them on insertion.
#[repr(C)]
pub(super) struct Node {
    _links: [MaybeUninit<u64>; 2],
    pub(super) kind: u32,
    parent: *mut Node,
}

#[repr(C, align(8))]
pub(super) struct Implementation {
    node: Node,
    _functions: [MaybeUninit<u64>; 2],
    body: [MaybeUninit<u64>; 4],
    end_block: Ptr,
    _metadata: [MaybeUninit<u8>; 64],
    pub(super) structured: bool,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub(super) struct Cursor([MaybeUninit<u64>; 2]);

#[repr(C)]
pub(crate) struct State {
    pub(super) cursor: Cursor,
    _fold_and_padding: [MaybeUninit<u8>; 4],
    pub(super) controls: u32,
    shader: *mut ShaderPrefix,
    pub(super) implementation: *mut Implementation,
}

const _: () = {
    assert!(size_of::<Options>() == 336 && align_of::<Options>() == 8);
    assert!(offset_of!(Options, max_unroll_iterations) == 176);
    assert!(offset_of!(ShaderPrefix, options) == 40);
    assert!(size_of::<ShaderPrefix>() == 424 && align_of::<ShaderPrefix>() == 8);
    assert!(offset_of!(ShaderPrefix, stage) == 112);
    assert!(offset_of!(ShaderPrefix, shared_size) == 364);
    assert!(offset_of!(ShaderPrefix, images) == 120);
    assert!(offset_of!(ShaderPrefix, workgroup) == 376);
    assert!(offset_of!(ShaderPrefix, clip_and_uniforms) == 400);
    assert!(offset_of!(ShaderPrefix, memory_flags) == 405);
    assert!(offset_of!(ShaderPrefix, shared_flags) == 406);
    assert!(offset_of!(ShaderPrefix, sample_flags) == 417);
    assert!(offset_of!(ShaderPrefix, depth_flags) == 419);
    assert!(size_of::<Node>() == 32 && align_of::<Node>() == 8);
    assert!(offset_of!(Node, kind) == 16 && offset_of!(Node, parent) == 24);
    assert!(offset_of!(Implementation, node) == 0 && offset_of!(Implementation, body) == 48);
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
    pub(crate) safe static pectin_air_inline_validate_shader:
        unsafe extern "C" fn(Ptr, *const c_char);
    fn nir_print_shader(shader: Ptr, stream: Ptr);
    #[cfg_attr(target_os = "macos", link_name = "__stderrp")]
    #[cfg_attr(not(target_os = "macos"), link_name = "stderr")]
    static mut STDERR: Ptr;
    pub(crate) fn ralloc_free(shader: Ptr);
    safe static pectin_v3d_nir_options: *const c_void;
    fn nir_builder_init_simple_shader(
        stage: i32,
        options: *const c_void,
        format: *const c_char,
        ...
    ) -> State;
    fn nir_def_instr_noninline(value: Ptr) -> Ptr;
    safe static pectin_air_inline_before_impl: unsafe extern "C" fn(*mut Implementation) -> Cursor;
    fn nir_block_create(implementation: *mut Implementation) -> *mut Node;
    safe static pectin_air_append: unsafe extern "C" fn(Ptr, Ptr);
    safe static pectin_air_inline_after_block: unsafe extern "C" fn(Ptr) -> Cursor;
    safe static pectin_air_inline_goto: unsafe extern "C" fn(Ptr, Ptr);
    safe static pectin_air_inline_goto_if: unsafe extern "C" fn(Ptr, Ptr, Ptr, Ptr);
    safe static pectin_air_inline_break_if: unsafe extern "C" fn(Ptr, Ptr);
    safe static pectin_air_inline_after_instr: unsafe extern "C" fn(Ptr) -> Cursor;
    pub(super) safe static pectin_air_inline_start_block:
        unsafe extern "C" fn(*mut Implementation) -> Ptr;
    safe static pectin_air_inline_nop: unsafe extern "C" fn(Ptr) -> Ptr;
    safe static pectin_air_inline_def_block: unsafe extern "C" fn(Ptr) -> Ptr;
}

/// # Safety
/// Keep this shader live throughout Mesa's synchronous diagnostic.
pub(crate) unsafe fn print_shader(shader: Ptr) {
    // SAFETY: The host C runtime owns the process error stream.
    unsafe { nir_print_shader(shader, STDERR) };
}

impl State {
    /// # Safety
    /// Hold a GLSL type reference and supply a checked stage. The shader is separately
    /// owned and must outlive all builder operations.
    pub(crate) unsafe fn new(name: &CStr, stage: i32, workgroup_x: u16) -> Self {
        // SAFETY: V3D supplies the same static compiler options for every stage.
        unsafe { Self::with_options(pectin_v3d_nir_options, name, stage, workgroup_x) }
    }

    /// # Safety
    /// Keep the options live until the returned shader is destroyed.
    /// Supply a valid Mesa stage and a width only for compute.
    pub(super) unsafe fn with_options(
        options: *const c_void,
        name: &CStr,
        stage: i32,
        workgroup_x: u16,
    ) -> Self {
        // SAFETY: Mesa copies the name. Only compute has a nonzero width.
        unsafe {
            let state =
                nir_builder_init_simple_shader(stage, options, c"%s".as_ptr(), name.as_ptr());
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

pub(super) const PRESERVE_INF: u32 = 2;
pub(super) const PRESERVE_NAN: u32 = 4;
const PRESERVE_SZ_INF_NAN: u32 = 7;
const EXACT: u32 = 56;

impl<'a> Builder<'a> {
    pub(super) fn state(self) -> *mut State {
        self.0.cast()
    }

    pub(super) fn shader_ptr(self) -> Ptr {
        // SAFETY: The borrowed builder remains bound to its live shader.
        unsafe { (*self.state()).shader.cast() }
    }

    // nir_shader_create zeroes the record. These masks follow the pinned
    // Clang layouts and preserve all neighboring shader_info flags.
    pub(crate) fn writes_memory(self) {
        // SAFETY: This builder owns the shader during emission.
        unsafe { (*(*self.state()).shader).memory_flags |= 1 << 2 };
    }

    pub(crate) fn shared_layout(self) {
        // SAFETY: Only shared_memory_explicit_layout changes.
        unsafe { (*(*self.state()).shader).shared_flags |= 1 };
    }

    pub(crate) fn sample_shading(self, enabled: bool) {
        // SAFETY: The fragment entry owns this shader while binding inputs.
        unsafe {
            let shader = (*self.state()).shader;
            (*shader).sample_flags = ((*shader).sample_flags & !2) | (u8::from(enabled) << 1);
        }
    }

    pub(super) fn clip_width(self, width: u32) {
        // SAFETY: The clip distance count occupies the high nibble. Preserve
        // the inlinable uniform count in the low nibble.
        unsafe {
            let shader = (*self.state()).shader;
            (*shader).clip_and_uniforms = ((*shader).clip_and_uniforms & 15) | ((width as u8) << 4);
        }
    }

    pub(super) fn depth_output(self) {
        // SAFETY: FRAG_DEPTH_LAYOUT_ANY occupies the three low bits.
        unsafe {
            let shader = (*self.state()).shader;
            (*shader).depth_flags = ((*shader).depth_flags & !7) | 1;
        }
    }

    pub(super) fn record_image(self, slot: u32) {
        let next = slot.wrapping_add(1);
        // SAFETY: Only the builder mutates the live shader's image count.
        // Compare at unsigned width before narrowing to the Mesa field.
        unsafe {
            let shader = (*self.state()).shader;
            if next > u32::from((*shader).images) {
                (*shader).images = next as u8;
            }
        }
        self.writes_memory();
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

    pub(super) fn structured(self) -> bool {
        // SAFETY: The live implementation owns the checked structured flag.
        unsafe { (*(*self.state()).implementation).structured }
    }

    pub(crate) fn append_block(self) -> Ptr {
        // SAFETY: Allocate a new unlinked block in this function. Its node
        // and list link are both at offset zero. The builder has exclusive
        // access to the body while Mesa links the tail and we set its parent.
        unsafe {
            let implementation = (*self.state()).implementation;
            let node = nir_block_create(implementation);
            pectin_air_append((&raw mut (*implementation).body).cast(), node.cast());
            (*node).parent = &raw mut (*implementation).node;
            node.cast()
        }
    }

    /// # Safety
    /// Supply a block in the current unstructured function.
    pub(super) unsafe fn goto(self, target: Ptr) {
        // SAFETY: The caller mapped this edge within the current function.
        unsafe { pectin_air_inline_goto(self.0, target) };
    }

    /// # Safety
    /// Both targets belong to the current unstructured function. Pass
    /// a scalar predicate generated by this builder.
    pub(super) unsafe fn goto_if(self, target: Ptr, condition: Pred<'a>, other: Ptr) {
        // SAFETY: The two live edges are ordered true then false.
        unsafe { pectin_air_inline_goto_if(self.0, target, condition.0, other) };
    }

    /// # Safety
    /// The innermost structured loop must be open. Supply a scalar predicate.
    pub(super) unsafe fn break_if(self, done: Pred<'a>) {
        // SAFETY: The active loop and predicate belong to the same function.
        unsafe { pectin_air_inline_break_if(self.0, done.0) };
    }

    /// # Safety
    /// The block must belong to this implementation.
    pub(crate) unsafe fn begin_block(self, block: Ptr) {
        // SAFETY: The block is a live member of the graph under construction.
        unsafe { (*self.state()).cursor = pectin_air_inline_after_block(block) };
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
                self.goto(target);
            } else {
                self.goto_if(target, Pred(condition, PhantomData), other);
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
