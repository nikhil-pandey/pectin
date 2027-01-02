//! Raw-memory sampling from graphics/compiler/mfcs_sample.h at 40c47d14.
//! Mesa 26.3.2 src/compiler/nir/{nir.h,nir_builder.h,nir_builder_opcodes_h.py}.
//! Copyright © 2014 Connor Abbott, © 2014-2015 Broadcom.
//! SPDX-License-Identifier: MIT. See third_party/licenses/mesa.txt.
use super::{Alu, Builder, Def, Pred, Ptr};
use core::marker::PhantomData;
use core::mem::{MaybeUninit, offset_of};
use core::ptr::NonNull;

#[repr(C, align(8))]
struct Definition {
    _opaque: [MaybeUninit<u8>; 16],
    index: MaybeUninit<u32>,
    components: u8,
    bits: u8,
}

const _: () = {
    assert!(size_of::<Definition>() == 24 && align_of::<Definition>() == 8);
    assert!(offset_of!(Definition, index) == 16);
    assert!(offset_of!(Definition, components) == 20 && offset_of!(Definition, bits) == 21);
};

impl Def<'_> {
    /// # Safety
    /// The operand must be null or a definition in the same retained shader.
    pub(crate) unsafe fn from_raw(value: Ptr) -> Option<Self> {
        NonNull::new(value).map(|value| Self(value, PhantomData))
    }

    pub(crate) fn raw(self) -> Ptr {
        self.0.as_ptr()
    }

    /// # Safety
    /// Keep the shader and the producer of this definition live.
    pub(crate) unsafe fn instruction(self) -> Ptr {
        // SAFETY: Mesa knows the enclosing instruction for this definition.
        unsafe { nir_def_instr_noninline(self).cast_mut().cast() }
    }

    /// # Safety
    /// Retain the definition in a graph indexed by nir_index_ssa_defs.
    #[cfg(all(native_pipeline_test, feature = "comparison"))]
    pub(crate) unsafe fn index(self) -> usize {
        // SAFETY: The caller indexed the graph after its final edit.
        unsafe { (*self.0.cast::<Definition>().as_ptr()).index.assume_init() as usize }
    }

    pub(crate) fn shape(self) -> (u8, u8) {
        let def = self.0.cast::<Definition>().as_ptr();
        // SAFETY: The shader keeps both fields initialized through emission.
        unsafe { ((*def).components, (*def).bits) }
    }
}

// SAFETY: The pinned Mesa header declares these operations. compiler_abi.c
// verifies the definition, instruction tags, opcode width and inline addresses.
unsafe extern "C" {
    safe fn abort() -> !;
    fn nir_def_instr_noninline(def: Def<'_>) -> *const u8;
    fn nir_build_alu1(b: Ptr, op: u32, x: Ptr) -> Ptr;
    fn nir_build_alu2(b: Ptr, op: u32, x: Ptr, y: Ptr) -> Ptr;
    fn nir_build_alu3(b: Ptr, op: u32, x: Ptr, y: Ptr, z: Ptr) -> Ptr;
    fn nir_build_alu4(b: Ptr, op: u32, x: Ptr, y: Ptr, z: Ptr, w: Ptr) -> Ptr;
    safe static pectin_sample_inline_channel:
        for<'a> unsafe extern "C" fn(Alu<'a>, Def<'a>, u32) -> Option<Def<'a>>;
    safe static pectin_sample_inline_trim_vector:
        for<'a> unsafe extern "C" fn(Alu<'a>, Def<'a>, u32) -> Option<Def<'a>>;
}

// These checks must survive builds with NDEBUG.
fn require(valid: bool) {
    if !valid {
        abort();
    }
}

// The generated builders for these operations forward each operand in order
// to nir_build_aluN. Keep integer and predicate handles distinct in Rust.
macro_rules! alu {
    ($build:ident, $($op:ident($($arg:ident: $ty:ty),*) -> $out:ident;)*) => {
        impl<'a> Alu<'a> {
            $(
                pub(crate) fn $op(self, $($arg: $ty),*) -> $out<'a> {
                    // SAFETY: The generated opcode is a static 32-bit value.
                    unsafe extern "C" {
                        #[link_name = concat!("pectin_sample_op_", stringify!($op))]
                        safe static OPCODE: u32;
                    }
                    // SAFETY: Every operand belongs to this builder's shader.
                    let result = unsafe { $build(self.nir, OPCODE, $($arg.0.as_ptr()),*) };
                    $out(NonNull::new(result).expect(concat!("Mesa returned null for ", stringify!($op))), PhantomData)
                }
            )*
        }
    };
}

alu! { nir_build_alu1,
    fabs(x: Def<'a>) -> Def;
    fneg(x: Def<'a>) -> Def;
    flog2(x: Def<'a>) -> Def;
    f2i32(x: Def<'a>) -> Def;
    f2u32(x: Def<'a>) -> Def;
    i2f32(x: Def<'a>) -> Def;
    u2f32(x: Def<'a>) -> Def;
    ffloor(x: Def<'a>) -> Def;
    fceil(x: Def<'a>) -> Def;
    fround_even(x: Def<'a>) -> Def;
    b2f32(x: Pred<'a>) -> Def;
    inot(x: Pred<'a>) -> Pred;
    mov(x: Def<'a>) -> Def;
    unpack_32_2x16_split_x(x: Def<'a>) -> Def;
    unpack_32_2x16_split_y(x: Def<'a>) -> Def;
    unpack_unorm_4x8(x: Def<'a>) -> Def;
    unpack_half_2x16(x: Def<'a>) -> Def;
    unpack_unorm_2x16(x: Def<'a>) -> Def;
    fsat(x: Def<'a>) -> Def;
    pack_unorm_4x8(x: Def<'a>) -> Def;
    pack_unorm_2x16(x: Def<'a>) -> Def;
    frcp(x: Def<'a>) -> Def;
}

alu! { nir_build_alu2,
    vec2(x: Def<'a>, y: Def<'a>) -> Def;
    pack_32_2x16_split(x: Def<'a>, y: Def<'a>) -> Def;
    iand(x: Pred<'a>, y: Pred<'a>) -> Pred;
    ior(x: Pred<'a>, y: Pred<'a>) -> Pred;
    fmin(x: Def<'a>, y: Def<'a>) -> Def;
    fmax(x: Def<'a>, y: Def<'a>) -> Def;
    fmul(x: Def<'a>, y: Def<'a>) -> Def;
    fdiv(x: Def<'a>, y: Def<'a>) -> Def;
    fadd(x: Def<'a>, y: Def<'a>) -> Def;
    fsub(x: Def<'a>, y: Def<'a>) -> Def;
    iadd(x: Def<'a>, y: Def<'a>) -> Def;
    isub(x: Def<'a>, y: Def<'a>) -> Def;
    imin(x: Def<'a>, y: Def<'a>) -> Def;
    imax(x: Def<'a>, y: Def<'a>) -> Def;
    umin(x: Def<'a>, y: Def<'a>) -> Def;
    umax(x: Def<'a>, y: Def<'a>) -> Def;
    irem(x: Def<'a>, y: Def<'a>) -> Def;
    flt(x: Def<'a>, y: Def<'a>) -> Pred;
    feq(x: Def<'a>, y: Def<'a>) -> Pred;
    fge(x: Def<'a>, y: Def<'a>) -> Pred;
    fneu(x: Def<'a>, y: Def<'a>) -> Pred;
    ige(x: Def<'a>, y: Def<'a>) -> Pred;
    ilt(x: Def<'a>, y: Def<'a>) -> Pred;
    imul(x: Def<'a>, y: Def<'a>) -> Def;
    ushr(x: Def<'a>, y: Def<'a>) -> Def;
    ixor(x: Def<'a>, y: Def<'a>) -> Def;
    bit_and(x: Def<'a>, y: Def<'a>) -> Def;
    bit_or(x: Def<'a>, y: Def<'a>) -> Def;
    ult(x: Def<'a>, y: Def<'a>) -> Pred;
    pack_half_2x16_split(x: Def<'a>, y: Def<'a>) -> Def;
    ishr(x: Def<'a>, y: Def<'a>) -> Def;
    unsigned_ge(x: Def<'a>, y: Def<'a>) -> Pred;
    udiv(x: Def<'a>, y: Def<'a>) -> Def;
}

alu! { nir_build_alu3,
    vec3(x: Def<'a>, y: Def<'a>, z: Def<'a>) -> Def;
    bcsel(p: Pred<'a>, x: Def<'a>, y: Def<'a>) -> Def;
    flrp(x: Def<'a>, y: Def<'a>, t: Def<'a>) -> Def;
}

alu! { nir_build_alu4,
    vec4(x: Def<'a>, y: Def<'a>, z: Def<'a>, w: Def<'a>) -> Def;
}

macro_rules! inline {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $out:ident;)*) => {
        impl<'a> Alu<'a> {
            $(
                pub(crate) fn $name(self, $($arg: $ty),*) -> $out<'a> {
                    // SAFETY: compiler_abi.c supplies the inline Mesa address.
                    unsafe extern "C" {
                        #[link_name = concat!("pectin_sample_inline_", stringify!($name))]
                        safe static BUILD: for<'a> unsafe extern "C" fn(Alu<'a>, $($ty),*) -> Option<$out<'a>>;
                    }
                    // SAFETY: All operands are scoped to this live shader.
                    unsafe { BUILD(self, $($arg),*) }
                        .expect(concat!("Mesa returned null for ", stringify!($name)))
                }
            )*
        }
    };
}

inline! {
    load_local_invocation_id() -> Def;
    load_global_invocation_id(bits: u32) -> Def;
    imm_float(value: f32) -> Def;
    imm_int(value: i32) -> Def;
    imm_bool(value: bool) -> Pred;
    ine_imm(x: Def<'a>, y: u64) -> Pred;
    imm_ivec2(x: i32, y: i32) -> Def;
    imm_ivec3(x: i32, y: i32, z: i32) -> Def;
    imm_ivec4(x: i32, y: i32, z: i32, w: i32) -> Def;
    imm_vec4(x: f32, y: f32, z: f32, w: f32) -> Def;
    imm_vec3(x: f32, y: f32, z: f32) -> Def;
    ddx(x: Def<'a>) -> Def;
    ddy(x: Def<'a>) -> Def;
    fdot(x: Def<'a>, y: Def<'a>) -> Def;
    fadd_imm(x: Def<'a>, y: f64) -> Def;
    fmul_imm(x: Def<'a>, y: f64) -> Def;
    iadd_imm(x: Def<'a>, y: u64) -> Def;
    imul_imm(x: Def<'a>, y: u64) -> Def;
    udiv_imm(x: Def<'a>, y: u64) -> Def;
    ishl_imm(x: Def<'a>, y: u32) -> Def;
    ige_imm(x: Def<'a>, y: u64) -> Pred;
    ilt_imm(x: Def<'a>, y: u64) -> Pred;
    ieq_imm(x: Def<'a>, y: u64) -> Pred;
    ult_imm(x: Def<'a>, y: u64) -> Pred;
    fge_imm(x: Def<'a>, y: f64) -> Pred;
    ushr_imm(x: Def<'a>, y: u32) -> Def;
    iand_imm(x: Def<'a>, y: u64) -> Def;
    umin_imm(x: Def<'a>, y: u64) -> Def;
    ubitfield_extract_imm(x: Def<'a>, offset: u32, bits: u32) -> Def;
    ibitfield_extract_imm(x: Def<'a>, offset: u32, bits: u32) -> Def;
    ishr_imm(x: Def<'a>, y: u32) -> Def;
    fsub_imm(x: f64, y: Def<'a>) -> Def;
    load_workgroup_id() -> Def;
    uge_imm(x: Def<'a>, y: u64) -> Pred;
    umod_imm(x: Def<'a>, y: u64) -> Def;
}

#[cfg(native_texture_test)]
inline! {
    ieq(x: Def<'a>, y: Def<'a>) -> Pred;
    i2i16(x: Def<'a>) -> Def;
    i2i32(x: Def<'a>) -> Def;
    u2u8(x: Def<'a>) -> Def;
}

#[cfg(any(native_coarsen_test, native_variant_test))]
inline! {
    load_workgroup_size() -> Def;
    load_num_workgroups() -> Def;
    load_subgroup_id() -> Def;
    load_num_subgroups() -> Def;
    u2u16(x: Def<'a>) -> Def;
}

macro_rules! convert {
    ($($name:ident),* $(,)?) => {
        impl<'a> Alu<'a> {
            $(
                pub(crate) fn $name(self, value: Def<'a>) -> Def<'a> {
                    // SAFETY: nir_format_convert.h declares a builder, a live
                    // source and the resulting definition in the same shader.
                    unsafe extern "C" {
                        #[link_name = concat!("nir_", stringify!($name))]
                        fn convert<'a>(b: Alu<'a>, value: Def<'a>) -> Option<Def<'a>>;
                    }
                    // SAFETY: The caller supplies a definition scoped to this builder.
                    unsafe { convert(self, value) }
                        .expect(concat!("Mesa returned null for ", stringify!($name)))
                }
            )*
        }
    };
}

convert! {
    format_unpack_r9g9b9e5,
    format_unpack_11f11f10f,
    format_srgb_to_linear,
    format_linear_to_srgb,
    format_pack_r9g9b9e5,
    format_pack_11f11f10f,
}

impl<'a> Pred<'a> {
    pub(crate) fn definition(self) -> Def<'a> {
        Def(self.0, PhantomData)
    }
}

impl<'a> Def<'a> {
    pub(crate) fn predicate(self) -> Pred<'a> {
        require(self.shape().1 == 1);
        Pred(self.0, PhantomData)
    }
}

impl<'a> Alu<'a> {
    pub(crate) fn undefined(self, count: u32, bits: u32) -> Def<'a> {
        // SAFETY: compiler_abi.c supplies the generated nir_undef address.
        unsafe extern "C" {
            safe static pectin_sample_inline_undef:
                for<'b> unsafe extern "C" fn(Alu<'b>, u32, u32) -> Option<Def<'b>>;
        }
        require(matches!(count, 1..=5 | 8 | 16) && matches!(bits, 1 | 8 | 16 | 32 | 64));
        // SAFETY: Both scalar width and component count are valid for NIR.
        unsafe { pectin_sample_inline_undef(self, count, bits) }.expect("undefined value")
    }

    pub(crate) fn select(self, test: Def<'a>, yes: Def<'a>, no: Def<'a>) -> Def<'a> {
        self.bcsel(test.predicate(), yes, no)
    }

    pub(crate) fn channel(self, value: Def<'a>, index: u32) -> Def<'a> {
        require(index < u32::from(value.shape().0));
        // SAFETY: The selected lane exists in this shader's definition.
        unsafe { pectin_sample_inline_channel(self, value, index) }
            .expect("Mesa returned null for channel")
    }

    pub(crate) fn trim(self, value: Def<'a>, count: u32) -> Def<'a> {
        require((1..=u32::from(value.shape().0)).contains(&count));
        // SAFETY: The source has at least the requested number of lanes.
        unsafe { pectin_sample_inline_trim_vector(self, value, count) }
            .expect("Mesa returned null for trim")
    }
}

impl<'a> Builder<'a> {
    pub(crate) fn is_zero(self, value: Def<'a>) -> bool {
        // SAFETY: Mesa retains the parent. Only a load_const has the flexible
        // constant payload. Read the low word of its first lane, as before.
        unsafe {
            let instr = nir_def_instr_noninline(value);
            *instr.add(24) == 5 && *instr.add(56).cast::<u32>() == 0
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct Tile {
    _reserved: i32,
    base: i32,
    component: u32,
}

#[repr(C)]
#[derive(Default)]
struct Ubo {
    _reserved: i32,
    access: u32,
    align_mul: u32,
    align_offset: u32,
    range_base: u32,
    range: u32,
}

#[repr(C)]
#[derive(Default)]
struct Ssbo {
    _reserved: i32,
    access: u32,
    align_mul: u32,
    align_offset: u32,
    offset_shift: u32,
}

#[repr(C)]
#[derive(Default)]
struct Store {
    _reserved: i32,
    write_mask: u32,
    access: u32,
    align_mul: u32,
    align_offset: u32,
    offset_shift: u32,
}

const _: () = {
    assert!(size_of::<Tile>() == 12 && align_of::<Tile>() == 4);
    assert!(offset_of!(Tile, _reserved) == 0 && offset_of!(Tile, base) == 4);
    assert!(offset_of!(Tile, component) == 8);
    assert!(size_of::<Ubo>() == 24 && align_of::<Ubo>() == 4);
    assert!(offset_of!(Ubo, _reserved) == 0 && offset_of!(Ubo, access) == 4);
    assert!(offset_of!(Ubo, align_mul) == 8 && offset_of!(Ubo, align_offset) == 12);
    assert!(offset_of!(Ubo, range_base) == 16 && offset_of!(Ubo, range) == 20);
    assert!(size_of::<Ssbo>() == 20 && align_of::<Ssbo>() == 4);
    assert!(offset_of!(Ssbo, _reserved) == 0 && offset_of!(Ssbo, access) == 4);
    assert!(offset_of!(Ssbo, align_mul) == 8 && offset_of!(Ssbo, align_offset) == 12);
    assert!(offset_of!(Ssbo, offset_shift) == 16);
    assert!(size_of::<Store>() == 24 && align_of::<Store>() == 4);
    assert!(offset_of!(Store, _reserved) == 0 && offset_of!(Store, write_mask) == 4);
    assert!(offset_of!(Store, access) == 8 && offset_of!(Store, align_mul) == 12);
    assert!(offset_of!(Store, align_offset) == 16 && offset_of!(Store, offset_shift) == 20);
};

// SAFETY: compiler_abi.c checks each by-value index record against the
// generated Mesa header and exports the inline function addresses.
unsafe extern "C" {
    safe static pectin_sample_tile:
        for<'a> unsafe extern "C" fn(Alu<'a>, u32, u32, Def<'a>, Tile) -> Option<Def<'a>>;
    safe static pectin_sample_inline_build_imm:
        for<'a> unsafe extern "C" fn(Alu<'a>, u32, u32, *const u64) -> Option<Def<'a>>;
    safe static pectin_sample_inline_vec:
        for<'a> unsafe extern "C" fn(Alu<'a>, *mut Option<Def<'a>>, u32) -> Option<Def<'a>>;
    safe static pectin_sample_inline_imm_floatN_t:
        for<'a> unsafe extern "C" fn(Alu<'a>, f64, u32) -> Option<Def<'a>>;
    safe static pectin_sample_inline_imm_intN_t:
        for<'a> unsafe extern "C" fn(Alu<'a>, u64, u32) -> Option<Def<'a>>;
    pub(super) safe static pectin_sample_inline_intrinsic_access: unsafe extern "C" fn(Ptr) -> u32;
    safe static pectin_sample_inline_intrinsic_range_base: unsafe extern "C" fn(Ptr) -> u32;
    safe static pectin_sample_inline_intrinsic_range: unsafe extern "C" fn(Ptr) -> u32;
    safe static pectin_sample_ubo:
        for<'a> unsafe extern "C" fn(Alu<'a>, u32, u32, Def<'a>, Def<'a>, Ubo) -> Option<Def<'a>>;
    safe static pectin_sample_ssbo:
        for<'a> unsafe extern "C" fn(Alu<'a>, u32, u32, Def<'a>, Def<'a>, Ssbo) -> Option<Def<'a>>;
    safe static pectin_sample_inline_u2u8:
        for<'a> unsafe extern "C" fn(Alu<'a>, Def<'a>) -> Option<Def<'a>>;
    safe static pectin_sample_inline_u2u16:
        for<'a> unsafe extern "C" fn(Alu<'a>, Def<'a>) -> Option<Def<'a>>;
    safe static pectin_sample_store:
        for<'a> unsafe extern "C" fn(Alu<'a>, Def<'a>, Def<'a>, Def<'a>, Store) -> Ptr;
}

const PARAMETER_UBO: i32 = 31;

impl<'a> Alu<'a> {
    pub(crate) fn tile_word(self, target: Def<'a>) -> Def<'a> {
        self.tile_component(target, 0)
    }

    pub(crate) fn tile_component(self, target: Def<'a>, component: u32) -> Def<'a> {
        require(target.shape() == (1, 32) && component < 4);
        let indices = Tile {
            component,
            ..Tile::default()
        };
        // SAFETY: Each selected tile component yields one 32-bit scalar.
        unsafe { pectin_sample_tile(self, 1, 32, target, indices) }
            .expect("Mesa returned null for tile load")
    }

    pub(crate) fn constants(self, constants: [[u8; 8]; 16], components: u8, bits: u8) -> Def<'a> {
        require((1..=16).contains(&components) && matches!(bits, 8 | 16 | 32 | 64));
        // Each Mesa nir_const_value is eight aligned bytes, even for narrow lanes.
        let words = constants.map(u64::from_ne_bytes);
        // SAFETY: Mesa copies the initialized prefix before returning.
        unsafe {
            pectin_sample_inline_build_imm(self, components.into(), bits.into(), words.as_ptr())
        }
        .expect("Mesa returned null for fragment constants")
    }

    pub(crate) fn vector(self, lanes: &mut [Option<Def<'a>>]) -> Def<'a> {
        require((1..=16).contains(&lanes.len()) && lanes.iter().all(Option::is_some));
        // SAFETY: The supplied prefix contains only live scalar definitions.
        unsafe { pectin_sample_inline_vec(self, lanes.as_mut_ptr(), lanes.len() as u32) }
            .expect("Mesa returned null for fragment vector")
    }

    pub(crate) fn float_lane(self, bits: u8) -> Def<'a> {
        require(matches!(bits, 16 | 32));
        // SAFETY: A recognized floating one always has half or single width.
        unsafe { pectin_sample_inline_imm_floatN_t(self, 1.0, bits.into()) }
            .expect("Mesa returned null for float lane")
    }

    pub(crate) fn integer_lane(self, one: bool, bits: u8) -> Def<'a> {
        require(matches!(bits, 8 | 16 | 32));
        // SAFETY: Both recognized integers fit any recorded field width.
        unsafe { pectin_sample_inline_imm_intN_t(self, one.into(), bits.into()) }
            .expect("Mesa returned null for integer lane")
    }

    /// # Safety
    /// Supply a linked UBO load in this shader. The selected lane and bit
    /// width must come from the load's live vector definition.
    pub(crate) unsafe fn load_lane(
        self,
        input: &super::lower::Inputs<'a>,
        lane: usize,
        bits: u8,
    ) -> Def<'a> {
        let bytes = u32::from(bits / 8);
        let address = self.iadd_imm(input.value(1), lane as u64 * u64::from(bytes));
        let load = input.raw();
        // SAFETY: All three generated indices exist for load_ubo. Keep
        // the original range and only reduce alignment to one lane.
        unsafe {
            let indices = Ubo {
                access: pectin_sample_inline_intrinsic_access(load),
                align_mul: bytes,
                range_base: pectin_sample_inline_intrinsic_range_base(load),
                range: pectin_sample_inline_intrinsic_range(load),
                ..Ubo::default()
            };
            pectin_sample_ubo(self, 1, bits.into(), input.value(0), address, indices)
        }
        .expect("Mesa returned null for specialized UBO component")
    }

    pub(super) fn ubo(
        self,
        words: u32,
        index: Def<'a>,
        address: Def<'a>,
        align_mul: u32,
        align_offset: u32,
    ) -> Def<'a> {
        let indices = Ubo {
            align_mul,
            align_offset,
            range: u32::MAX,
            ..Ubo::default()
        };
        // SAFETY: The callers use 1–4 words, power-of-two alignment and
        // offsets below that alignment. Both operands are live in this shader.
        unsafe { pectin_sample_ubo(self, words, 32, index, address, indices) }
            .expect("Mesa returned null for UBO load")
    }

    #[cfg(any(native_coarsen_test, native_variant_test))]
    pub(crate) fn fixture_ubo(
        self,
        words: u32,
        index: Def<'a>,
        address: Def<'a>,
        align_mul: u32,
    ) -> Def<'a> {
        // Placement probes deliberately extend across parameter boundaries.
        assert!((1..=16).contains(&words) && align_mul.is_power_of_two());
        let indices = Ubo {
            align_mul,
            range: 4 * words,
            ..Ubo::default()
        };
        // SAFETY: Keep the original finite range and full vector width.
        unsafe { pectin_sample_ubo(self, words, 32, index, address, indices) }
            .expect("Mesa returned null for fixture UBO load")
    }

    #[cfg(native_variant_test)]
    pub(crate) fn fixture_store(self, value: Def<'a>, index: Def<'a>, address: Def<'a>, mask: u32) {
        let indices = Store {
            write_mask: mask,
            align_mul: 4,
            ..Store::default()
        };
        // SAFETY: Store the live UBO value unchanged with the probe's word mask.
        unsafe { pectin_sample_store(self, value, index, address, indices) };
    }

    pub(super) fn ssbo(
        self,
        words: u32,
        index: Def<'a>,
        address: Def<'a>,
        align_mul: u32,
    ) -> Def<'a> {
        let indices = Ssbo {
            align_mul,
            ..Ssbo::default()
        };
        // SAFETY: The caller checks the width and matching power-of-two
        // alignment. Both operands belong to this shader.
        unsafe { pectin_sample_ssbo(self, words, 32, index, address, indices) }
            .expect("Mesa returned null for SSBO load")
    }

    pub(crate) fn parameter(self, offset: u32, words: u32) -> Def<'a> {
        assert!((1..=4).contains(&words));
        let index = self.imm_int(PARAMETER_UBO);
        let address = self.imm_int(offset as i32);
        self.ubo(words, index, address, 16, offset % 16)
    }

    pub(crate) fn mip_load(self, offset: Def<'a>) -> Def<'a> {
        self.ubo(4, self.imm_int(PARAMETER_UBO), offset, 16, 0)
    }
}

impl<'a> Builder<'a> {
    pub(crate) fn load(self, address: Def<'a>, words: u32) -> Def<'a> {
        assert!(matches!(words, 1 | 2 | 4));
        let index = self.texture_binding();
        if self.render {
            self.ubo(words, index, address, words * 4, 0)
        } else {
            self.ssbo(words, index, address, words * 4)
        }
    }

    pub(crate) fn store(self, index: Def<'a>, address: Def<'a>, value: Def<'a>, bytes: u32) {
        let words = (bytes / 4).max(1);
        require(bytes.is_power_of_two() && bytes <= 16 && words == u32::from(value.shape().0));
        let indices = Store {
            write_mask: (1 << words) - 1,
            align_mul: bytes,
            ..Store::default()
        };
        // SAFETY: All operands are in the same shader. Narrow only the
        // single-word sub-dword stores and keep every selected lane.
        unsafe {
            let value = match bytes {
                1 => pectin_sample_inline_u2u8(self.alu, value).unwrap_or_else(|| abort()),
                2 => pectin_sample_inline_u2u16(self.alu, value).unwrap_or_else(|| abort()),
                _ => value,
            };
            pectin_sample_store(self.alu, value, index, address, indices);
        }
    }
}
