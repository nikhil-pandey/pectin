//! NIR pass ordering and callbacks. The native file instantiates Mesa's
//! NIR_PASS macros and generated builders against the installed headers.
#![allow(unsafe_code, reason = "Mesa NIR ownership, iterators and callbacks")]

use super::mesa::{Compiler, digest, ralloc_free};
use super::sys::{Array, Bytes};
use super::{FragmentKey, Inputs, Samples, Stage, Targets};
use core::ffi::{CStr, c_char, c_void};
use core::mem::ManuallyDrop;
use core::ptr::{NonNull, null_mut};

#[repr(C)]
#[derive(Clone, Copy)]
struct Scalar {
    def: *mut c_void,
    component: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
struct Input {
    location: i32,
    driver: u32,
    fraction: u32,
    length: u32,
    elements: u32,
    compact: bool,
}

// SAFETY: These declarations correspond to Mesa's nir.h, v3d_compiler.h
// and the generated-builder accessors in mfv3d_shader_abi.c. Unless noted,
// a pass borrows one valid exclusive shader and retains no caller storage.
unsafe extern "C" {
    fn nir_shader_clone(parent: *mut c_void, nir: *mut c_void) -> *mut c_void;
    fn v3d_optimize_nir(compiler: *mut c_void, nir: *mut c_void);
    fn pectin_nir_debug(nir: *mut c_void, dump: bool) -> u32;
    fn pectin_nir_stage(nir: *mut c_void) -> i32;
    fn pectin_nir_outputs(nir: *mut c_void) -> u64;
    fn pectin_nir_serialize(nir: *mut c_void, size: *mut usize) -> *mut u8;
    fn pectin_nir_replace(nir: *mut c_void, data: *const u8, size: usize);
    fn pectin_nir_separate(nir: *mut c_void);
    fn pectin_nir_varyings(nir: *mut c_void);
    fn pectin_nir_initializers(nir: *mut c_void);
    fn pectin_nir_temporaries(nir: *mut c_void);
    fn pectin_nir_locals(nir: *mut c_void);
    fn pectin_nir_split_copies(nir: *mut c_void);
    fn pectin_nir_lower_copies(nir: *mut c_void);
    fn pectin_nir_ssa(nir: *mut c_void);
    fn pectin_nir_system(nir: *mut c_void);
    fn pectin_nir_elements(nir: *mut c_void);
    fn pectin_nir_remove_dead(nir: *mut c_void);
    fn pectin_nir_locations(nir: *mut c_void);
    fn pectin_nir_lower_io(nir: *mut c_void);
    fn pectin_nir_scalar(nir: *mut c_void);
    fn pectin_nir_half(nir: *mut c_void);
    fn pectin_nir_widen(nir: *mut c_void);
    fn pectin_nir_compared(nir: *mut c_void);
    fn pectin_nir_gather(nir: *mut c_void);
    fn pectin_nir_samples(nir: *mut c_void, msaa: bool);
    fn pectin_nir_sample_mask(nir: *mut c_void);
    fn pectin_nir_alpha(nir: *mut c_void);
    fn pectin_nir_clamp(nir: *mut c_void, mask: u8);
    fn pectin_nir_explicit(nir: *mut c_void) -> bool;
    fn pectin_nir_shared_types(nir: *mut c_void);
    fn pectin_nir_shared_io(nir: *mut c_void);
    fn pectin_nir_shared(nir: *mut c_void, variable: *mut bool, sizes: *mut u32) -> u32;
    fn pectin_nir_zero_shared(nir: *mut c_void, size: u32);
    fn pectin_nir_compute_values(nir: *mut c_void);
    fn pectin_nir_group_base(nir: *mut c_void);
    fn pectin_nir_inputs(
        nir: *mut c_void,
        ctx: *mut c_void,
        add: unsafe extern "C" fn(*mut c_void, *const Input) -> bool,
    ) -> bool;
    fn pectin_nir_outputs_used(nir: *mut c_void, layer: *mut *mut c_void) -> u64;
    fn pectin_nir_move_layer(layer: *mut c_void, slot: u32);
    fn pectin_nir_geometry(
        nir: *mut c_void,
        layer: u32,
        vertices: u32,
        input: u32,
        output: u32,
        alternate: bool,
    ) -> *mut c_void;
    fn pectin_half_info(
        value: Scalar,
        constant: *mut bool,
        inputs: *mut u32,
        bits: *mut u32,
    ) -> *const c_char;
    fn pectin_half_component(alu: *mut c_void, component: u32) -> Scalar;
    fn pectin_half_source(value: Scalar, index: u32) -> Scalar;
    fn pectin_half_any_use(def: *mut c_void, depth: u32) -> bool;
    fn pectin_half_widened_use(alu: *mut c_void) -> bool;
}

// Keep Apple half rounding visible when the compiler would otherwise
// simplify f2f32(f2f16(x)) to x. An already representable half can fold.
/// # Safety
/// value must be a live scalar within the currently traversed NIR.
unsafe fn already_half(value: Scalar, depth: u32) -> bool {
    let mut constant = false;
    let mut inputs = 0;
    let mut bits = 0;
    // SAFETY: Scalar and all outputs are live. A non-null result is the
    // static name of this ALU operation in Mesa's nir_op_infos.
    let name = unsafe { pectin_half_info(value, &mut constant, &mut inputs, &mut bits) };
    if name.is_null() || depth > 6 {
        return constant;
    }
    // SAFETY: The C bridge returns a terminated opcode name for an ALU.
    let sources = match unsafe { CStr::from_ptr(name) }.to_bytes() {
        b"f2f32" => return bits == 16,
        b"unpack_half_2x16" => return true,
        b"mov" | b"fneg" | b"fabs" | b"fsat" | b"ffloor" | b"fceil" | b"ftrunc"
        | b"fround_even" | b"fmin" | b"fmax" => 0..inputs,
        b"bcsel" | b"b32csel" => 1..inputs,
        _ => return false,
    };
    for index in sources {
        // SAFETY: These operations have component-wise inputs and the
        // index is bounded by Mesa's input count. Source traversal is read-only.
        if !unsafe { already_half(pectin_half_source(value, index), depth + 1) } {
            return false;
        }
    }
    true
}

/// # Safety
/// mark_exact supplies a live ALU instruction with the given component
/// count and a terminated opcode name for this synchronous callback.
// SAFETY: Private callback of the matching NIR bridge.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_half_convert(
    alu: *mut c_void,
    name: *const c_char,
    components: u32,
    compared: bool,
) -> bool {
    // SAFETY: Mesa's opcode table owns the immutable name.
    let op = unsafe { CStr::from_ptr(name) }.to_bytes();
    if !matches!(op, b"f2f16" | b"f2f16_rtne") && (compared || op != b"f2f16_rtz") {
        return false;
    }
    if compared {
        // SAFETY: The conversion's use list is read-only during this traversal.
        return unsafe { pectin_half_widened_use(alu) };
    }
    (0..components).any(|i| {
        // SAFETY: All three conversion ops have a scalar source per component.
        !unsafe { already_half(pectin_half_component(alu, i), 0) }
    })
}

/// # Safety
/// The current NIR use must remain readable, including its static opcode name.
// SAFETY: Private callback of pectin_half_any_use.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_half_use(def: *mut c_void, name: *const c_char, depth: u32) -> bool {
    // SAFETY: Mesa's opcode table owns the terminated name.
    let op = unsafe { CStr::from_ptr(name) }.to_bytes();
    // First find a widening. QuartzCore compares its result directly or
    // through up to three sign, saturate or move operations.
    if depth != 0
        && matches!(
            op,
            b"flt" | b"fge" | b"feq" | b"fneu" | b"flt32" | b"fge32" | b"feq32" | b"fneu32"
        )
    {
        return true;
    }
    let chase = if depth == 0 {
        op == b"f2f32"
    } else {
        depth < 4 && matches!(op, b"fabs" | b"fneg" | b"fsat" | b"mov")
    };
    // SAFETY: The definition is live and recursive callbacks never mutate it.
    chase && unsafe { pectin_half_any_use(def, depth + 1) }
}

/// # Safety
/// The name must identify a live NIR opcode with a half input or result.
// SAFETY: Private callback of half_alu_width.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_half_width(name: *const c_char) -> u32 {
    // Keep V3D 7.1's seven native operations plus moves and conversions.
    // SAFETY: The NIR bridge supplies a static, terminated opcode name.
    match unsafe { CStr::from_ptr(name) }.to_bytes() {
        b"fadd"
        | b"fsub"
        | b"fmul"
        | b"fmin"
        | b"fmax"
        | b"fabs"
        | b"fneg"
        | b"mov"
        | b"vec2"
        | b"vec3"
        | b"vec4"
        | b"vec5"
        | b"vec8"
        | b"vec16"
        | b"b2i8"
        | b"b2f16"
        | b"b2i16"
        | b"b2f32"
        | b"b2i32"
        | b"f2f16"
        | b"f2f16_rtne"
        | b"f2f16_rtz"
        | b"f2f32"
        | b"f2i32"
        | b"f2u32"
        | b"i2i8"
        | b"i2i16"
        | b"i2f16"
        | b"i2f32"
        | b"i2i32"
        | b"u2u8"
        | b"u2u16"
        | b"u2f16"
        | b"u2f32"
        | b"u2u32"
        | b"pack_32_2x16_split"
        | b"pack_32_4x8_split"
        | b"pack_half_2x16_split" => 0,
        _ => 32,
    }
}

/// # Safety
/// The NIR bridge supplies a stack copy of this variable and an exclusive
/// Array<Input> for the duration of the enumeration.
unsafe extern "C" fn add_input(ctx: *mut c_void, input: *const Input) -> bool {
    // SAFETY: The objects are disjoint and copied before the callback returns.
    unsafe { (*ctx.cast::<Array<Input>>()).push(*input) }
}

pub(super) struct Nir(NonNull<c_void>);

impl Drop for Nir {
    fn drop(&mut self) {
        // SAFETY: This is the unique owner of a transferred or cloned NIR root.
        unsafe { ralloc_free(self.raw()) };
    }
}

impl Nir {
    /// # Safety
    /// The caller transfers an exclusive valid ralloc shader or null.
    pub unsafe fn take(raw: *mut c_void) -> Option<Self> {
        NonNull::new(raw).map(Self)
    }

    pub fn raw(&self) -> *mut c_void {
        self.0.as_ptr()
    }

    pub fn duplicate(&self) -> Option<Self> {
        // SAFETY: Mesa reads the live shader and returns a distinct root.
        unsafe { Self::take(nir_shader_clone(null_mut(), self.raw())) }
    }

    pub fn stage(&self) -> i32 {
        // SAFETY: The shader info is initialized by the original builder.
        unsafe { pectin_nir_stage(self.raw()) }
    }

    pub fn point_size(&self) -> bool {
        // SAFETY: Read a live shader's VARYING_SLOT_PSIZ output bit.
        unsafe { pectin_nir_outputs(self.raw()) & (1 << 12) != 0 }
    }

    pub fn debug(&mut self, dump: bool) -> u32 {
        // SAFETY: The exclusive shader is valid for the optional flag update.
        unsafe { pectin_nir_debug(self.raw(), dump) }
    }

    pub fn serialize(&self) -> Option<Bytes> {
        let mut len = 0;
        // SAFETY: blob_finish_get_buffer transfers a malloc allocation
        // containing len serialized bytes. On failure the bridge returns null.
        unsafe { Bytes::take(pectin_nir_serialize(self.raw(), &mut len), len) }
    }

    pub fn stored(&mut self, compiler: &Compiler<'_>, prepare: impl FnOnce(&mut Self)) {
        let Some(cache) = compiler.cache().filter(|c| c.configured()) else {
            return prepare(self);
        };
        let Some(input) = self.serialize() else {
            return prepare(self);
        };
        let key = digest(&[b"prepared", &input]);
        drop(input);
        let bytes = if let Some(bytes) = cache.air_read(compiler.info(), &key) {
            bytes
        } else {
            prepare(self);
            let Some(bytes) = self.serialize() else {
                return;
            };
            cache.air_write(compiler.info(), &key, &bytes);
            bytes
        };
        // Re-deserialize on a miss too, so that both paths key the same program.
        // SAFETY: The input is either this shader's just-serialized NIR or its
        // checked private cache entry for this build, stage and device.
        unsafe { pectin_nir_replace(self.raw(), bytes.as_ptr(), bytes.len()) };
    }

    pub fn render(&mut self) {
        let s = self.raw();
        // SAFETY: The active render shader and its entrypoint remain owned
        // across these synchronous NIR passes. No internal references escape.
        unsafe {
            pectin_nir_separate(s);
            pectin_nir_varyings(s);
            pectin_nir_initializers(s);
            if self.stage() == Stage::Vertex.mesa_stage() {
                // Vertex inputs and outputs share VPM space, so stores must
                // follow loads. Split whole clip-array copies for SSA.
                pectin_nir_temporaries(s);
                pectin_nir_locals(s);
                pectin_nir_split_copies(s);
            }
            pectin_nir_ssa(s);
            pectin_nir_system(s);
            pectin_nir_elements(s);
            if self.stage() == Stage::Fragment.mesa_stage() {
                pectin_nir_remove_dead(s);
                pectin_nir_locations(s);
                pectin_nir_lower_io(s);
            } else {
                // v3d_compile lowers vertex IO itself.
                pectin_nir_locations(s);
            }
        }
        self.optimize();
    }

    fn optimize(&mut self) {
        let s = self.raw();
        // SAFETY: Mesa's instruction callbacks are synchronous, and the
        // optimization and info passes operate on the same exclusive root.
        unsafe {
            pectin_nir_scalar(s);
            pectin_nir_half(s);
            pectin_nir_widen(s);
            pectin_nir_compared(s);
            v3d_optimize_nir(null_mut(), s);
            pectin_nir_gather(s);
        }
    }

    pub fn compute(&mut self, compiler: &Compiler<'_>) {
        let s = self.raw();
        let mut variable = false;
        let mut sizes = [0; 3];
        // SAFETY: Caller supplies a compute entrypoint. The workgroup accessor
        // writes exactly three sizes. Builder macros retain no array pointers.
        unsafe {
            pectin_nir_separate(s);
            if !pectin_nir_explicit(s) {
                pectin_nir_shared_types(s);
            }
            pectin_nir_shared_io(s);
            let shared = pectin_nir_shared(s, &mut variable, sizes.as_mut_ptr());
            if shared != 0 && !variable && !sizes.contains(&0) {
                // The GPU clears each workgroup in 16-byte stores. The CPU
                // does not map the shared BO or synchronize a memset.
                pectin_nir_zero_shared(s, shared.wrapping_add(15) & !15);
            }
            pectin_nir_compute_values(s);
            pectin_nir_group_base(s);
            pectin_nir_ssa(s);
            pectin_nir_system(s);
        }
        self.stored(compiler, Self::optimize);
    }

    pub fn fragment(
        &mut self,
        compiler: &Compiler<'_>,
        targets: &Targets<'_>,
        samples: &Samples,
    ) -> FragmentKey {
        let s = self.raw();
        // SAFETY: All passes consume the same exclusive fragment shader.
        unsafe { pectin_nir_samples(s, samples.msaa) };
        self.stored(compiler, Self::render);
        // SAFETY: nir_shader_replace preserves the root's address. These
        // intrinsics passes borrow the exclusive prepared shader synchronously.
        unsafe {
            let outputs = pectin_nir_outputs(s);
            let key = targets.key(outputs, samples);
            if !samples.msaa && outputs & (1 << 3) != 0 {
                pectin_nir_sample_mask(s);
            }
            if samples.alpha_to_one && !key.alpha_to_one {
                pectin_nir_alpha(s);
            }
            let clamp = targets.clamp_mask();
            if clamp != 0 {
                pectin_nir_clamp(s, clamp);
            }
            key
        }
    }

    pub fn predict(&self, key: &FragmentKey) -> Inputs {
        let mut result = Inputs {
            valid: false,
            n: 0,
            slots: [0; 64],
        };
        let mut vars = Array::<Input>::new();
        // SAFETY: The bridge enumerates this live shader and calls add_input
        // synchronously with the exact Array<Input> type.
        if !unsafe {
            pectin_nir_inputs(self.raw(), core::ptr::from_mut(&mut vars).cast(), add_input)
        } {
            return result;
        }
        // Match nir_to_vir.c's ntq_setup_fs_inputs. Point coordinates,
        // gl_FragCoord and the implicit primitive id consume no ldvary slots.
        let vars = vars.items();
        vars.sort_unstable_by_key(|v| (v.driver, v.fraction));
        for v in vars {
            if matches!(v.location, 0 | 25)
                || (v.location == 21 && !key.has_gs)
                || ((4..=11).contains(&v.location)
                    && key.point_sprite_mask & (1 << (v.location - 4)) != 0)
            {
                continue;
            }
            for j in 0..v.length {
                let (offset, first, count) = if v.compact {
                    (j / 4, v.fraction + j % 4, 1)
                } else {
                    (j, v.fraction, v.elements)
                };
                for k in 0..count {
                    let Some(dst) = result.slots.get_mut(result.n as usize) else {
                        return result;
                    };
                    let slot = (v.location as u32).wrapping_add(offset);
                    *dst = ((slot << 2) + first + k) as u8;
                    result.n += 1;
                }
            }
        }
        result.valid = true;
        result
    }

    pub fn geometry(&mut self, prim: u8) -> Result<Self, &'static CStr> {
        let mut layer = null_mut();
        // SAFETY: The bridge returns a variable owned by this exclusive shader.
        let used = unsafe { pectin_nir_outputs_used(self.raw(), &mut layer) };
        if layer.is_null() {
            return Err(c"layered vertex stage: no layer output\n");
        }
        let Some(slot) = (32..=63).rev().find(|i| used & (1u64 << i) == 0) else {
            return Err(c"layered vertex stage: no free varying for the layer\n");
        };
        // MESA_PRIM_{POINTS,LINES,TRIANGLES} to point, line or triangle strip.
        // On odd input strip triangles V3D presents Metal vertex i at input 1.
        let (vertices, input, output) = match prim {
            0 => (1, 0, 0),
            1 => (2, 1, 3),
            _ => (3, 4, 5),
        };
        // SAFETY: The variable remains live until relocation. The builder
        // returns a fresh root and the subsequent passes operate only on it.
        unsafe {
            pectin_nir_move_layer(layer, slot);
            pectin_nir_gather(self.raw());
            let gs = pectin_nir_geometry(self.raw(), slot, vertices, input, output, prim == 3);
            let owner = Self::take(gs).ok_or(c"layered vertex stage: no geometry shader\n")?;
            pectin_nir_separate(gs);
            pectin_nir_lower_copies(gs);
            pectin_nir_elements(gs);
            pectin_nir_locations(gs);
            pectin_nir_ssa(gs);
            pectin_nir_system(gs);
            pectin_nir_scalar(gs);
            v3d_optimize_nir(null_mut(), gs);
            pectin_nir_gather(gs);
            Ok(owner)
        }
    }
}

// tests/graphics/test_prepared.c originally included the C implementation
// to count calls on cache hits and misses. Keep those same pass entry points.
macro_rules! prepare {
    ($name:ident, $method:ident) => {
        /// # Safety
        /// Lend one initialized, exclusive NIR of the matching stage.
        // SAFETY: Unique private test interface declared in test_prepared.c.
        #[unsafe(no_mangle)]
        unsafe extern "C" fn $name(raw: *mut c_void) {
            // SAFETY: Only borrow this live root. Its caller retains ownership.
            if let Some(shader) = unsafe { Nir::take(raw) } {
                ManuallyDrop::new(shader).$method();
            }
        }
    };
}

prepare!(pectin_prepare_render, render);
prepare!(pectin_prepare_kernel, optimize);
