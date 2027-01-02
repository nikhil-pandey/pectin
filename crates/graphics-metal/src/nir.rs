//! Borrow a single Mesa builder and its ralloc tree for each recipe.
//! Fixed recipes from native/nir.c at eeecc1e4, originally adapted from
//! graphics/metal/shaders/recipes.hpp at fa7c578.
//! Copyright (c) 2026 cam396. See third_party/licenses/cam396.txt.
#![allow(unsafe_code, reason = "Mesa NIR builder and shader lifetimes")]

use core::cell::Cell;
use core::ffi::{CStr, c_void};
use core::marker::PhantomData;

mod compiler;
mod mesa;
pub(crate) use compiler::{Compiler, Program};
use mesa::*;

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
    Position = 0,
    Varying0 = 32,
    Varying1 = 33,
    Varying2 = 34,
    Pixel = 4,
}

// The Mesa compiler consumes the builder once, freeing its owning shader.
pub(crate) struct Shader {
    stage: Stage,
    builder: Ptr,
}

#[derive(Clone, Copy)]
pub(crate) struct Builder<'a> {
    raw: Ptr,
    shader: Ptr,
    stage: Stage,
    reads: &'a Cell<u32>,
    writes: &'a Cell<u32>,
    scope: Scope<'a>,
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
        // Each emit scope ends before the compiler consumes the root.
        let (raw, shader) = unsafe { mesa::begin(stage, name, ubos, ssbos, width) };
        emit(Builder {
            raw,
            shader,
            stage,
            reads: &Cell::new(0),
            writes: &Cell::new(0),
            scope: PhantomData,
        });
        Self {
            stage,
            builder: raw,
        }
    }
}

impl<'a> Builder<'a> {
    fn definition(self, raw: Ptr) -> Def<'a> {
        assert!(!raw.is_null());
        Def(raw, PhantomData)
    }

    // Driver locations are dense even when the linked pipeline skips a varying.
    pub(crate) fn input(self, name: &'static CStr, slot: u32, width: u32) -> Variable<'a> {
        let index = self.reads.get();
        self.reads.set(index + 1);
        if slot > 3 || !(2..=4).contains(&width) {
            std::process::abort();
        }
        let smooth = self.stage == Stage::Fragment;
        let base = if smooth { 32 } else { 15 }; // VAR0 or GENERIC0
        // SAFETY: The shader owns the new input. Mesa copies the name and
        // uses the live GLSL singleton for this supported vector width.
        let raw = unsafe {
            let ty = glsl_vec_type(width);
            let input = nir_variable_create(self.shader, 1 << 2, ty, name.as_ptr());
            pectin_recipe_location(input, index, base + slot, smooth);
            input
        };
        Variable(raw, PhantomData)
    }

    pub(crate) fn output(self, name: &'static CStr, slot: Output) -> Variable<'a> {
        let index = self.writes.get();
        self.writes.set(index + 1);
        // SAFETY: The singleton owns the vec4 type. The shader owns the new
        // output and the slot enum uses the checked Mesa location values.
        let raw = unsafe {
            let ty = (&raw const glsl_type_builtin_vec4).cast();
            let output = nir_variable_create(self.shader, 1 << 3, ty, name.as_ptr());
            pectin_recipe_location(output, index, slot as u32, false);
            output
        };
        Variable(raw, PhantomData)
    }

    pub(crate) fn load(self, variable: Variable<'a>) -> Def<'a> {
        // SAFETY: The variable belongs to this shader's ralloc tree.
        self.definition(unsafe { pectin_recipe_load_var(self.raw, variable.0) })
    }

    pub(crate) fn store(self, variable: Variable<'a>, value: Def<'a>) {
        // SAFETY: Both handles belong to this shader. Check output mode and
        // vector width before writing all four channels.
        unsafe {
            if !pectin_recipe_output(variable.0) || channels(value.0) != 4 {
                std::process::abort();
            }
            pectin_recipe_store_var(self.raw, variable.0, value.0, 15);
        }
    }

    pub(crate) fn constant(self, offset: u32, size: u32) -> Def<'a> {
        if !matches!(size, 1 | 4) {
            std::process::abort();
        }
        // Preserve the index-before-address instruction order of nir_load_ubo.
        let index = self.int(0);
        let address = self.int(offset as i32);
        // SAFETY: Both definitions live in this shader. The aligned scalar or
        // vector access covers exactly size 32-bit components at offset.
        self.definition(unsafe {
            pectin_recipe_load_ubo(self.raw, size, index.0, address.0, offset, 4 * size)
        })
    }

    pub(crate) fn buffer(self, index: u32, address: Def<'a>) -> Def<'a> {
        let index = self.int(index as i32);
        // SAFETY: Both operands are live SSA values in this shader.
        self.definition(unsafe { pectin_recipe_load_ssbo(self.raw, index.0, address.0) })
    }

    pub(crate) fn write_if(self, test: Predicate<'a>, value: impl FnOnce() -> (Def<'a>, Def<'a>)) {
        // SAFETY: The predicate belongs to this shader. Only this method
        // opens control flow, so the store and pop address the same inner if.
        unsafe { nir_push_if(self.raw, test.0) };
        let (word, offset) = value();
        let index = self.int(0);
        // SAFETY: All operands are live. A null branch selects the innermost if.
        unsafe {
            pectin_recipe_store_ssbo(self.raw, word.0, index.0, offset.0);
            nir_pop_if(self.raw, core::ptr::null_mut());
        }
    }

    pub(crate) fn sample(self, uv: Def<'a>) -> Def<'a> {
        // SAFETY: This is an initialized definition in the same shader.
        if unsafe { channels(uv.0) } < 2 {
            std::process::abort();
        }
        let coord = self.vec2(self.channel(uv, 0), self.channel(uv, 1));
        // SAFETY: The unlinked texture instruction owns one coordinate
        // source. Initialize its float4 result before the single insertion.
        self.definition(unsafe {
            let texture = nir_tex_instr_create(self.shader, 1);
            let def = pectin_recipe_texture(texture, coord.0);
            nir_def_init(texture, def, 4, 32);
            nir_builder_instr_insert(self.raw, texture);
            def
        })
    }

    pub(crate) fn channel(self, value: Def<'a>, index: u32) -> Def<'a> {
        // SAFETY: Check the index against the live SSA vector before swizzling.
        unsafe {
            if index >= channels(value.0) {
                std::process::abort();
            }
            self.definition(pectin_recipe_channel(self.raw, value.0, index))
        }
    }

    pub(crate) fn gid(self) -> Def<'a> {
        // SAFETY: The compute recipe requests a 32-bit invocation ID.
        self.definition(unsafe { pectin_recipe_load_global_invocation_id(self.raw, 32) })
    }

    pub(crate) fn zero(self) -> Def<'a> {
        // SAFETY: The live builder retains the new four-channel constant.
        self.definition(unsafe { pectin_recipe_imm_vec4(self.raw, 0.0, 0.0, 0.0, 0.0) })
    }

    pub(crate) fn int(self, value: i32) -> Def<'a> {
        // SAFETY: The live builder retains the new 32-bit constant.
        self.definition(unsafe { pectin_recipe_imm_int(self.raw, value) })
    }

    pub(crate) fn float(self, value: f32) -> Def<'a> {
        // SAFETY: The live builder retains the new 32-bit constant.
        self.definition(unsafe { pectin_recipe_imm_float(self.raw, value) })
    }
}

// Match the original C parameter widths before promotion to Mesa's immediate
// type. In particular, round to float first and sign-extend a negative iadd.
macro_rules! immediate {
    ($($name:ident($ty:ty) => $function:ident($wide:ty) -> $result:ident;)*) => {
        impl<'a> Builder<'a> {
            $(
                pub(crate) fn $name(self, x: Def<'a>, y: $ty) -> $result<'a> {
                    // SAFETY: The left operand belongs to this builder's shader.
                    let raw = unsafe { $function(self.raw, x.0, y as $wide) };
                    assert!(!raw.is_null());
                    $result(raw, PhantomData)
                }
            )*
        }
    };
}

immediate! {
    fmul_imm(f32) => pectin_recipe_fmul_imm(f64) -> Def;
    iadd_imm(i32) => pectin_recipe_iadd_imm(u64) -> Def;
    iand_imm(u32) => pectin_recipe_iand_imm(u64) -> Def;
    ine_imm(u32) => pectin_recipe_ine_imm(u64) -> Predicate;
    ishl_imm(u32) => pectin_recipe_ishl_imm(u32) -> Def;
    ushr_imm(u32) => pectin_recipe_ushr_imm(u32) -> Def;
}

// Mirror Mesa's generated ALU builders, calling the exported function of
// the matching arity with the opcode supplied by the build's own headers.
macro_rules! alu {
    ($build:ident, $($op:ident($($arg:ident: $ty:ty),*) -> $result:ident;)*) => {
        impl<'a> Builder<'a> {
            $(
                pub(crate) fn $op(self, $($arg: $ty),*) -> $result<'a> {
                    // SAFETY: fixed.c publishes the generated 32-bit constant.
                    unsafe extern "C" {
                        #[link_name = concat!("pectin_recipe_op_", stringify!($op))]
                        safe static OPCODE: u32;
                    }
                    // SAFETY: All operands are invariant in this shader's scope.
                    let raw = unsafe { $build(self.raw, OPCODE, $($arg.0),*) };
                    assert!(!raw.is_null());
                    $result(raw, PhantomData)
                }
            )*
        }
    };
}

alu! { nir_build_alu1,
    f2i32(x: Def<'a>) -> Def;
    ffloor(x: Def<'a>) -> Def;
    frsq(x: Def<'a>) -> Def;
    fsat(x: Def<'a>) -> Def;
    u2f32(x: Def<'a>) -> Def;
    unpack_half_2x16(x: Def<'a>) -> Def;
}

alu! { nir_build_alu2,
    vec2(x: Def<'a>, y: Def<'a>) -> Def;
    fadd(x: Def<'a>, y: Def<'a>) -> Def;
    fdot3(x: Def<'a>, y: Def<'a>) -> Def;
    feq(x: Def<'a>, y: Def<'a>) -> Predicate;
    flt(x: Def<'a>, y: Def<'a>) -> Predicate;
    fmax(x: Def<'a>, y: Def<'a>) -> Def;
    fmin(x: Def<'a>, y: Def<'a>) -> Def;
    fmul(x: Def<'a>, y: Def<'a>) -> Def;
    fpow(x: Def<'a>, y: Def<'a>) -> Def;
    fsub(x: Def<'a>, y: Def<'a>) -> Def;
    iadd(x: Def<'a>, y: Def<'a>) -> Def;
    imax(x: Def<'a>, y: Def<'a>) -> Def;
    imin(x: Def<'a>, y: Def<'a>) -> Def;
    imul(x: Def<'a>, y: Def<'a>) -> Def;
    ult(x: Def<'a>, y: Def<'a>) -> Predicate;
    ushr(x: Def<'a>, shift: Def<'a>) -> Def;
}

alu! { nir_build_alu3,
    vec3(x: Def<'a>, y: Def<'a>, z: Def<'a>) -> Def;
    bcsel(test: Predicate<'a>, yes: Def<'a>, no: Def<'a>) -> Def;
    flrp(x: Def<'a>, y: Def<'a>, t: Def<'a>) -> Def;
}

alu! { nir_build_alu4,
    vec4(x: Def<'a>, y: Def<'a>, z: Def<'a>, w: Def<'a>) -> Def;
}
