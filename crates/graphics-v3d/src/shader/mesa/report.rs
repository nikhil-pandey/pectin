//! V3D compiler diagnostics and disassembly from mfv3d_shader_abi.c at
//! 1d9bf3dc. Mesa retains the packed instruction and stage-specific layouts.
use super::{Compiler, Log, Program, Stage, fprintf};
#[cfg(any(feature = "diagnostic", native_command_list))]
use super::{Shader, Uniforms, ralloc_free};
use core::ffi::{c_char, c_void};
use core::mem::{offset_of, size_of};

#[derive(Default)]
#[repr(C)]
struct Fields {
    threads: u32,
    spill_size: u32,
    uniforms: u32,
    wait_first: u32,
    statistics: u32,
    strategy: u32,
    spills: u32,
    fills: u32,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
struct Signals {
    thread_switch: u8,
    tile_read: u8,
    dot: u8,
    mul24: u8,
    ballot: u8,
    mode: u8,
}

const _: () = {
    assert!(size_of::<Fields>() == 32 && offset_of!(Fields, statistics) == 16);
    assert!(size_of::<Signals>() == 6);
};

// SAFETY: mfv3d_shader_abi.c checks the output layouts. Mesa's qpu_disasm.h
// returns an ralloc string. Darwin stdio.h maps stdout to __stdoutp.
unsafe extern "C" {
    fn pectin_shader_fields(data: *const c_void, fragment: bool, fields: *mut Fields);
    fn pectin_qpu_signals(info: *const c_void, bytes: *const u8, count: u32, out: *mut Signals);
    #[cfg(any(feature = "diagnostic", native_command_list))]
    fn v3d_qpu_disasm(info: *const c_void, word: u64) -> *const c_char;
    fn printf(format: *const c_char, ...) -> i32;
    fn fflush(file: *mut c_void) -> i32;
    #[cfg_attr(target_os = "macos", link_name = "__stdoutp")]
    #[cfg_attr(not(target_os = "macos"), link_name = "stdout")]
    static mut STDOUT: *mut c_void;
}

/// # Safety
/// Mesa borrows a null or terminated message and the compiler's optional FILE
/// only for this synchronous callback.
pub(super) unsafe extern "C" fn debug_output(message: *const c_char, log: *mut c_void) {
    // SAFETY: A non-null message includes at least its terminating byte.
    if !log.is_null() && !message.is_null() && unsafe { *message != 0 } {
        // SAFETY: The FILE and terminated string live until the callback returns.
        unsafe { fprintf(log, c"  [v3d] %s\n".as_ptr(), message) };
    }
}

pub(super) struct Report<'a> {
    info: &'a [u8],
    stage: Stage,
    fields: Fields,
}

impl<'a> Report<'a> {
    pub(super) fn new(compiler: &'a Compiler<'_>, program: &Program) -> Self {
        let stage = program.stage;
        let mut fields = Fields::default();
        // SAFETY: The compiler built or restored this program for the selected
        // stage. Only the fragment program has the scoreboard flag.
        unsafe {
            pectin_shader_fields(
                program.data.0.as_ptr(),
                matches!(stage, Stage::Fragment),
                &mut fields,
            )
        };
        Self {
            info: compiler.info(),
            stage,
            fields,
        }
    }

    fn visit(&self, code: &[u8], mut inspect: impl FnMut(u32, Signals)) {
        // Project one small batch of complete instructions at a time. Keep
        // the word index across batches, including branches and invalid words.
        let mut signals = [Signals::default(); 64];
        let mut index = 0;
        for bytes in code.chunks(8 * signals.len()) {
            let count = bytes.len() / 8;
            // SAFETY: Mesa reads the live device info and count complete words
            // by byte copy. The output has room for all count records.
            unsafe {
                pectin_qpu_signals(
                    self.info.as_ptr().cast(),
                    bytes.as_ptr(),
                    count as u32,
                    signals.as_mut_ptr(),
                )
            };
            for &signal in &signals[..count] {
                inspect(index, signal);
                index += 1;
            }
        }
    }

    pub(super) fn hash(&self, code: &[u8], cached: bool, elapsed_ns: u64) {
        let hash = code.iter().fold(0xcbf29ce484222325u64, |h, &byte| {
            (h ^ byte as u64).wrapping_mul(0x100000001b3)
        });
        let words = code.len() as u32 / 8;
        let name = self.stage.name().as_ptr();
        let fields = &self.fields;
        // SAFETY: Static strings and the u32 and u64 values match the C conversions.
        unsafe {
            printf(
                c"QHASH %s %u thr %u spill %u %016llx\n".as_ptr(),
                name,
                words,
                fields.threads,
                fields.spill_size,
                hash,
            );
        }
        if fields.statistics == 0 {
            return;
        }
        let (mut dots, mut modes, mut ballots, mut mul24) = (0u32, 0u32, 0u32, 0u32);
        self.visit(code, |_, op| {
            dots += u32::from(op.dot);
            modes |= u32::from(op.mode);
            ballots += u32::from(op.ballot);
            mul24 += u32::from(op.mul24);
        });
        // SAFETY: The name is static. All counters are unsigned int except
        // the hash and microseconds, which are unsigned long long.
        unsafe {
            printf(c"QSTATS %s %016llx words=%u strategy=%u spills=%u fills=%u cached=%u compile_us=%llu v8dot=%u modes=%x ballot=%u mul24=%u\n".as_ptr(),
                   name, hash, words, fields.strategy, fields.spills, fields.fills,
                   u32::from(cached), elapsed_ns / 1000, dots, modes, ballots, mul24);
            fflush(STDOUT);
        }
    }

    pub(super) fn log(&self, code: &[u8], log: Log<'_>) {
        let name = self.stage.name().as_ptr();
        let fields = &self.fields;
        // SAFETY: The compiler lends a writable FILE. The stage name is
        // terminated and the instruction and program fields are unsigned int.
        unsafe {
            fprintf(
                log.0.as_ptr(),
                c"[%s] %u QPU instructions, %u threads, %u uniforms, spill %u bytes\n".as_ptr(),
                name,
                code.len() as u32 / 8,
                fields.threads,
                fields.uniforms,
                fields.spill_size,
            );
        }
        if !matches!(self.stage, Stage::Fragment) {
            return;
        }
        let mut switches = 0u32;
        let mut first_switch = -1;
        let mut first_read = -1;
        self.visit(code, |index, op| {
            if op.thread_switch != 0 {
                if switches == 0 {
                    first_switch = index as i32;
                }
                switches += 1;
            }
            if op.tile_read != 0 && first_read == -1 {
                first_read = index as i32;
            }
        });
        // SAFETY: The borrowed stream and name remain live. The two signed
        // indices retain -1 for missing signals, as in the native log.
        unsafe {
            fprintf(log.0.as_ptr(), c"[%s] fs: lock_scoreboard_on_first_thrsw %d, %u thrsw (first at %d), first tlb read at %d\n".as_ptr(),
                    name, fields.wait_first as i32, switches, first_switch, first_read);
        }
    }
}

/// # Safety
/// Borrow a live device info, writable FILE and uploaded shader with aligned,
/// readable instruction words and uniform arrays for the duration of the call.
#[cfg(any(feature = "diagnostic", native_command_list))]
pub(in crate::shader) unsafe fn disassemble(
    info: *const c_void,
    shader: &Shader,
    out: *mut c_void,
) {
    // SAFETY: The shader retains its mapped BO at the recorded byte offset.
    let code = unsafe {
        (*shader.bo)
            .map
            .byte_add(shader.code_offset as usize)
            .cast::<u64>()
    };
    for index in 0..shader.qpu_count {
        // SAFETY: Each uploaded word is aligned and readable. Mesa returns
        // null or one terminated ralloc string, released after printing.
        unsafe {
            let word = code.add(index as usize).read();
            let text = v3d_qpu_disasm(info, word);
            let message = if text.is_null() {
                c"<invalid>".as_ptr()
            } else {
                text
            };
            fprintf(out, c"  %3u: %016llx  %s\n".as_ptr(), index, word, message);
            ralloc_free(text.cast_mut().cast());
        }
    }
    // SAFETY: The checked uniform list begins every Mesa program record.
    // Both arrays hold count 32-bit words, including when count is zero
    // and the pointers may be null. The shader retains them throughout.
    unsafe {
        let uniforms = &*shader.prog_data.cast::<Uniforms>();
        fprintf(out, c"  uniforms (%u):".as_ptr(), uniforms.count);
        for index in 0..uniforms.count {
            let kind = uniforms.contents.cast::<u32>().add(index as usize).read();
            let value = uniforms.data.cast::<u32>().add(index as usize).read();
            fprintf(out, c" [%u]=%u:0x%x".as_ptr(), index, kind, value);
        }
        fprintf(out, c"\n".as_ptr());
    }
}
