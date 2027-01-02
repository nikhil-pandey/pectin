//! Packed byte-dot selection and QPU scheduling from test_byte_dot.c at 64784422.
#![allow(
    unsafe_code,
    reason = "Mesa's inline NIR builders, borrowed instruction records and compiler outputs"
)]

use crate::abi::{Device, DeviceInfo};
use crate::nir_builder::{Builder, Stage};
use crate::shader::{ComputePipeline, Shader, ffi};
use crate::{device_ffi, offline_ffi};
use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr::null_mut;
use std::boxed::Box;
use std::{eprintln, println};

type Raw = *mut c_void;
type Shift = unsafe extern "C" fn(&mut Builder, Raw, u32) -> Raw;
type Pair = unsafe extern "C" fn(&mut Builder, Raw, Raw) -> Raw;
type Dot = unsafe extern "C" fn(&mut Builder, Raw, Raw, Raw) -> Raw;

// SAFETY: fixture_abi.c checks the builder layout and binds immutable
// addresses of the exact generated functions. All definitions stay in
// their owning shader until the selection pass or compiler consumes it.
unsafe extern "C" {
    fn glsl_type_singleton_init_or_ref();
    fn glsl_type_singleton_decref();
    fn ralloc_free(block: Raw);
    fn pectin_fixture_workgroup(b: &mut Builder, size: &[u32; 3]);
    fn pectin_dot_fold(shader: Raw) -> bool;
    fn pectin_dot_sources(user: Raw, opcode: u32, left: &mut Raw, right: &mut Raw) -> bool;
    fn pectin_dot_load(b: &mut Builder, slot: Raw, offset: Raw) -> Raw;
    fn pectin_dot_store(b: &mut Builder, value: Raw, slot: Raw, offset: Raw);
    fn pectin_dot_unpack(info: *const DeviceInfo, word: u64, add: &mut u32, mul: &mut u32) -> bool;
    safe static pectin_fixture_load_local_invocation_index:
        unsafe extern "C" fn(&mut Builder) -> Raw;
    safe static pectin_fixture_load_subgroup_invocation: unsafe extern "C" fn(&mut Builder) -> Raw;
    safe static pectin_fixture_imm_int: unsafe extern "C" fn(&mut Builder, i32) -> Raw;
    safe static pectin_fixture_iadd_imm: unsafe extern "C" fn(&mut Builder, Raw, u64) -> Raw;
    safe static pectin_fixture_iand_imm: unsafe extern "C" fn(&mut Builder, Raw, u64) -> Raw;
    safe static pectin_fixture_ishl_imm: Shift;
    safe static pectin_fixture_ishr_imm: Shift;
    safe static pectin_fixture_ushr_imm: Shift;
    safe static pectin_fixture_channel: Shift;
    safe static pectin_fixture_imul: Pair;
    safe static pectin_fixture_umul24: Pair;
    safe static pectin_fixture_iadd: Pair;
    safe static pectin_fixture_udot_4x8_uadd: Dot;
    safe static pectin_fixture_sdot_4x8_iadd: Dot;
    safe static pectin_fixture_sudot_4x8_iadd: Dot;
    safe static pectin_fixture_vec4: unsafe extern "C" fn(&mut Builder, Raw, Raw, Raw, Raw) -> Raw;
    safe static pectin_dot_unsigned: u32;
    safe static pectin_dot_signed: u32;
    safe static pectin_dot_mixed: u32;
    safe static pectin_dot_uu: u32;
    safe static pectin_dot_ss: u32;
    safe static pectin_dot_su: u32;
    safe static pectin_dot_v8: u32;
}

#[derive(Clone, Copy, PartialEq)]
enum Variation {
    Exact,
    Repeated,
    WrongLane,
    WrongSource,
    WrongSign,
    Partial,
    Truncated,
}

/// # Safety
/// Supply a live scalar word in this builder and a lane from zero to three.
unsafe fn byte(b: &mut Builder, mut word: Raw, lane: u32, signed: bool) -> Raw {
    // SAFETY: The shifts are at most 24 and preserve the 32-bit width.
    unsafe {
        if signed {
            if lane < 3 {
                word = pectin_fixture_ishl_imm(b, word, 24 - 8 * lane);
            }
            return pectin_fixture_ishr_imm(b, word, 24);
        }
        if lane != 0 {
            word = pectin_fixture_ushr_imm(b, word, 8 * lane);
        }
        if lane == 3 {
            word
        } else {
            pectin_fixture_iand_imm(b, word, 255)
        }
    }
}

fn check(case: Variation, left: bool, right: bool) -> bool {
    use Variation::*;
    // SAFETY: The fresh builder owns one shader with live GLSL types.
    // Both inputs, the accumulator and its use belong to that shader.
    // Only inspect rewritten sources after a successful matching fold.
    unsafe {
        let b = &mut Builder::new(null_mut(), Stage::Compute, c"byte_dot");
        let shader = b.shader();
        let x = pectin_fixture_load_local_invocation_index(b);
        let y = pectin_fixture_load_subgroup_invocation(b);
        let other = pectin_fixture_iadd_imm(b, x, 23);
        let mut sum = null_mut();
        for i in 0..if case == Partial { 3 } else { 4 } {
            let lane = if case == Repeated && i == 3 { 0 } else { i };
            let word = if case == WrongSource && i == 1 {
                other
            } else {
                x
            };
            let a = byte(b, word, lane, left ^ (case == WrongSign && i == 1));
            let other_lane = if case == WrongLane && i == 2 { 3 } else { lane };
            let c = byte(b, y, other_lane, right);
            let product = if case == Truncated {
                pectin_fixture_umul24(b, a, c)
            } else if i & 1 != 0 {
                pectin_fixture_imul(b, c, a)
            } else {
                pectin_fixture_imul(b, a, c)
            };
            sum = if i == 0 {
                product
            } else {
                pectin_fixture_iadd(b, sum, product)
            };
        }
        let user = pectin_fixture_iadd_imm(b, sum, 1);
        let changed = pectin_dot_fold(shader);
        let mut ok = changed == (case == Exact || (case == Truncated && !left && !right));
        if ok && changed {
            let opcode = if left != right {
                pectin_dot_mixed
            } else if left {
                pectin_dot_signed
            } else {
                pectin_dot_unsigned
            };
            let (mut a, mut b) = (null_mut(), null_mut());
            let expected = if !left && right { (y, x) } else { (x, y) };
            ok = pectin_dot_sources(user, opcode, &mut a, &mut b) && (a, b) == expected;
        }
        ralloc_free(shader);
        ok
    }
}

fn scheduled_shader() -> Raw {
    // SAFETY: All definitions belong to one fresh shader. Its eight-byte
    // input and sixteen-byte output strides match the SSBO alignments.
    unsafe {
        let b = &mut Builder::new(null_mut(), Stage::Compute, c"signedness");
        pectin_fixture_workgroup(b, &[16, 1, 1]);
        let shader = b.shader();
        let index = pectin_fixture_load_local_invocation_index(b);
        let zero = pectin_fixture_imm_int(b, 0);
        let offset = pectin_fixture_ishl_imm(b, index, 3);
        let words = pectin_dot_load(b, zero, offset);
        let x = pectin_fixture_channel(b, words, 0);
        let y = pectin_fixture_channel(b, words, 1);
        let u = pectin_fixture_udot_4x8_uadd(b, x, y, zero);
        let s = pectin_fixture_sdot_4x8_iadd(b, x, y, zero);
        let mixed = pectin_fixture_sudot_4x8_iadd(b, x, y, zero);
        let value = pectin_fixture_vec4(b, u, s, mixed, index);
        let slot = pectin_fixture_imm_int(b, 1);
        let offset = pectin_fixture_ishl_imm(b, index, 4);
        pectin_dot_store(b, value, slot, offset);
        shader
    }
}

/// # Safety
/// Keep the compiled shader buffer and the device's Mesa info alive and idle.
unsafe fn instructions(info: *const DeviceInfo, shader: &Shader) -> bool {
    // SAFETY: The live compute pipeline owns the uploaded code mapping.
    let buffer = unsafe { &*shader.bo };
    let offset = shader.code_offset as usize;
    let count = shader.qpu_count as usize;
    if buffer.map.is_null() || offset + count * 8 > buffer.size as usize {
        return false;
    }
    let (mut mode, mut modes, mut dots) = (0, 0, 0);
    for index in 0..count {
        let (mut add, mut mul) = (u32::MAX, u32::MAX);
        // SAFETY: Each full instruction lies in the checked code range.
        // Unpacking writes both opcode slots only for ALU instructions.
        unsafe {
            let word = buffer
                .map
                .cast::<u8>()
                .add(offset + index * 8)
                .cast::<u64>()
                .read_unaligned();
            if !pectin_dot_unpack(info, word, &mut add, &mut mul) {
                return false;
            }
        }
        // A mode change applies even to a dot in the same instruction.
        if add == pectin_dot_uu {
            mode = 1;
        } else if add == pectin_dot_ss {
            mode = 2;
        } else if add == pectin_dot_su {
            mode = 4;
        }
        if mul == pectin_dot_v8 {
            modes |= mode;
            dots += 1;
        }
    }
    dots == 3 && modes == 7
}

fn schedule() -> bool {
    let mut backend = Box::<offline_ffi::Offline>::new_uninit();
    let mut device = MaybeUninit::<Device>::uninit();
    let dev = device.as_mut_ptr();
    // SAFETY: Both records remain stationary through teardown. Initialization
    // creates a private Mesa device. Compilation takes the NIR root and lends
    // the uploaded instructions until the matching pipeline destruction.
    unsafe {
        offline_ffi::initialize(backend.as_mut_ptr());
        if !device_ffi::initialize(dev, offline_ffi::OFFLINE.table, backend.as_mut_ptr().cast()) {
            return false;
        }
        let mut pipeline = ComputePipeline::default();
        let compiled = ffi::compile_compute(
            dev,
            scheduled_shader(),
            0,
            &mut pipeline,
            device_ffi::STDERR,
        );
        let ok = compiled && instructions((*dev).devinfo, &pipeline.cs);
        if compiled {
            ffi::destroy_compute(dev, &mut pipeline);
        }
        device_ffi::finish(dev);
        ok
    }
}

// SAFETY: The byte-dot runner links a single main entry.
#[unsafe(export_name = "main")]
extern "C" fn byte_dot() -> i32 {
    use Variation::*;
    // SAFETY: This process exclusively owns the matching Mesa type lease.
    unsafe { glsl_type_singleton_init_or_ref() };
    for case in [
        Exact,
        Repeated,
        WrongLane,
        WrongSource,
        WrongSign,
        Partial,
        Truncated,
    ] {
        for signs in 0..4 {
            let (left, right) = (signs & 1 != 0, signs & 2 != 0);
            if !check(case, left, right) {
                eprintln!(
                    "byte-dot case {} signed {} {} failed",
                    case as u32,
                    u32::from(left),
                    u32::from(right)
                );
                return 1;
            }
        }
    }
    // SAFETY: All selection shaders are gone. Device startup owns the next lease.
    unsafe { glsl_type_singleton_decref() };
    if !schedule() {
        return 1;
    }
    println!("PASS 28 packed dot cases and all three scheduled sign modes");
    0
}
