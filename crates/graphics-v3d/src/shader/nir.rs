//! NIR pass ordering and conversion traversal. The native file instantiates Mesa's
//! NIR_PASS macros and generated builders against the installed headers.
#![allow(unsafe_code, reason = "Mesa NIR ownership and iterators")]

use super::builder::Builder;
use super::mesa::{Compiler, digest, ralloc_free};
use super::serialization;
use super::sys::{Array, Bytes};
use super::{FragmentKey, Inputs, Samples, Stage, Targets};
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::{NonNull, null, null_mut};
use intrinsics::Pass;

// Mesa 26.3.2 compiler/nir/nir.h and compiler/shader_info.h. Only read
// the checked fields. Mesa owns every list, flag and bitfield in between.
#[repr(C)]
struct ShaderPrefix {
    _variables: [MaybeUninit<u64>; 5],
    options: *const c_void,
    _info: [MaybeUninit<u64>; 12],
    outputs_written: u64,
}

const _: () = {
    assert!(size_of::<ShaderPrefix>() == 152 && align_of::<ShaderPrefix>() == 8);
    assert!(
        offset_of!(ShaderPrefix, options) == 40 && offset_of!(ShaderPrefix, outputs_written) == 144
    );
};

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

const _: () = {
    assert!(size_of::<Scalar>() == 16 && align_of::<Scalar>() == 8);
    assert!(offset_of!(Scalar, def) == 0 && offset_of!(Scalar, component) == 8);
    assert!(size_of::<Input>() == 24 && align_of::<Input>() == 4);
    assert!(offset_of!(Input, location) == 0 && offset_of!(Input, driver) == 4);
    assert!(offset_of!(Input, fraction) == 8 && offset_of!(Input, length) == 12);
    assert!(offset_of!(Input, elements) == 16 && offset_of!(Input, compact) == 20);
};

type Raw = *mut c_void;

// Mesa 26.3.2 compiler/nir/nir.h. Read only the initialized channel
// count and width. All definition use lists remain owned by Mesa.
#[repr(C, align(8))]
struct Definition {
    _state: [MaybeUninit<u8>; 20],
    components: u8,
    bits: u8,
}

#[repr(C)]
struct Ops {
    deref: unsafe extern "C" fn(&mut Builder, Raw) -> Raw,
    element: unsafe extern "C" fn(&mut Builder, Raw, i64) -> Raw,
    load: unsafe extern "C" fn(&mut Builder, Raw) -> Raw,
    integer: unsafe extern "C" fn(&mut Builder, i32) -> Raw,
    u32: unsafe extern "C" fn(&mut Builder, Raw) -> Raw,
    primitive_id: unsafe extern "C" fn(&mut Builder) -> Raw,
    and_imm: unsafe extern "C" fn(&mut Builder, Raw, u64) -> Raw,
    to_bool: unsafe extern "C" fn(&mut Builder, Raw) -> Raw,
    select: unsafe extern "C" fn(&mut Builder, Raw, Raw, Raw) -> Raw,
    copy: unsafe extern "C" fn(&mut Builder, Raw, Raw),
    store: unsafe extern "C" fn(&mut Builder, Raw, Raw, u32),
    emit: unsafe extern "C" fn(&mut Builder),
    end: unsafe extern "C" fn(&mut Builder),
    float_imm: unsafe extern "C" fn(&mut Builder, f64, u32) -> Raw,
    channel: unsafe extern "C" fn(&mut Builder, Raw, u32) -> Raw,
    vector: unsafe extern "C" fn(&mut Builder, *mut Raw, u32) -> Raw,
    umin_imm: unsafe extern "C" fn(&mut Builder, Raw, u64) -> Raw,
    add: unsafe extern "C" fn(&mut Builder, Raw, Raw) -> Raw,
    group_base: unsafe extern "C" fn(&mut Builder, u32) -> Raw,
    replace: unsafe extern "C" fn(Raw, Raw),
    rewrite: unsafe extern "C" fn(Raw, Raw),
    rewrite_after: unsafe extern "C" fn(Raw, Raw),
    store_output: u32,
    raster_samples: u32,
    workgroup_id: u32,
}

const _: () = {
    assert!(size_of::<Definition>() == 24 && align_of::<Definition>() == 8);
    assert!(offset_of!(Definition, components) == 20 && offset_of!(Definition, bits) == 21);
    assert!(size_of::<Ops>() == 192 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, primitive_id) == 40 && offset_of!(Ops, copy) == 72);
    assert!(offset_of!(Ops, end) == 96 && offset_of!(Ops, float_imm) == 104);
    assert!(offset_of!(Ops, group_base) == 144 && offset_of!(Ops, rewrite_after) == 168);
    assert!(offset_of!(Ops, store_output) == 176 && offset_of!(Ops, workgroup_id) == 184);
};

// SAFETY: mfv3d_shader_abi.c checks the LP64 records and publishes
// one immutable set of function pointers and intrinsic IDs.
unsafe extern "C" {
    safe static pectin_shader_ops: Ops;
}

// Stationary storage for Mesa's private builder, traversal and debug state.
// Only the native adapter initializes or accesses the contents.
#[repr(C)]
struct PassCursor([u64; 18]);

const _: () = assert!(size_of::<PassCursor>() == 144 && align_of::<PassCursor>() == 8);

// Checked against the generated Mesa 26.3.2 nir_num_opcodes. A fresh
// table belongs to one synchronous nir_lower_bit_size invocation.
const OPCODES: usize = 452;
type Names = [*const c_char; OPCODES];

#[repr(C)]
struct Widths {
    source: u8,
    target: [u8; OPCODES],
}

const _: () = {
    assert!(size_of::<Widths>() == 453 && align_of::<Widths>() == 1);
    assert!(offset_of!(Widths, source) == 0 && offset_of!(Widths, target) == 1);
};

// SAFETY: These declarations correspond to Mesa's nir.h, v3d_compiler.h
// and the generated-builder accessors in mfv3d_shader_abi.c. Unless noted,
// a pass borrows one valid exclusive shader and retains no caller storage.
unsafe extern "C" {
    fn nir_shader_clone(parent: *mut c_void, nir: *mut c_void) -> *mut c_void;
    fn v3d_optimize_nir(compiler: *mut c_void, nir: *mut c_void);
    fn pectin_nir_debug(nir: *mut c_void, dump: bool) -> u32;
    fn pectin_nir_stage(nir: *mut c_void) -> i32;
    fn nir_shader_replace(destination: *mut c_void, source: *mut c_void);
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
    fn pectin_shader_pass_begin(
        nir: Raw,
        cursor: *mut PassCursor,
        intrinsics: bool,
    ) -> *mut Builder;
    fn pectin_shader_pass_next(cursor: *mut PassCursor, changed: bool) -> Option<NonNull<c_void>>;
    fn pectin_nir_op_names(out: &mut MaybeUninit<Names>);
    fn pectin_nir_widen(nir: *mut c_void, widths: &Widths);
    fn pectin_half_conversion(
        instruction: *mut c_void,
        name: *mut *const c_char,
        components: *mut u32,
        bits: *mut u32,
        exact: *mut bool,
    ) -> *mut c_void;
    fn pectin_half_set_exact(alu: *mut c_void);
    fn pectin_nir_gather(nir: *mut c_void);
    fn pectin_nir_explicit(nir: *mut c_void) -> bool;
    fn pectin_nir_shared_types(nir: *mut c_void);
    fn pectin_nir_shared_io(nir: *mut c_void);
    fn pectin_nir_shared(nir: *mut c_void, variable: *mut bool, sizes: *mut u32) -> u32;
    fn pectin_nir_zero_shared(nir: *mut c_void, size: u32);
    fn pectin_nir_compute_values(nir: *mut c_void);
    fn pectin_nir_next_input(
        nir: *mut c_void,
        previous: *mut c_void,
        input: *mut Input,
    ) -> *mut c_void;
    fn pectin_half_info(
        value: Scalar,
        constant: *mut bool,
        inputs: *mut u32,
        bits: *mut u32,
    ) -> *const c_char;
    fn pectin_half_component(alu: *mut c_void, component: u32) -> Scalar;
    fn pectin_half_source(value: Scalar, index: u32) -> Scalar;
    fn pectin_half_next_use(
        alu: *mut c_void,
        previous: *mut *mut c_void,
        name: *mut *const c_char,
    ) -> *mut c_void;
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

// Borrowed for the read-only portion of mark_exact. Each iterator keeps
// its own opaque NIR source so recursion can resume at the next sibling.
struct Alu<'nir>(*mut c_void, PhantomData<&'nir Nir>);

impl Alu<'_> {
    fn uses(&self) -> impl Iterator<Item = (Alu<'_>, &'static [u8])> {
        let mut previous = null_mut();
        core::iter::from_fn(move || {
            let mut name = null();
            // SAFETY: The shader is unchanged during the walk. The cursor is
            // null or a source returned for this same live ALU instruction.
            let user = unsafe { pectin_half_next_use(self.0, &mut previous, &mut name) };
            if user.is_null() {
                return None;
            }
            // SAFETY: Mesa stores terminated names in its static opcode table.
            let op = unsafe { CStr::from_ptr(name) }.to_bytes();
            Some((Alu(user, PhantomData), op))
        })
    }

    // QuartzCore compares the widened result directly or through up to
    // three sign, saturate or move operations.
    fn compared(&self, depth: u8) -> bool {
        self.uses().any(|(user, op)| match op {
            b"flt" | b"fge" | b"feq" | b"fneu" | b"flt32" | b"fge32" | b"feq32" | b"fneu32" => true,
            b"fabs" | b"fneg" | b"fsat" | b"mov" if depth < 3 => user.compared(depth + 1),
            _ => false,
        })
    }
}

/// # Safety
/// The current instruction is exclusive and its operands and use lists
/// remain stable until this visit returns.
unsafe fn mark_exact(instruction: *mut c_void, compared: bool) -> bool {
    let (mut name, mut components, mut bits, mut exact) = (null(), 0, 0, false);
    // SAFETY: The accessor checks the NIR tag before reading any ALU fields.
    let alu = unsafe {
        pectin_half_conversion(
            instruction,
            &mut name,
            &mut components,
            &mut bits,
            &mut exact,
        )
    };
    if alu.is_null() || exact || bits != 32 {
        return false;
    }
    // SAFETY: Mesa's opcode table owns the immutable name.
    let op = unsafe { CStr::from_ptr(name) }.to_bytes();
    if !matches!(op, b"f2f16" | b"f2f16_rtne") && (compared || op != b"f2f16_rtz") {
        return false;
    }
    let convert = if compared {
        Alu(alu, PhantomData)
            .uses()
            .any(|(user, op)| op == b"f2f32" && user.compared(0))
    } else {
        (0..components).any(|i| {
            // SAFETY: All three conversion ops have a scalar source per component.
            !unsafe { already_half(pectin_half_component(alu, i), 0) }
        })
    };
    if convert {
        // SAFETY: The read-only walk is complete. Update just the valid
        // floating-point control bits of this live instruction.
        unsafe { pectin_half_set_exact(alu) };
    }
    convert
}

/// # Safety
/// The shader must remain exclusive. The visitor may insert instructions
/// or remove the current one, and must return whether it made changes.
/// It may only use the builder and instruction during that visit.
unsafe fn visit(shader: Raw, intrinsics: bool, mut visitor: impl FnMut(&mut Builder, Raw) -> bool) {
    let mut storage = MaybeUninit::<PassCursor>::uninit();
    let cursor = storage.as_mut_ptr();
    let mut changed = false;
    // SAFETY: Begin initializes this stationary cursor. Each visit finishes
    // before advancing and retains no instruction. The terminal advance
    // performs Mesa's pass cleanup exactly once, including a skipped pass.
    unsafe {
        let builder = pectin_shader_pass_begin(shader, cursor, intrinsics);
        while let Some(instruction) = pectin_shader_pass_next(cursor, changed) {
            changed = visitor(&mut *builder, instruction.as_ptr());
        }
    }
}

// Mesa lowers instructions while traversing the graph. Decide widths by
// immutable opcode name here, then let the native callback read each live
// instruction's current floating-point widths in Mesa's original order.
fn half_widths() -> Widths {
    let mut names = MaybeUninit::<Names>::uninit();
    // SAFETY: The adapter copies all entries from Mesa's static opcode table.
    // No graph or shader-specific state is consulted or retained.
    let names = unsafe {
        pectin_nir_op_names(&mut names);
        names.assume_init()
    };
    Widths {
        source: 16,
        target: names.map(|name| {
            // SAFETY: Each copied pointer names a terminated static opcode string.
            half_alu_width(unsafe { CStr::from_ptr(name) }.to_bytes())
        }),
    }
}

// Keep V3D 7.1's seven native operations plus moves and conversions.
fn half_alu_width(name: &[u8]) -> u8 {
    match name {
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

    fn outputs(&self) -> u64 {
        // SAFETY: Mesa initializes this shader's output mask before use.
        unsafe { (*self.raw().cast::<ShaderPrefix>()).outputs_written }
    }

    pub fn point_size(&self) -> bool {
        self.outputs() & (1 << 12) != 0
    }

    pub fn debug(&mut self, dump: bool) -> u32 {
        // SAFETY: The exclusive shader is valid for the optional flag update.
        unsafe { pectin_nir_debug(self.raw(), dump) }
    }

    pub fn serialize(&self) -> Option<Bytes> {
        // SAFETY: No pass mutates this shader during the synchronous borrow.
        unsafe { serialization::serialize(self.raw()) }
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
        // The existing shader supplies its static compiler options. Mesa
        // consumes the new root while retaining the original shader address.
        unsafe {
            let options = (*self.raw().cast::<ShaderPrefix>()).options;
            let source = serialization::deserialize(options, &bytes);
            nir_shader_replace(self.raw(), source);
        }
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
        // SAFETY: Each synchronous pass consumes its own traversal before
        // the next one starts. All operate on the same exclusive root.
        unsafe {
            pectin_nir_scalar(s);
            visit(s, false, |_, instruction| mark_exact(instruction, false));
            pectin_nir_widen(s, &half_widths());
            visit(s, false, |_, instruction| mark_exact(instruction, true));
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
            self.lower(Pass::GroupBase);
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
        self.lower(Pass::Samples(samples.msaa));
        self.stored(compiler, Self::render);
        let outputs = self.outputs();
        let key = targets.key(outputs, samples);
        if !samples.msaa && outputs & (1 << 3) != 0 {
            self.lower(Pass::SampleMask);
        }
        if samples.alpha_to_one && !key.alpha_to_one {
            self.lower(Pass::Alpha);
        }
        let clamp = targets.clamp_mask();
        if clamp != 0 {
            self.lower(Pass::Clamp(clamp));
        }
        key
    }

    pub fn predict(&self, key: &FragmentKey) -> Inputs {
        let mut result = Inputs {
            valid: false,
            n: 0,
            slots: [0; 64],
        };
        let mut vars = Array::<Input>::new();
        let mut previous = null_mut();
        loop {
            let mut input = MaybeUninit::uninit();
            // SAFETY: The immutable shader owns each cursor until this walk
            // ends. A null initial cursor starts at the first variable.
            previous = unsafe { pectin_nir_next_input(self.raw(), previous, input.as_mut_ptr()) };
            if previous.is_null() {
                break;
            }
            // SAFETY: A non-null cursor initializes all fields of the record.
            if !vars.push(unsafe { input.assume_init() }) {
                return result;
            }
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
}

mod geometry;
mod intrinsics;

#[cfg(native_prepared_test)]
mod prepared_test;
