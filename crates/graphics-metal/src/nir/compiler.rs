//! Synchronous Mesa compilation. No NIR definition survives compilation.
use super::{Ptr, Shader, Stage};
use core::marker::PhantomData;
use core::mem::{align_of, offset_of, size_of};
use core::ptr;
use std::io;

#[repr(C)]
#[derive(Default)]
struct Data {
    info: Ptr,
    words: *mut u64,
    bytes: u32,
    uniforms: u32,
    state: [u32; 16],
}

const _: () = {
    assert!(size_of::<Data>() == 88 && align_of::<Data>() == 8);
    assert!(offset_of!(Data, words) == 8 && offset_of!(Data, bytes) == 16);
    assert!(offset_of!(Data, uniforms) == 20 && offset_of!(Data, state) == 24);
};

pub(crate) struct Compiler<'a> {
    raw: Ptr,
    scope: PhantomData<&'a mut ()>,
}

pub(crate) struct Program {
    stage: Stage,
    data: Data,
}

// SAFETY: Signatures and Data's checked layout match native/fixed.c. Mesa
// accepts one shader at a time and transfers ownership of its outputs to us.
unsafe extern "C" {
    fn pectin_fixed_compile(compiler: Ptr, builder: Ptr, linked: Ptr, data: &mut Data);
    fn pectin_fixed_layout(compiler: Ptr, coord: &mut Data, vertex: &mut Data) -> bool;
    fn pectin_fixed_uniform(data: &Data, index: u32, value: &mut u32) -> u32;
    fn pectin_fixed_release(data: &mut Data);
    fn pectin_fixed_finish(compiler: Ptr);
}

impl Drop for Compiler<'_> {
    fn drop(&mut self) {
        // SAFETY: This is the sole owner of the initialized backend and
        // singleton reference. The native caller still owns the stack slot.
        unsafe { pectin_fixed_finish(self.raw) };
    }
}

impl Compiler<'_> {
    pub(crate) fn compile(
        &mut self,
        name: &str,
        shader: Shader,
        fragment: Option<&Program>,
    ) -> io::Result<Program> {
        let linked = match fragment {
            Some(program) => {
                assert!(program.stage == Stage::Fragment && shader.stage == Stage::Vertex);
                program.data.info
            }
            None => ptr::null_mut(),
        };
        let mut program = Program {
            stage: shader.stage,
            data: Data::default(),
        };
        // SAFETY: This consumes the unique shader and its attached builder. The
        // optional fragment metadata remains live for the synchronous link.
        unsafe { pectin_fixed_compile(self.raw, shader.builder, linked, &mut program.data) };
        let data = &program.data;
        if data.words.is_null()
            || data.info.is_null()
            || data.bytes == 0
            || !data.bytes.is_multiple_of(8)
        {
            return Err(io::Error::other(format!("Could not compile {name}")));
        }
        Ok(program)
    }

    pub(crate) fn layout(
        &mut self,
        name: &str,
        coord: &mut Program,
        vertex: &mut Program,
    ) -> io::Result<()> {
        assert!(coord.stage == Stage::Vertex && vertex.stage == Stage::Vertex);
        // SAFETY: Both unique outputs contain live Mesa vertex program metadata.
        if !unsafe { pectin_fixed_layout(self.raw, &mut coord.data, &mut vertex.data) } {
            return Err(io::Error::other(format!("No VPM layout for {name}")));
        }
        Ok(())
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // SAFETY: Each allocation was returned exactly once by v3d_compile.
        // The adapter accepts null members after a compilation failure.
        unsafe { pectin_fixed_release(&mut self.data) };
    }
}

impl Program {
    pub(crate) fn words(&self) -> &[u64] {
        // SAFETY: Successful compilation gives a nonempty, aligned array of
        // bytes/8 QPU words that stays live until this program is dropped.
        unsafe { std::slice::from_raw_parts(self.data.words, self.data.bytes as usize / 8) }
    }

    pub(crate) fn uniforms(&self) -> impl Iterator<Item = (u32, u32)> {
        (0..self.data.uniforms).map(|i| {
            let mut value = 0;
            // SAFETY: The index is bounded by the live Mesa uniform table count.
            let binding = unsafe { pectin_fixed_uniform(&self.data, i, &mut value) };
            (binding, value)
        })
    }

    pub(crate) fn state(&self) -> &[u32; 16] {
        &self.data.state
    }
}

/// # Safety
/// native/fixed.c lends the compiler storage until return and transfers
/// ownership of the backend and one GLSL type singleton reference.
// SAFETY: Unique host-tool entry point matching the declaration in native/fixed.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_fixed_programs(raw: Ptr) -> bool {
    let compiler = Compiler {
        raw,
        scope: PhantomData,
    };
    match crate::run(compiler) {
        Ok(()) => true,
        Err(error) => {
            eprintln!("{error}");
            false
        }
    }
}
