//! Synchronous Mesa compilation. No NIR definition survives compilation.
//! Adapted from graphics/metal/shaders/compile.cpp at fa7c578 and native/fixed.c
//! at 34d96eee.
mod layout;

use super::{Ptr, Shader, Stage};
use core::ffi::{c_char, c_int, c_void};
use core::marker::PhantomData;
use core::ptr;
use layout::{DeviceInfo, ProgramData, Vpm};
use std::io;

pub(crate) struct Compiler<'a> {
    device: *mut DeviceInfo,
    backend: *const c_void,
    scope: PhantomData<&'a mut DeviceInfo>,
}

pub(crate) struct Program {
    stage: Stage,
    info: *mut ProgramData,
    words: *mut u64,
    bytes: u32,
    state: [u32; 16],
}

// SAFETY: native/fixed.c checks the Mesa records, binds the entrypoint
// accessor and invokes the NIR_PASS macros. The remaining functions match
// glsl_types.h, v3d_compiler.h, nir.h, ralloc.h, stdio.h and stdlib.h.
unsafe extern "C" {
    fn glsl_type_singleton_init_or_ref();
    fn glsl_type_singleton_decref();
    fn v3d_compiler_init(device: *const DeviceInfo, inline_buffers: u32) -> *const c_void;
    fn v3d_compiler_free(backend: *const c_void);
    fn pectin_recipe_lower(shader: Ptr, fragment: bool);
    safe static pectin_recipe_shader_get_entrypoint: unsafe extern "C" fn(*const c_void) -> Ptr;
    fn nir_shader_gather_info(shader: Ptr, entry: Ptr);
    fn v3d_compile(
        compiler: *const c_void,
        key: Ptr,
        output: *mut *mut ProgramData,
        shader: Ptr,
        log: unsafe extern "C" fn(*const c_char, Ptr),
        data: Ptr,
        program_id: c_int,
        variant_id: c_int,
        bytes: *mut u32,
    ) -> *mut u64;
    fn v3d_compute_vpm_config(
        device: *mut DeviceInfo,
        coordinate: *mut ProgramData,
        vertex: *mut ProgramData,
        geometry_bin: Ptr,
        geometry: Ptr,
        bin: *mut Vpm,
        render: *mut Vpm,
    ) -> bool;
    fn free(ptr: Ptr);
    fn ralloc_free(ptr: Ptr);
    #[cfg_attr(target_vendor = "apple", link_name = "__stderrp")]
    static mut stderr: Ptr;
    fn fprintf(stream: Ptr, format: *const c_char, ...) -> c_int;
}

/// # Safety
/// Mesa supplies a terminated string while the compiler is live.
unsafe extern "C" fn log_message(message: *const c_char, _: Ptr) {
    // SAFETY: The host retains stderr and the one argument matches %s.
    unsafe { fprintf(stderr, c"%s\n".as_ptr(), message) };
}

impl Drop for Compiler<'_> {
    fn drop(&mut self) {
        // SAFETY: The compiler and the singleton reference belong to this
        // invocation. The borrowed device remains live through teardown.
        unsafe {
            v3d_compiler_free(self.backend);
            glsl_type_singleton_decref();
        }
    }
}

impl<'a> Compiler<'a> {
    fn new(device: &'a mut DeviceInfo) -> Option<Self> {
        let device = ptr::from_mut(device);
        // SAFETY: Initialization is single-threaded. The compiler retains
        // the device address until it is released at the end of the build.
        let backend = unsafe {
            glsl_type_singleton_init_or_ref();
            v3d_compiler_init(device, 4)
        };
        if backend.is_null() {
            return None;
        }
        Some(Self {
            device,
            backend,
            scope: PhantomData,
        })
    }

    pub(crate) fn compile(
        &mut self,
        name: &str,
        shader: Shader,
        fragment: Option<&Program>,
    ) -> io::Result<Program> {
        // Only the render vertex shader exports the fragment inputs.
        let id = if fragment.is_some() { 2 } else { 1 };
        let mut info = ptr::null_mut();
        let mut bytes = 0;
        let words = layout::with_key(shader.stage, fragment, |key| {
            // SAFETY: This consumes the private shader and attached builder.
            // The key matches the stage and is exclusive throughout the
            // synchronous compile. The compiler transfers both allocations.
            unsafe {
                pectin_recipe_lower(shader.root, shader.stage == Stage::Fragment);
                nir_shader_gather_info(
                    shader.root,
                    pectin_recipe_shader_get_entrypoint(shader.root),
                );
                let words = v3d_compile(
                    self.backend,
                    key,
                    &mut info,
                    shader.root,
                    log_message,
                    ptr::null_mut(),
                    id,
                    0,
                    &mut bytes,
                );
                ralloc_free(shader.root);
                words
            }
        });
        let mut program = Program {
            stage: shader.stage,
            info,
            words,
            bytes,
            state: [0; 16],
        };
        // SAFETY: The common metadata prefix is readable after success.
        // The owning program cleans up both pointers on partial failure.
        let valid = !words.is_null()
            && !info.is_null()
            && bytes != 0
            && bytes.is_multiple_of(8)
            && unsafe {
                (*info).uniforms == 0 || (!(*info).kinds.is_null() && !(*info).values.is_null())
            };
        if !valid {
            return Err(io::Error::other(format!("Could not compile {name}")));
        }
        // SAFETY: This stage owns the complete metadata returned above.
        unsafe { program.read_state() };
        Ok(program)
    }

    pub(crate) fn layout(
        &mut self,
        name: &str,
        coord: &mut Program,
        vertex: &mut Program,
    ) -> io::Result<()> {
        assert!(coord.stage == Stage::Vertex && vertex.stage == Stage::Vertex);
        let mut bin = Vpm::default();
        let mut render = Vpm::default();
        // SAFETY: Both unique outputs contain live vertex metadata. The
        // fixed pipelines have no geometry stage. Mesa fills disjoint records.
        if !unsafe {
            v3d_compute_vpm_config(
                self.device,
                coord.info,
                vertex.info,
                ptr::null_mut(),
                ptr::null_mut(),
                &mut bin,
                &mut render,
            )
        } {
            return Err(io::Error::other(format!("No VPM layout for {name}")));
        }
        // SAFETY: The two records belong to these same live programs.
        unsafe {
            coord.vertex_state(bin);
            vertex.vertex_state(render);
        }
        Ok(())
    }
}

impl Drop for Program {
    fn drop(&mut self) {
        // SAFETY: The QPU words belong to malloc and the metadata, including
        // both uniform arrays, belongs to ralloc. Both accept null on failure.
        unsafe {
            free(self.words.cast());
            ralloc_free(self.info.cast());
        }
    }
}

impl Program {
    pub(crate) fn words(&self) -> &[u64] {
        // SAFETY: Successful compilation gives a nonempty, aligned array of
        // bytes/8 QPU words that stays live until this program is dropped.
        unsafe { std::slice::from_raw_parts(self.words, self.bytes as usize / 8) }
    }

    pub(crate) fn mesa_uniforms(&self) -> impl Iterator<Item = (u32, u32)> {
        // SAFETY: Every successful stage owns a live, checked common prefix.
        let info = unsafe { &*self.info };
        (0..info.uniforms as usize).map(|i| {
            // SAFETY: Both arrays belong to the live program metadata and
            // contain the reported number of entries. Empty tables are skipped.
            unsafe { (*info.kinds.add(i), *info.values.add(i)) }
        })
    }

    pub(crate) fn state(&self) -> &[u32; 16] {
        &self.state
    }
}

// SAFETY: The fixed compiler archive supplies the tool's only entry point.
// A Rust test harness supplies its own main.
#[cfg_attr(not(test), unsafe(export_name = "main"))]
#[cfg_attr(test, expect(dead_code, reason = "the test harness supplies main"))]
extern "C" fn compile_fixed() -> c_int {
    let mut device = DeviceInfo::fixed();
    let Some(compiler) = Compiler::new(&mut device) else {
        return 1;
    };
    match crate::run(compiler) {
        Ok(()) => 0,
        Err(error) => {
            eprintln!("{error}");
            1
        }
    }
}
