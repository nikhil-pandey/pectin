//! Lifetime-bound access to the translator's private arrays, memory builders
//! and AIR addresses. The builder owns every dereference and definition.

use super::{Builder, Def, pointer::RawAddress};
use crate::air2nir::pointer::memory::{self, Memory, Source};
use crate::llvm::pointer::PrivateVariable;
use core::ffi::{CStr, c_char, c_void};
use core::marker::PhantomData;
use core::ptr::{null, null_mut};

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct PrivateArray<'a>(PrivateVariable, PhantomData<fn(&'a ()) -> &'a ()>);

#[repr(transparent)]
#[derive(Clone, Copy)]
pub(crate) struct Word<'a>(*mut c_void, PhantomData<fn(&'a ()) -> &'a ()>);

fn valid(width: u32, bits: u32, align: u32) -> bool {
    matches!(width, 1..=5 | 8 | 16) && matches!(bits, 8 | 16 | 32 | 64) && align.is_power_of_two()
}

builders! {
    "pectin_nir_math_";
    private_word(array: PrivateArray<'a>, offset: Def<'a>) -> Word;
    load_word(word: Word<'a>) -> Def;
    channels(value: Def<'a>, mask: u32) -> Def if
        mask != 0 && mask >> value.components() == 0 && mask.count_ones() <= 4;
    pack_64_2x32_split(x: Def<'a>, y: Def<'a>) -> Def if x.bits() == 32 && y.bits() == 32;
    load_ubo(index: Def<'a>, off: Def<'a>, n: u32, bits: u32, align: u32) -> Def if valid(n, bits, align);
    load_ssbo(index: Def<'a>, off: Def<'a>, n: u32, bits: u32, align: u32) -> Def if valid(n, bits, align);
    load_shared(off: Def<'a>, n: u32, bits: u32, align: u32) -> Def if valid(n, bits, align);
    load_global(addr: Def<'a>, n: u32, bits: u32, align: u32) -> Def if
        valid(n, bits, align) || (bits == 1 && valid(n, 8, align));
}

// SAFETY: Matches air_math_abi.c. Definitions and dereferences are borrowed
// synchronously, and each store appends an instruction in the same shader.
unsafe extern "C" {
    fn pectin_nir_compute(b: Builder<'_>) -> bool;
    fn pectin_nir_store_word<'a>(b: Builder<'a>, word: Word<'a>, value: Def<'a>);
    fn pectin_nir_store_ssbo<'a>(
        b: Builder<'a>,
        value: Def<'a>,
        slot: Def<'a>,
        off: Def<'a>,
        align: u32,
    );
    fn pectin_nir_store_shared<'a>(b: Builder<'a>, value: Def<'a>, off: Def<'a>, align: u32);
    fn pectin_nir_store_global<'a>(b: Builder<'a>, value: Def<'a>, addr: Def<'a>, align: u32);
}

impl<'a> Builder<'a> {
    pub(crate) fn compute(self) -> bool {
        // SAFETY: The builder keeps its shader and stage live.
        unsafe { pectin_nir_compute(self) }
    }

    pub(crate) fn store_word(self, word: Word<'a>, value: Def<'a>) {
        assert!(value.bits() == 32 && value.components() == 1);
        // SAFETY: The dereference names a uint in this shader's private array.
        unsafe { pectin_nir_store_word(self, word, value) }
    }

    pub(crate) fn store_ssbo(self, value: Def<'a>, slot: Def<'a>, off: Def<'a>, align: u32) {
        assert!(valid(value.components(), value.bits(), align));
        // SAFETY: Same-shader operands, supported write mask and alignment.
        unsafe { pectin_nir_store_ssbo(self, value, slot, off, align) }
    }

    pub(crate) fn store_shared(self, value: Def<'a>, off: Def<'a>, align: u32) {
        assert!(valid(value.components(), value.bits(), align));
        // SAFETY: Same-shader operands, supported write mask and alignment.
        unsafe { pectin_nir_store_shared(self, value, off, align) }
    }

    pub(crate) fn store_global(self, value: Def<'a>, addr: Def<'a>, align: u32) {
        assert!(valid(value.components(), value.bits(), align));
        // SAFETY: Same-shader operands, supported write mask and alignment.
        unsafe { pectin_nir_store_global(self, value, addr, align) }
    }
}

/// # Safety
/// Any non-null private identity must be a live function-local uint array
/// from the shader of the corresponding address, for the entire borrow.
pub(super) unsafe fn decode<'a>(raw: RawAddress<'a>) -> Memory<'a> {
    let address = raw.decode();
    let private = address.root.private;
    let array =
        (private != PrivateVariable::default()).then_some(PrivateArray(private, PhantomData));
    Memory { address, array }
}

/// # Safety
/// Supply an exclusive builder and an address from its shader. Memory
/// pointers carry a scalar byte offset, selected buffers a selector, and
/// nullable pointers a one-bit predicate. Private identities must satisfy
/// decode. A non-null displacement is a scalar definition in this shader.
/// The alignment is zero or a power of two.
// SAFETY: Sole definition of mf_air_load in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_load<'a>(
    b: Builder<'a>,
    raw: RawAddress<'a>,
    n: u32,
    bits: u32,
    align: u32,
    bytes: Def<'a>,
) -> *mut c_void {
    // SAFETY: The caller supplies the matching shader-owned private array.
    let source = unsafe { decode(raw) };
    let bytes = (!bytes.0.is_null()).then_some(bytes);
    source
        .load(b, n, bits, align, bytes)
        .map_or(null_mut(), |v| v.0)
}

fn report(result: Result<bool, &'static CStr>, writes_addresses: &mut bool) -> *const c_char {
    match result {
        Ok(written) => {
            *writes_addresses |= written;
            null()
        }
        Err(err) => err.as_ptr(),
    }
}

/// # Safety
/// The builder, address, alignment and displacement follow mf_air_load.
/// The value is a live definition in this shader. The caller lends an
/// initialized, exclusive writes_addresses field for the duration.
// SAFETY: Sole definition of mf_air_store in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_store<'a>(
    b: Builder<'a>,
    raw: RawAddress<'a>,
    value: Def<'a>,
    align: u32,
    bytes: Def<'a>,
    split64: bool,
    writes_addresses: &mut bool,
) -> *const c_char {
    // SAFETY: The caller supplies the matching shader-owned private array.
    let dest = unsafe { decode(raw) };
    let bytes = (!bytes.0.is_null()).then_some(bytes);
    report(
        dest.store(b, value, align, bytes, split64),
        writes_addresses,
    )
}

/// # Safety
/// The builder, both addresses and output flag follow mf_air_store.
/// A non-null byte is a live scalar i8 for memset, with the unused source
/// zeroed. Otherwise src is a memory or null pointer. The caller checks
/// the constant length against MEM_INTRINSIC_MAX_BYTES.
// SAFETY: Sole definition of mf_air_transfer in air_lower.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mf_air_transfer<'a>(
    b: Builder<'a>,
    dst: RawAddress<'a>,
    src: RawAddress<'a>,
    byte: Def<'a>,
    moving: bool,
    len: u32,
    align: u32,
    writes_addresses: &mut bool,
) -> *const c_char {
    // SAFETY: Source and destination are borrowed from the same shader.
    let (dst, src) = unsafe { (decode(dst), decode(src)) };
    let source = if !byte.0.is_null() {
        Source::Fill(byte)
    } else if moving {
        Source::Move(src)
    } else {
        Source::Copy(src)
    };
    report(
        memory::transfer(b, dst, source, len, align),
        writes_addresses,
    )
}
