//! Ownership of Mesa's two-part compiler result: malloc for instructions,
//! ralloc for stage data and all uniform arrays.
#![allow(
    unsafe_code,
    reason = "Mesa compiler, ralloc ownership and FILE diagnostics"
)]

use super::cache::{Cache, Digest, Layout};
use super::nir::Nir;
use super::sys::{self, Bytes, Published};
use super::{Key, Shader, Stage};
use crate::abi::Device;
use crate::device_ffi::{allocate_buffer, now_ns, record_compile};
use core::ffi::{CStr, c_char, c_void};
use core::mem::{ManuallyDrop, size_of_val};
use core::ptr::{NonNull, null_mut};
use core::slice;

#[repr(C)]
struct Uniforms {
    contents: *mut u8,
    data: *mut u8,
    count: u32,
}

// SAFETY: Mesa 26.3.2 v3d_compiler.h, ralloc.h and blake3.h. The native ABI
// file checks the layouts of the keys, hash state and the uniform list prefix.
unsafe extern "C" {
    fn blake3_hasher_init(state: *mut u64);
    fn blake3_hasher_update(state: *mut u64, data: *const u8, size: usize);
    fn blake3_hasher_finalize(state: *const u64, digest: *mut u8, size: usize);
    fn ralloc_size(parent: *mut c_void, size: usize) -> *mut c_void;
    pub(super) fn ralloc_free(value: *mut c_void);
    fn v3d_prog_data_size(stage: i32) -> u32;
    fn v3d_compile(
        compiler: *const c_void,
        key: *mut c_void,
        data: *mut *mut c_void,
        nir: *mut c_void,
        debug: unsafe extern "C" fn(*const c_char, *mut c_void),
        log: *mut c_void,
        id: i32,
        variant: i32,
        bytes: *mut u32,
    ) -> *mut u8;
    fn pectin_v3d_debug_output(message: *const c_char, log: *mut c_void);
    fn pectin_shader_hash(
        dev: *mut Device,
        name: *const c_char,
        code: *const u8,
        size: u32,
        data: *mut c_void,
        hash: u64,
        cached: bool,
        elapsed: u64,
    );
    fn pectin_shader_log(
        dev: *mut Device,
        name: *const c_char,
        code: *const u8,
        size: u32,
        data: *mut c_void,
        stage: i32,
        file: *mut c_void,
    );
    pub(super) fn fprintf(file: *mut c_void, format: *const c_char, ...) -> i32;
}

pub(super) fn digest(parts: &[&[u8]]) -> Digest {
    let mut state = [0u64; 239];
    let mut out = [0; 32];
    // SAFETY: The opaque hash state is aligned and sized by the native
    // assertion. Each input and the output are disjoint from the state.
    unsafe {
        blake3_hasher_init(state.as_mut_ptr());
        for part in parts {
            blake3_hasher_update(state.as_mut_ptr(), part.as_ptr(), part.len());
        }
        blake3_hasher_finalize(state.as_ptr(), out.as_mut_ptr(), out.len());
    }
    out
}

impl Key {
    pub fn bytes(&self) -> &[u8] {
        let (ptr, len) = match self {
            Self::Fragment(k) => (core::ptr::from_ref(k).cast(), size_of_val(k)),
            Self::Vertex(k) => (core::ptr::from_ref(k).cast(), size_of_val(k)),
            Self::Geometry(k) => (core::ptr::from_ref(k).cast(), size_of_val(k)),
            Self::Compute(k) => (core::ptr::from_ref(k).cast(), size_of_val(k)),
        };
        // SAFETY: Each key consists of fully initialized integer, boolean
        // and explicit padding fields. Only its active variant is hashed.
        unsafe { slice::from_raw_parts(ptr, len) }
    }

    fn native(&mut self, stage: Stage) -> Option<*mut c_void> {
        Some(match (self, stage) {
            (Self::Fragment(k), Stage::Fragment) => core::ptr::from_mut(k).cast(),
            (Self::Compute(k), Stage::Compute) => core::ptr::from_mut(k).cast(),
            (Self::Geometry(k), Stage::Geometry | Stage::GeometryBin) => {
                core::ptr::from_mut(k).cast()
            }
            (Self::Vertex(k), Stage::Vertex | Stage::Coordinate) => core::ptr::from_mut(k).cast(),
            _ => return None,
        })
    }
}

impl Stage {
    pub fn program_size(self) -> u32 {
        // SAFETY: This maps only to supported Mesa vertex, FS, GS and CS stages.
        unsafe { v3d_prog_data_size(self.mesa_stage()) }
    }
}

#[derive(Copy, Clone)]
pub(super) struct Log<'a>(NonNull<c_void>, core::marker::PhantomData<&'a c_void>);

impl Log<'_> {
    pub fn trimmed(self, dir: &CStr, limit: u64, removed: usize, total: u64) {
        // SAFETY: The caller lends a writable stream and we match fprintf's
        // pointer, unsigned long long, size_t and unsigned long long arguments.
        unsafe {
            fprintf(self.0.as_ptr(), c"shader cache %s: over %llu KiB, removed %zu least recently used entries, %llu KiB kept\n".as_ptr(),
                dir.as_ptr(), limit >> 10, removed, total >> 10);
        }
    }
}

struct Data(NonNull<c_void>);

impl Drop for Data {
    fn drop(&mut self) {
        // SAFETY: The program exclusively owns this root and both child arrays.
        unsafe { ralloc_free(self.0.as_ptr()) };
    }
}

pub(super) struct Program {
    code: Bytes,
    data: Data,
    stage: Stage,
}

impl Program {
    pub fn layout(&self) -> Layout {
        // SAFETY: All Mesa program data start with v3d_uniform_list. The
        // constructor either took a compiled root or rebuilt that prefix.
        let uniforms = unsafe { self.data.0.cast::<Uniforms>().as_ref().count };
        Layout {
            stage: self.stage.mesa_stage() as u32,
            code: self.code.len() as u32,
            program: self.stage.program_size(),
            uniforms,
        }
    }

    pub fn pack(&self) -> Option<Bytes> {
        let layout = self.layout();
        let mut result = Bytes::new(layout.len())?;
        let (code, tail) = result.split_at_mut(self.code.len());
        code.copy_from_slice(&self.code);
        let (data, uniforms) = tail.split_at_mut(layout.program as usize);
        let source = self.data.0;
        // SAFETY: vir.c allocates a zeroed stage-sized ralloc root. Its
        // initialized children each hold count 32-bit words. Copy without
        // interpreting stage-specific bitfields, then clear both addresses.
        unsafe {
            data.as_mut_ptr()
                .copy_from_nonoverlapping(source.cast::<u8>().as_ptr(), data.len());
            data[..16].fill(0);
            let u = source.cast::<Uniforms>().as_ref();
            if u.count != 0 {
                let (contents, values) = uniforms.split_at_mut(u.count as usize * 4);
                contents
                    .as_mut_ptr()
                    .copy_from_nonoverlapping(u.contents, contents.len());
                values
                    .as_mut_ptr()
                    .copy_from_nonoverlapping(u.data, values.len());
            }
        }
        Some(result)
    }

    pub fn restore(stage: Stage, layout: Layout, bytes: &[u8]) -> Option<Self> {
        if layout.program != stage.program_size()
            || layout.stage != stage.mesa_stage() as u32
            || layout.len() != bytes.len()
        {
            return None;
        }
        let (instructions, rest) = bytes.split_at(layout.code as usize);
        let (root, uniforms) = rest.split_at(layout.program as usize);
        let (contents, values) = uniforms.split_at(layout.uniforms as usize * 4);
        // SAFETY: The root is sized by Mesa, independently of the file.
        // Both stored pointer words and the count are replaced before any
        // consumer can observe them. On failure Data frees all children.
        unsafe {
            let data = Data(NonNull::new(ralloc_size(null_mut(), root.len()))?);
            let ptr = data.0.as_ptr();
            ptr.cast::<u8>()
                .copy_from_nonoverlapping(root.as_ptr(), root.len());
            let u = ptr.cast::<Uniforms>();
            (*u).count = layout.uniforms;
            (*u).data = ralloc_size(ptr, values.len()).cast();
            (*u).contents = ralloc_size(ptr, contents.len()).cast();
            if layout.uniforms != 0 {
                if (*u).data.is_null() || (*u).contents.is_null() {
                    return None;
                }
                (*u).data
                    .copy_from_nonoverlapping(values.as_ptr(), values.len());
                (*u).contents
                    .copy_from_nonoverlapping(contents.as_ptr(), contents.len());
            }
            Some(Self {
                code: Bytes::copy(instructions)?,
                data,
                stage,
            })
        }
    }
}

// A compiler call borrows the device, never a &mut mf_device. The cache
// field and submission scratch can be active on unrelated threads.
pub(super) struct Compiler<'a> {
    device: *mut Device,
    log: Option<Log<'a>>,
}

impl<'a> Compiler<'a> {
    /// # Safety
    /// Lend the initialized device and optional writable stream for 'a.
    /// No teardown may run until all concurrent compiler calls return.
    pub unsafe fn new(device: *mut Device, log: *mut c_void) -> Self {
        Self {
            device,
            log: NonNull::new(log).map(|file| Log(file, core::marker::PhantomData)),
        }
    }

    pub fn device(&self) -> *mut Device {
        self.device
    }

    pub fn log(&self) -> *mut c_void {
        self.log.map_or(null_mut(), |log| log.0.as_ptr())
    }

    pub fn message(&self, text: &CStr) {
        if self.log.is_some() {
            // SAFETY: Both the stream and terminated string live for the call.
            unsafe { fprintf(self.log(), c"%s".as_ptr(), text.as_ptr()) };
        }
    }

    pub fn info(&self) -> &[u8] {
        // SAFETY: mf_device_init zero-initializes all 36 bytes before Mesa
        // fills the immutable device_info fields. The C bridge checks its size.
        unsafe { slice::from_raw_parts((*self.device).devinfo.cast(), 36) }
    }

    pub fn cache(&self) -> Option<Published<'_>> {
        // SAFETY: This compiler's lifetime is bounded by device teardown.
        unsafe { Cache::get(self.device) }
    }

    fn build(&self, stage: Stage, nir: &mut Nir, key: &mut Key) -> Option<Program> {
        if nir.stage() != stage.mesa_stage() {
            return None;
        }
        let mut size = 0;
        let mut pd = null_mut();
        let key = key.native(stage)?;
        // SAFETY: Key and NIR match the selected stage, the compiler is live
        // and owns neither argument. Success transfers the two allocations.
        let code = unsafe {
            v3d_compile(
                (*self.device).compiler,
                key,
                &mut pd,
                nir.raw(),
                pectin_v3d_debug_output,
                self.log(),
                stage as i32,
                0,
                &mut size,
            )
        };
        // SAFETY: Mesa returns null or a malloc allocation of size bytes.
        let code = unsafe { Bytes::take(code, size as usize) };
        let data = Data(NonNull::new(pd)?);
        Some(Program {
            code: code?,
            data,
            stage,
        })
    }

    fn upload(&self, stage: Stage, code: &[u8], out: &mut Shader) -> bool {
        // Allow the QPU to prefetch beyond the last instruction. The device
        // allocator rounds to 4 KiB in u32 space, so reject a wrapping request.
        const PAD: usize = 64;
        let Ok(bytes) = u32::try_from(code.len() + PAD) else {
            return false;
        };
        if bytes > u32::MAX - 4095 {
            return false;
        }
        // SAFETY: A live device and static terminated name produce an owned
        // mapped BO. The caller destroys the shader on all failure paths.
        let bo = unsafe { allocate_buffer(self.device, bytes, stage.name().as_ptr(), true) };
        out.bo = bo;
        // SAFETY: Only this compiler has the fresh buffer until publication.
        // The backend's map spans size bytes and sync only reads the BO.
        unsafe {
            if bo.is_null() || (*bo).map.is_null() || (*bo).size < bytes {
                return false;
            }
            let dst = (*bo).map.cast::<u8>();
            dst.copy_from_nonoverlapping(code.as_ptr(), code.len());
            dst.add(code.len()).write_bytes(0, PAD);
            let ops = &*(*self.device).ops;
            let backend = (*self.device).backend;
            let synced = match ops.builtin() {
                Some(builtin) => builtin.sync.is_none_or(|sync| sync(backend, bo)),
                None => ops.bo_sync.is_none_or(|sync| sync(backend, bo)),
            };
            if synced {
                (*bo).no_sync = true;
            }
        }
        out.code_offset = 0;
        out.qpu_count = code.len() as u32 / 8;
        true
    }

    pub fn compile(&self, stage: Stage, mut nir: Nir, mut key: Key, out: &mut Shader) -> bool {
        let debug = nir.debug(sys::enabled(c"MF_DUMP_NIR"));
        let cache = self.cache();
        let start = now_ns();
        let keyed = cache.as_ref().and_then(|sc| {
            if !sc.has_id() {
                return None;
            }
            let digest = sc.key(stage, self.info(), debug, &key, &nir.serialize()?)?;
            Some((sc, digest))
        });
        let (mut program, claimed) = keyed.map_or((None, false), |(sc, id)| sc.lookup(stage, id));
        let cached = program.is_some();
        let mut elapsed = 0;
        let mut persisted = None;
        if !cached {
            let before = now_ns();
            program = self.build(stage, &mut nir, &mut key);
            elapsed = now_ns().wrapping_sub(before);
        }
        if let Some((sc, id)) = keyed {
            if (!cached || claimed)
                && let Some(ref program) = program
            {
                persisted = sc.insert(id, program, !cached, self.log);
            }
            if claimed {
                sc.finish(&id);
            }
        }
        record_compile(
            elapsed,
            now_ns().wrapping_sub(start),
            cached,
            cached && claimed,
            persisted.is_some(),
            persisted.unwrap_or(false),
        );
        let name = stage.name().as_ptr();
        if self.log.is_some() && cached {
            // SAFETY: The native log is live and the stage name is static.
            unsafe { fprintf(self.log(), c"[%s] from the shader cache\n".as_ptr(), name) };
        }
        let Some(program) = program else {
            if self.log.is_some() {
                // SAFETY: The native log is live and the stage name is static.
                unsafe { fprintf(self.log(), c"v3d_compile failed for %s\n".as_ptr(), name) };
            }
            return false;
        };
        let code = &program.code;
        let size = code.len() as u32;
        let data = program.data.0.as_ptr();
        if sys::enabled(c"MF_QHASH") {
            let hash = code.iter().fold(0xcbf29ce484222325u64, |h, &byte| {
                (h ^ byte as u64).wrapping_mul(0x100000001b3)
            });
            // SAFETY: The packed QPU diagnostics borrow the initialized words
            // and stage data of this program through the call only.
            unsafe {
                pectin_shader_hash(
                    self.device,
                    name,
                    code.as_ptr(),
                    size,
                    data,
                    hash,
                    cached,
                    elapsed,
                )
            };
        }
        out.stage = stage.mesa_stage();
        out.prog_data = ManuallyDrop::new(program.data).0.as_ptr();
        let ok = self.upload(stage, code, out);
        if self.log.is_some() {
            // SAFETY: The shader still owns the program data. The code buffer
            // and FILE stay live through this read-only diagnostic.
            unsafe {
                pectin_shader_log(
                    self.device,
                    name,
                    code.as_ptr(),
                    size,
                    data,
                    out.stage,
                    self.log(),
                )
            };
        }
        ok
    }
}
