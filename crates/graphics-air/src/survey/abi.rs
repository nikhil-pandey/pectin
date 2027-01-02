//! Borrow the command's offline V3D device, Mesa shaders and compiler logs.
#![allow(
    unsafe_code,
    reason = "Mesa transfers NIR ownership and writes diagnostics to FILE"
)]

use super::{COMPUTE, Constants, Info, VERTEX, Varyings};
use crate::compiler::Stage;
use core::ffi::{CStr, c_char, c_int, c_void};
use core::ptr::NonNull;
use pectin_graphics_v3d::diagnostic::{Context, Draw, Job, Pipeline, Surface};
use std::ffi::{CString, OsStr};
use std::os::unix::ffi::OsStrExt;
use std::path::Path;
use std::{io, slice, vec::Vec};

type Raw = *mut c_void;

// SAFETY: libc owns each FILE from fopen through fclose. The compiler and
// Mesa write to the same stream synchronously. The serializer in
// mfv3d_shader_abi.c returns a malloc buffer or null on failure.
unsafe extern "C" {
    fn fopen(path: *const c_char, mode: *const c_char) -> Raw;
    fn fwrite(bytes: *const u8, width: usize, count: usize, stream: Raw) -> usize;
    fn fclose(stream: Raw) -> c_int;
    fn free(ptr: Raw);
    fn ralloc_free(shader: Raw);
    fn nir_print_shader(shader: Raw, stream: Raw);
    fn pectin_nir_serialize(shader: Raw, len: &mut usize) -> Raw;
    fn pectin_air_survey_output(
        dev: Raw,
        stage: i32,
        name: *const c_char,
        output: *const c_char,
        location: u32,
        value: &[f32; 4],
    ) -> Raw;
}

pub(super) struct Log(NonNull<c_void>);

impl Log {
    pub fn create(path: &Path) -> io::Result<Self> {
        let name = CString::new(path.as_os_str().as_bytes())?;
        // SAFETY: Both paths and modes are terminated for this call.
        NonNull::new(unsafe { fopen(name.as_ptr(), c"w".as_ptr()) })
            .map(Self)
            .ok_or_else(io::Error::last_os_error)
    }

    pub fn append(&self, bytes: &[u8]) {
        // SAFETY: The stream is open and the byte slice remains readable.
        unsafe { fwrite(bytes.as_ptr(), 1, bytes.len(), self.0.as_ptr()) };
    }

    pub fn disassemble(&self, pipe: &Pipeline<'_>, index: usize) {
        // SAFETY: This pipeline and log stay live through the selected stage.
        unsafe { pipe.disassemble(index, self.0.as_ptr()) }
    }

    pub fn validate(&self, job: &Job<'_>) -> [u32; 5] {
        // SAFETY: No survey job is submitted. All buffers are idle.
        unsafe { job.validate(self.0.as_ptr()) }
    }

    pub fn dump(&self, job: &Job<'_>) {
        // SAFETY: The job retains its idle mappings through this CLIF dump.
        unsafe { job.dump(self.0.as_ptr()) }
    }
}

impl Drop for Log {
    fn drop(&mut self) {
        // SAFETY: The last borrow ended before this unique close.
        unsafe { fclose(self.0.as_ptr()) };
    }
}

pub(super) struct Shader<'a> {
    device: &'a Context,
    shader: NonNull<c_void>,
}

impl<'a> Shader<'a> {
    pub fn translate(
        device: &'a Context,
        bytes: &[u8],
        name: &CStr,
        constants: Option<&Constants>,
        varyings: &mut Varyings,
    ) -> Result<(Self, Info), Vec<u8>> {
        let mut error = [0; 256];
        // SAFETY: The device remains live through compilation or Drop.
        // Translation borrows the entry name, bytes and disjoint outputs.
        let (shader, info) = unsafe {
            Stage::translate_fixture(
                device.as_ptr(),
                bytes,
                name,
                false,
                constants,
                varyings,
                &mut error,
            )
        };
        let shader = NonNull::new(shader).ok_or_else(|| {
            CStr::from_bytes_until_nul(&error)
                .unwrap_or_default()
                .to_bytes()
                .to_vec()
        })?;
        Ok((Self { device, shader }, info))
    }

    fn take(self) -> Raw {
        let raw = self.shader.as_ptr();
        core::mem::forget(self);
        raw
    }

    pub fn print(&self, log: &Log) {
        // SAFETY: The shader and stream are retained until printing returns.
        unsafe { nir_print_shader(self.shader.as_ptr(), log.0.as_ptr()) }
    }

    pub fn serialize(&self) -> Option<Vec<u8>> {
        let mut len = 0;
        // SAFETY: The serializer borrows this shader and returns ownership
        // of a fresh allocation containing len initialized bytes.
        let data = NonNull::new(unsafe { pectin_nir_serialize(self.shader.as_ptr(), &mut len) })?;
        // SAFETY: The allocation is intact through the copy, then released once.
        unsafe {
            let bytes = slice::from_raw_parts(data.as_ptr().cast(), len).to_vec();
            free(data.as_ptr());
            Some(bytes)
        }
    }

    fn companion(device: &'a Context, fragment: bool) -> Self {
        // MESA_SHADER_FRAGMENT / FRAG_RESULT_DATA0 and MESA_SHADER_VERTEX /
        // VARYING_SLOT_POS are checked against Mesa in air_entry_abi.c.
        let (stage, name, output, slot, value) = if fragment {
            (4, c"trivial_fs", c"color", 4, [1., 0., 1., 1.])
        } else {
            (0, c"trivial_vs", c"position", 0, [0., 0., 0., 1.])
        };
        // SAFETY: The adapter copies one vec4 and creates an independent
        // NIR root using the current device's compiler options.
        let raw = unsafe {
            pectin_air_survey_output(
                device.as_ptr(),
                stage,
                name.as_ptr(),
                output.as_ptr(),
                slot,
                &value,
            )
        };
        Self {
            device,
            shader: NonNull::new(raw).expect("Mesa companion stage"),
        }
    }

    pub fn pair(self, fragment: Self, components: &[u8], log: &Log) -> Option<Pipeline<'a>> {
        assert!(core::ptr::eq(self.device, fragment.device));
        let device = self.device;
        // SAFETY: Both independent shaders transfer to the compiler with
        // the translated vertex attributes, no depth-only mode or mask.
        unsafe {
            device.compile_stages(
                [self.take(), fragment.take()],
                components,
                false,
                0,
                log.0.as_ptr(),
            )
        }
    }

    pub fn compile(self, info: &Info, log: &Log) -> Option<u32> {
        let device = self.device;
        match info.stage {
            COMPUTE => {
                // SAFETY: The compute pipeline consumes this device's NIR root.
                Some(
                    unsafe { device.compute_logged(self.take(), log.0.as_ptr()) }?
                        .instruction_count(),
                )
            }
            VERTEX => {
                let mut components = [4; 16];
                let mut count = 0;
                for (i, slot) in components.iter_mut().enumerate() {
                    if info.vertex_input_mask & (1 << i) != 0 {
                        let width = info.vertex_input_components[i];
                        if width != 0 {
                            *slot = width;
                        }
                        count = i + 1;
                    }
                }
                Some(
                    self.pair(Self::companion(device, true), &components[..count], log)?
                        .counts[1],
                )
            }
            _ => Some(Self::companion(device, false).pair(self, &[], log)?.counts[2]),
        }
    }
}

impl Drop for Shader<'_> {
    fn drop(&mut self) {
        // SAFETY: Only shaders not transferred into V3D reach this destructor.
        unsafe { ralloc_free(self.shader.as_ptr()) }
    }
}

pub(super) fn encode<'a>(
    device: &'a Context,
    target: &'a Surface<'a>,
    draw: Draw<'a>,
) -> Result<Job<'a>, &'static str> {
    // SAFETY: The quad uses this offline device's retained framebuffer,
    // texture, matrix and six interleaved vec2 pairs. No GPU runs the job.
    unsafe {
        device.encode_checked(
            Some(target),
            Some(&[0., 0., 0., 1.]),
            None,
            0,
            false,
            &[draw],
        )
    }
}

// SAFETY: This archive supplies the only main in the offline survey process.
#[unsafe(export_name = "main")]
unsafe extern "C" fn main(argc: c_int, argv: *const *const c_char) -> c_int {
    // SAFETY: The host supplies argc readable NUL-terminated strings.
    let args: Vec<_> = (0..argc)
        .take(3)
        .map(|i| {
            // SAFETY: i ranges over the available host arguments.
            let s = unsafe { CStr::from_ptr(*argv.add(i as usize)) };
            Path::new(OsStr::from_bytes(s.to_bytes()))
        })
        .collect();
    let Some(&program) = args.first() else {
        return 2;
    };
    let constants = program
        .file_name()
        .is_some_and(|name| name.as_bytes().ends_with(b"air2nir_fc"));
    let Some(&dir) = args.get(1) else {
        let suffix = if constants { "" } else { " [outdir]" };
        std::eprintln!("usage: {} AIRDIR{suffix}", program.display());
        return 2;
    };
    let output = args
        .get(2)
        .copied()
        .unwrap_or_else(|| Path::new("out/test"));
    if !constants {
        use std::os::unix::fs::DirBuilderExt;
        let _ = std::fs::DirBuilder::new().mode(0o755).create(output);
    }
    // SAFETY: The standalone command opens a single offline context on
    // the main thread and never mutates its environment.
    let Some(device) = (unsafe { Context::offline() }) else {
        return 1;
    };
    match super::run(&device, dir, output, constants) {
        Ok(code) => code,
        Err(error) => {
            std::eprintln!("{error}");
            1
        }
    }
}
