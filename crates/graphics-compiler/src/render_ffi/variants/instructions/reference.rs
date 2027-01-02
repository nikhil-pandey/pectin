//! Reference system values and BGR10_XR from attributes_reference.inc at
//! 1666b124 (graphics/compiler/mfcs.c at 9ae9698 and 38e8def). This pass
//! keeps its own packing state and emits its own pre-optimization graph.

use super::{Alu, Def, Kind, Open, Scratch, Source, nir_ffi};
use core::ffi::CStr;
use core::mem::MaybeUninit;

fn half<'a>(b: Alu<'a>, value: Def<'a>) -> Def<'a> {
    let packed = b.pack_half_2x16_split(value, b.imm_float(0.));
    let lanes = b.unpack_half_2x16(packed);
    b.channel(lanes, 0)
}

fn fetch(b: Alu<'_>, component: u32) -> Def<'_> {
    let mut value = b.imm_float(1.);
    if component < 3 {
        let word = b.tile_word(b.imm_int(0));
        let bits = b.ushr_imm(word, 20 - component * 10);
        let mut code = b.iand_imm(bits, 1023);
        // The two highest M5 Max tile codes return the same half value.
        code = b.umin(code, b.imm_int(1022));
        code = b.iadd_imm(code, (-384_i64) as u64);
        value = half(b, b.fmul_imm(b.i2f32(code), f64::from(1.0_f32 / 510.)));
    }
    value
}

fn pack<'a>(b: Alu<'a>, rgba: Def<'a>, mask: u32) -> Def<'a> {
    let mut word = b.imm_int(0);
    let mut keep = 0;
    for i in 0..3 {
        let shift = 20 - 10 * i;
        if mask & (8 >> i) == 0 {
            keep |= 1023 << shift;
            continue;
        }
        let channel = half(b, b.channel(rgba, i));
        let scaled = b.fmul_imm(channel, 510.);
        let mut code = b.fadd_imm(scaled, 384.);
        code = b.fmax(code, b.imm_float(0.));
        code = b.fmin(code, b.imm_float(1023.));
        let bits = b.ishl_imm(b.f2u32(b.fround_even(code)), shift);
        word = b.bit_or(word, bits);
    }
    if keep != 0 {
        let old = b.tile_word(b.imm_int(0));
        word = b.bit_or(word, b.iand_imm(old, keep));
    }
    word
}

/// # Safety
/// Lend the original shader and its private cursor for this complete pass.
/// Kind selects the original vertex or fragment stage and matching operands.
pub(in crate::render_ffi::variants) unsafe fn expected(
    open: Open,
    job: Scratch,
    kind: Kind,
    mask: u32,
) -> (bool, bool) {
    let mut packed = None;
    let mut invalid = false;
    // SAFETY: Only render intrinsics are visited. The immutable native
    // table belongs to this pass. Each edit consumes the current instruction
    // before the cursor advances, retaining only its newly created output.
    unsafe {
        let pass = nir_ffi::begin(open, job, kind);
        let ops = (*pass.context.cast::<Source<'_>>()).ops;
        let b = pass.alu;
        pass.run(|instr| {
            let intrinsic = CStr::from_ptr((ops.intrinsic)(instr)).to_bytes();
            if matches!(kind, Kind::Base) {
                if intrinsic != b"load_base_vertex" {
                    return false;
                }
                (ops.before)(b.nir, instr);
                (ops.replace)(instr, b.parameter(0, 1));
                return true;
            }
            let mut mode = 0;
            if matches!(kind, Kind::Point) {
                if intrinsic != b"load_deref" {
                    return false;
                }
                let Some(var) = (ops.variable)(instr, &mut mode) else {
                    return false;
                };
                if mode != 4 || (ops.location)(var) != 25 {
                    return false;
                }
                let mut channels = 0;
                let value = (ops.point)(instr, &mut channels);
                if channels != 2 {
                    return false;
                }
                (ops.after)(b.nir, instr);
                let x = b.channel(value, 0);
                let y = b.fsub_imm(1., b.channel(value, 1));
                (ops.rewrite_after)(value, b.vec2(x, y));
                return true;
            }
            if intrinsic == b"load_tlb_color_brcm" {
                let mut target = 0;
                if !(ops.target)(instr, &mut target) || target != 0 {
                    return false;
                }
                (ops.before)(b.nir, instr);
                let component = (ops.component)(instr);
                (ops.tile)(instr, fetch(b, component));
                return true;
            }
            if intrinsic != b"store_deref" {
                return false;
            }
            let Some(var) = (ops.variable)(instr, &mut mode) else {
                return false;
            };
            if mode != 8 || (ops.location)(var) != 4 {
                return false;
            }
            let mut source = MaybeUninit::uninit();
            (ops.color)(instr, var, &mut source);
            let source = source.assume_init();
            if source.base != 2
                || source.components < 3
                || source.bits != 32
                || source.write_mask & 7 != 7
            {
                invalid = true;
                return false;
            }
            (ops.before)(b.nir, instr);
            if packed.is_none() {
                packed = (ops.output)(b.nir, 4);
            }
            (ops.store)(b.nir, instr, packed.unwrap(), pack(b, source.rgba, mask));
            true
        });
    }
    (invalid, packed.is_some())
}
