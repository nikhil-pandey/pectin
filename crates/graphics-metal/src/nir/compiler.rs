//! Synchronous Mesa compilation. No NIR definition survives compilation.
//! Adapted from graphics/metal/shaders/compile.cpp at fa7c578.
use super::{Ptr, Shader, Stage};
use core::ffi::c_void;
use core::marker::PhantomData;
use core::mem::{align_of, offset_of, size_of};
use core::ptr;
use std::io;

#[repr(C)]
struct Key {
    linked: Ptr,
    stage: Stage,
    id: i32,
    cbufs: u8,
    swap_rb: u8,
    last_geometry: bool,
    coord: bool,
    logicop: u32,
}

impl Key {
    fn new(stage: Stage, fragment: Option<&Program>) -> Self {
        let linked = match fragment {
            Some(program) => {
                assert!(program.stage == Stage::Fragment && stage == Stage::Vertex);
                program.data.info
            }
            None => ptr::null_mut(),
        };
        const PIPE_LOGICOP_COPY: u32 = 12;
        let color = u8::from(stage == Stage::Fragment);
        Self {
            linked,
            stage,
            // Only the render vertex shader exports the fragment inputs.
            id: if fragment.is_some() { 2 } else { 1 },
            cbufs: color,
            swap_rb: color,
            last_geometry: stage == Stage::Vertex,
            coord: stage == Stage::Vertex && fragment.is_none(),
            logicop: PIPE_LOGICOP_COPY,
        }
    }
}

#[repr(C)]
#[derive(Default)]
struct Data {
    info: Ptr,
    words: *mut u64,
    kinds: *const u32,
    values: *const u32,
    bytes: u32,
    uniforms: u32,
    state: [u32; 16],
    separate_segments: bool,
}

const _: () = {
    assert!(size_of::<Key>() == 24 && align_of::<Key>() == 8);
    assert!(offset_of!(Key, stage) == 8 && offset_of!(Key, id) == 12);
    assert!(offset_of!(Key, cbufs) == 16 && offset_of!(Key, coord) == 19);
    assert!(offset_of!(Key, logicop) == 20);
    assert!(size_of::<Data>() == 112 && align_of::<Data>() == 8);
    assert!(offset_of!(Data, words) == 8 && offset_of!(Data, kinds) == 16);
    assert!(offset_of!(Data, values) == 24 && offset_of!(Data, bytes) == 32);
    assert!(offset_of!(Data, uniforms) == 36 && offset_of!(Data, state) == 40);
    assert!(offset_of!(Data, separate_segments) == 104);
};

pub(crate) struct Compiler<'a> {
    device: Ptr,
    backend: *const c_void,
    scope: PhantomData<&'a mut ()>,
}

pub(crate) struct Program {
    stage: Stage,
    data: Data,
}

// SAFETY: native/fixed.c checks the layouts for the two adapter calls.
// The remaining signatures match glsl_types.h, v3d_compiler.h, ralloc.h
// and stdlib.h. Mesa transfers the words and program metadata separately.
unsafe extern "C" {
    fn glsl_type_singleton_init_or_ref();
    fn glsl_type_singleton_decref();
    fn v3d_compiler_init(device: *const c_void, inline_buffers: u32) -> *const c_void;
    fn v3d_compiler_free(backend: *const c_void);
    fn pectin_fixed_compile(backend: *const c_void, builder: Ptr, key: &Key, data: &mut Data);
    fn pectin_fixed_layout(device: Ptr, coord: &mut Data, vertex: &mut Data) -> bool;
    fn free(ptr: Ptr);
    fn ralloc_free(ptr: Ptr);
}

impl Drop for Compiler<'_> {
    fn drop(&mut self) {
        // SAFETY: The compiler and the singleton reference belong to this
        // invocation. The native device remains live until we return to main.
        unsafe {
            v3d_compiler_free(self.backend);
            glsl_type_singleton_decref();
        }
    }
}

impl Compiler<'_> {
    pub(crate) fn compile(
        &mut self,
        name: &str,
        shader: Shader,
        fragment: Option<&Program>,
    ) -> io::Result<Program> {
        let key = Key::new(shader.stage, fragment);
        let mut program = Program {
            stage: shader.stage,
            data: Data::default(),
        };
        // The default As and Ve are one until VPM layout replaces them for
        // the coordinate and vertex programs.
        program.data.state[4] = 1;
        program.data.state[5] = 1;
        // SAFETY: This consumes the unique shader and its attached builder.
        // The key matches the shader stage, and the optional fragment
        // metadata remains live throughout the synchronous link.
        unsafe { pectin_fixed_compile(self.backend, shader.builder, &key, &mut program.data) };
        let data = &program.data;
        if data.words.is_null()
            || data.info.is_null()
            || data.bytes == 0
            || !data.bytes.is_multiple_of(8)
            || (data.uniforms != 0 && (data.kinds.is_null() || data.values.is_null()))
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
        if !unsafe { pectin_fixed_layout(self.device, &mut coord.data, &mut vertex.data) } {
            return Err(io::Error::other(format!("No VPM layout for {name}")));
        }
        for program in [coord, vertex] {
            if !program.data.separate_segments {
                // A shared VPM segment has no separate input allocation.
                program.data.state[2] = 0;
            }
        }
        Ok(())
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // SAFETY: The QPU words belong to malloc and the metadata, including
        // both uniform arrays, belongs to ralloc. Both accept null on failure.
        unsafe {
            free(self.data.words.cast());
            ralloc_free(self.data.info);
        }
    }
}

impl Program {
    pub(crate) fn words(&self) -> &[u64] {
        // SAFETY: Successful compilation gives a nonempty, aligned array of
        // bytes/8 QPU words that stays live until this program is dropped.
        unsafe { std::slice::from_raw_parts(self.data.words, self.data.bytes as usize / 8) }
    }

    pub(crate) fn mesa_uniforms(&self) -> impl Iterator<Item = (u32, u32)> {
        (0..self.data.uniforms as usize).map(|i| {
            // SAFETY: Both arrays belong to the live program metadata and
            // contain the reported number of entries. Empty tables are skipped.
            unsafe { (*self.data.kinds.add(i), *self.data.values.add(i)) }
        })
    }

    pub(crate) fn state(&self) -> &[u32; 16] {
        &self.data.state
    }
}

/// # Safety
/// The native entry lends one initialized v3d_device_info for the whole call.
// SAFETY: Unique host-tool entry point matching the declaration in native/fixed.c.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_fixed_programs(device: Ptr) -> bool {
    // SAFETY: Initialization is single-threaded. The backend borrows this
    // device until Compiler is dropped before returning to the native entry.
    let backend = unsafe {
        glsl_type_singleton_init_or_ref();
        v3d_compiler_init(device, 4)
    };
    if backend.is_null() {
        return false;
    }
    let compiler = Compiler {
        device,
        backend,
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
