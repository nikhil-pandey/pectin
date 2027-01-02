//! Translate the graphics runner's assembled AIR modules and inspect their Mesa instructions.
use super::{Def, texture::Input, with_glsl};
use crate::compiler::{Stage, Varyings};
use core::ffi::{CStr, c_char, c_int, c_void};
use core::marker::PhantomData;
use core::ptr::null_mut;
use std::{ffi::CString, fs::File, io::Read, vec, vec::Vec};

mod bits;
mod opencl;
mod read;

type Raw = *mut c_void;

// SAFETY: The Mesa passes operate on the exclusively owned shader. The
// air_math_abi.c accessors borrow its instructions until the next mutation.
unsafe extern "C" {
    fn ralloc_free(shader: Raw);
    fn nir_opt_constant_folding(shader: Raw) -> bool;
    fn nir_opt_algebraic(shader: Raw) -> bool;
    fn nir_opt_copy_prop(shader: Raw) -> bool;
    fn pectin_test_instructions(
        shader: Raw,
        textures: bool,
        out: *mut Raw,
        capacity: usize,
    ) -> usize;
    fn pectin_test_texture_op(texture: Raw) -> u32;
    fn pectin_test_texture_source(texture: Raw, input: Input) -> Raw;
    fn pectin_test_stored_value(store: Raw) -> Raw;
    fn pectin_test_constant(value: Def<'_>, component: u32, result: &mut u64) -> bool;
    fn pectin_test_buffer_access(store: Raw, address: &mut [u64; 5]) -> bool;
}

struct Shader(Raw);
struct Store<'a>(Raw, PhantomData<&'a Shader>);
struct Texture<'a>(Raw, PhantomData<&'a Shader>);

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

    fn instructions(&self, textures: bool, limit: Option<usize>) -> Result<Vec<Raw>, usize> {
        let capacity = limit.unwrap_or_else(|| {
            // SAFETY: A null output only counts nodes in the live shader.
            unsafe { pectin_test_instructions(self.0, textures, null_mut(), 0) }
        });
        let mut nodes = vec![null_mut(); capacity];
        // SAFETY: Mesa writes at most capacity pointers, preserving visit order.
        // The same shared borrow prevents mutation between counting and copying.
        let n = unsafe { pectin_test_instructions(self.0, textures, nodes.as_mut_ptr(), capacity) };
        if n > capacity {
            return Err(n);
        }
        nodes.truncate(n);
        Ok(nodes)
    }

    fn stores(&self, limit: usize) -> Result<Vec<Store<'_>>, usize> {
        Ok(self
            .instructions(false, Some(limit))?
            .into_iter()
            .map(|raw| Store(raw, PhantomData))
            .collect())
    }

    fn textures(&self) -> impl Iterator<Item = Texture<'_>> {
        self.instructions(true, None)
            .expect("unchanged Mesa instruction count")
            .into_iter()
            .map(|raw| Texture(raw, PhantomData))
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
        // SAFETY: Only a store_ssbo can create a Store. Its value belongs to this shader.
        let value = unsafe { pectin_test_stored_value(self.0) };
        Def(value, PhantomData)
    }

    fn buffer_access(&self) -> Option<[u64; 5]> {
        let mut address = [0; 5];
        // SAFETY: The adapter borrows the store and writes all five words on success.
        unsafe { pectin_test_buffer_access(self.0, &mut address) }.then_some(address)
    }
}

impl Texture<'_> {
    fn op(&self) -> u32 {
        // SAFETY: Only Mesa texture instructions create these handles.
        unsafe { pectin_test_texture_op(self.0) }
    }

    fn source_is(&self, input: Input, expected: &[u64]) -> bool {
        // SAFETY: Input discriminants match the Mesa source enum in air_math_abi.c.
        let source = unsafe { pectin_test_texture_source(self.0, input) };
        if source.is_null() {
            return false;
        }
        let value = Def(source, PhantomData);
        value.components() as usize == expected.len()
            && expected
                .iter()
                .enumerate()
                .all(|(i, &x)| constant(value, i as u32) == Some(x))
    }
}

fn constant(value: Def<'_>, component: u32) -> Option<u64> {
    assert!(component < value.components());
    let mut result = 0;
    // SAFETY: The component exists and the result slot remains writable.
    unsafe { pectin_test_constant(value, component, &mut result) }.then_some(result)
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
