//! Translate the graphics runner's assembled AIR modules and inspect their Mesa instructions.
use super::{
    Def,
    instruction::{
        instructions,
        probe::{
            Intrinsic, intrinsic, pectin_air_load_ssbo, pectin_air_load_ubo, pectin_air_store_ssbo,
            source,
        },
    },
    offset::Scalar,
    texture::{Input, TextureInstruction},
    with_glsl,
};
use crate::compiler::{Stage, Varyings};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::marker::PhantomData;
use core::ptr::null_mut;
use std::{ffi::CString, fs::File, io::Read, vec::Vec};

mod bits;
mod opencl;
mod read;

type Raw = *mut c_void;

// SAFETY: The Mesa passes operate on the exclusively owned shader.
unsafe extern "C" {
    fn ralloc_free(shader: Raw);
    fn nir_opt_constant_folding(shader: Raw) -> bool;
    fn nir_opt_algebraic(shader: Raw) -> bool;
    fn nir_opt_copy_prop(shader: Raw) -> bool;
}

struct Shader(Raw);
struct Store<'a>(*mut Intrinsic, PhantomData<&'a Shader>);
struct Texture<'a>(*mut TextureInstruction, PhantomData<&'a Shader>);

impl Shader {
    fn translate(bc: &[u8], name: &str, opencl: bool, varyings: &mut Varyings) -> Option<Self> {
        let entry = CString::new(name).expect("AIR fixture entry");
        let mut error = [0; 256];
        // SAFETY: The offline options ignore the device. The entry name,
        // bitcode and exclusive outputs remain live until translation returns.
        let (root, _) = unsafe {
            Stage::translate_module(null_mut(), bc, &entry, opencl, varyings, &mut error)
        };
        if root.is_null() {
            let message = CStr::from_bytes_until_nul(&error).unwrap_or_default();
            std::eprintln!("{name}: {}", message.to_string_lossy());
            return None;
        }
        Some(Self(root))
    }

    fn fold(&mut self) -> bool {
        // SAFETY: No instruction or definition borrow survives this mutation.
        unsafe { nir_opt_constant_folding(self.0) }
    }

    fn simplify(&mut self) {
        // Each iteration runs all three passes, even if an earlier pass changed the shader.
        loop {
            // SAFETY: Each pass borrows the shader exclusively until it returns.
            let progress =
                unsafe { self.fold() | nir_opt_algebraic(self.0) | nir_opt_copy_prop(self.0) };
            if !progress {
                break;
            }
        }
    }

    fn stores(&self, limit: usize) -> Result<Vec<Store<'_>>, usize> {
        let mut stores = Vec::with_capacity(limit);
        // SAFETY: This shared borrow freezes the shader while we collect
        // its SSBO stores in Mesa function, block and instruction order.
        unsafe {
            for raw in instructions(self.0) {
                if let Some(op) = intrinsic(raw)
                    && (*op).opcode == pectin_air_store_ssbo
                {
                    if stores.len() == limit {
                        return Err(limit + 1);
                    }
                    stores.push(Store(op, PhantomData));
                }
            }
        }
        Ok(stores)
    }

    fn textures(&self) -> impl Iterator<Item = Texture<'_>> {
        // SAFETY: This shader borrow keeps the instruction list stable.
        // Only a texture tag permits reading the texture record.
        unsafe {
            instructions(self.0)
                .filter_map(|raw| ((*raw).kind == 3).then_some(Texture(raw.cast(), PhantomData)))
        }
    }
}

impl Drop for Shader {
    fn drop(&mut self) {
        // SAFETY: Translation transferred this non-null shader to its sole owner.
        unsafe { ralloc_free(self.0) };
    }
}

impl<'a> Store<'a> {
    fn value(&self) -> Def<'a> {
        // SAFETY: The first operand of store_ssbo is the stored value.
        Def(unsafe { source(self.0, 0).value }, PhantomData)
    }

    fn buffer_access(&self) -> Option<[u64; 5]> {
        // SAFETY: Stores have value, buffer and byte offset sources.
        // Resolve the first stored component to a load with two address
        // operands in this shader. The component is its original swizzle.
        unsafe {
            let buffer = source(self.0, 1).constant()?;
            let offset = source(self.0, 2).constant()?;
            let from = Scalar::first(self.value()).resolved();
            let load = intrinsic(from.def.instruction().cast())?;
            if (*load).opcode != pectin_air_load_ubo && (*load).opcode != pectin_air_load_ssbo {
                return None;
            }
            Some([
                buffer,
                offset,
                source(load, 0).constant()?,
                source(load, 1).constant()?,
                u64::from(from.component),
            ])
        }
    }
}

impl Texture<'_> {
    fn op(&self) -> u32 {
        // SAFETY: Only Mesa texture instructions create these handles.
        unsafe { (*self.0).opcode }
    }

    fn source_is(&self, input: Input, expected: &[u64]) -> bool {
        // SAFETY: AIR and the compiler share this checked Mesa texture
        // layout. Inspect the first source matching the requested kind.
        let source = unsafe {
            let texture = &*self.0;
            (0..texture.source_count as usize)
                .map(|index| &*texture.sources.add(index))
                .find(|source| source.kind == input as u32)
        };
        let Some(source) = source.filter(|s| !s.value.is_null()) else {
            return false;
        };
        let value = Def(source.value, PhantomData);
        value.components() as usize == expected.len()
            && expected
                .iter()
                .enumerate()
                .all(|(i, &x)| constant(value, i as u32) == Some(x))
    }
}

fn constant(value: Def<'_>, component: u32) -> Option<u64> {
    assert!(component < value.components());
    Scalar {
        def: value,
        component,
    }
    .resolved()
    .constant()
}

fn bitcode(path: &str, bounded: bool) -> std::io::Result<Vec<u8>> {
    if !bounded {
        return std::fs::read(path);
    }
    let mut bytes = Vec::new();
    File::open(path)?.take(65536).read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn run(module: &[u8]) -> i32 {
    let (path, check): (&str, fn(&[u8]) -> i32) = match module {
        b"bits" => ("bits.bc", bits::check),
        b"read" => ("read.bc", read::check),
        b"opencl" => ("opencl.bc", opencl::check),
        _ => {
            std::eprintln!("expected bits, read or opencl");
            return 2;
        }
    };
    let bounded = module != b"bits";
    let Ok(bytes) = bitcode(path, bounded) else {
        std::eprintln!("cannot read {path}");
        return 1;
    };
    if bounded && !(1..65536).contains(&bytes.len()) {
        std::eprintln!("FAIL {path} length {}", bytes.len());
        return 1;
    }
    with_glsl(|| check(&bytes))
}

/// # Safety
/// The host supplies argc readable, terminated arguments until main returns.
// SAFETY: This archive provides the standalone module checker's only entry point.
#[unsafe(export_name = "main")]
unsafe extern "C" fn module_main(argc: c_int, argv: *const *const c_char) -> c_int {
    if argc != 2 {
        std::eprintln!("usage: module_test bits|read|opencl");
        return 2;
    }
    // SAFETY: argc includes the requested argument and its trailing NUL.
    let module = unsafe { CStr::from_ptr(*argv.add(1)) };
    run(module.to_bytes())
}
