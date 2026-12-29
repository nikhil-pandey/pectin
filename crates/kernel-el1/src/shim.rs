//! Saved-state dispatch. XNU resumes at the saved PC, forwards the original
//! exception, or retries through its normal user data-fault path.
use crate::context::Context;
use crate::float::Operands;
use crate::hardware::El1;
use crate::instructions::VectorOp;
use crate::memory::{self, Fault};
use crate::{arithmetic, complex, float, unaligned};
use pectin_kernel_a76::Space;

#[repr(i32)]
pub enum Status {
    Handled = 0,
    Unhandled = 1,
    DataAbort = 2,
}

pub fn dispatch(el1: &El1, state: &mut Context) -> Status {
    match emulate(el1, state) {
        Ok(()) | Err(Fault::RetryFetch) => Status::Handled,
        Err(Fault::Unhandled) => Status::Unhandled,
        Err(Fault::Abort { address, syndrome }) => {
            state.abort(address, syndrome);
            Status::DataAbort
        }
    }
}

fn emulate(el1: &El1, state: &mut Context) -> Result<(), Fault> {
    let pc = state.pc;
    if pc & 3 != 0 {
        return Err(Fault::Unhandled);
    }
    let translated = el1.translated();
    if translated {
        el1.bind_translated();
    }
    let instruction = el1.instruction(pc)?;
    let word = instruction.word;
    let next = pc.wrapping_add(4);
    if Space::Application.instruction(word) != word {
        if !instruction.rewrite_page() {
            emulate_read_only(state, word, next);
        }
        return Ok(());
    }

    if word & 0xff20_0400 == 0xf820_0400 {
        // LDRAA/LDRAB use a signed ten-bit offset scaled by eight.
        let mut base = state.base(word >> 5);
        if base & (1 << 55) == 0 {
            base &= 0x0000_ffff_ffff_ffff;
        }
        let offset = i64::from((word >> 12) & 511) - i64::from((word >> 22) & 1) * 512;
        let address = base.wrapping_add_signed(offset * 8);
        let mut value = 0;
        el1.scalar(address, 8, false, &mut value)?;
        state.set_reg(word, value);
        if word & (1 << 11) != 0 {
            state.set_base(word >> 5, address);
        }
        state.pc = next;
        return Ok(());
    }

    if arithmetic::is_rounding(word) || (translated && float::x86_operation(word).is_some()) {
        float(el1, state, word, translated)?;
        state.pc = next;
        return Ok(());
    }

    if complex::vm(word).is_some() {
        // FCMA and FHM often occur in long runs. Check for a valid SIMD
        // context before reading any register, including on a single step.
        let single_step = state.cpsr & (1 << 21) != 0;
        let (neon, resume) = state.neon_and_pc().ok_or(Fault::Unhandled)?;
        for word in instruction.words(single_step) {
            let Some(vm) = complex::vm(word) else {
                break;
            };
            let mut operands = Operands {
                vd: neon.read(word),
                vn: neon.read(word >> 5),
                vm: neon.read(vm),
            };
            let result =
                el1.masked(|masked| masked.complex_float(word, &mut operands, neon.fpcr()));
            neon.write(word, operands.vd);
            neon.add_flags(result >> 8 & 255);
            *resume = resume.wrapping_add(4);
        }
        return Ok(());
    }

    if let Some(flags) = arithmetic::flags(word, state.cpsr >> 28, state.reg(word >> 5), translated)
    {
        state.cpsr = (state.cpsr & 0x0fff_ffff) | (flags << 28);
        state.pc = next;
        instruction.drop_unused_flag();
        return Ok(());
    }

    if word & 0xffdf_ffe0 == 0xd51e_f2a0 {
        // AFPCR_EL0, where Rosetta keeps part of MXCSR, reads as zero.
        if word & (1 << 21) != 0 {
            state.set_reg(word, 0);
        }
    } else if word & 0x3f20_0c00 == 0x1900_0000 {
        rcpc(el1, state, word, translated)?;
    } else if let Some(op) = VectorOp::decode(word) {
        let neon = state.neon().ok_or(Fault::Unhandled)?;
        // Snapshot the inputs before writing either half of an aliased Q register.
        let n = neon.read(word >> 5);
        let m = neon.read(word >> 16);
        let a = op.third_register(word).map_or([0; 2], |reg| neon.read(reg));
        neon.write(word, op.result(n, m, a, word >> 10));
    } else if already_replaced(word) {
        // Another core changed this instruction after the faulting fetch.
        memory::invalidate();
        return Ok(());
    } else {
        el1.report(0x77770001, pc, word.into(), instruction.physical);
        return Err(Fault::Unhandled);
    }
    state.pc = next;
    Ok(())
}

// A read-only direct-map alias permits only single-instruction emulation.
// Preserve the original branch target even when it aliases the link register.
fn emulate_read_only(state: &mut Context, word: u32, next: u64) {
    if matches!(word, 0xd65f_0bff | 0xd65f_0fff) {
        state.pc = state.reg(30);
    } else if matches!(
        word & 0xffff_fc1f,
        0xd63f_081f | 0xd63f_0c1f | 0xd61f_081f | 0xd61f_0c1f
    ) || matches!(
        word & 0xffff_fc00,
        0xd73f_0800 | 0xd73f_0c00 | 0xd71f_0800 | 0xd71f_0c00
    ) {
        state.pc = state.reg(word >> 5);
        if word & (1 << 21) != 0 {
            state.set_reg(30, next);
        }
    } else {
        if word & 0xffe0_fc00 == 0x9ac0_3000 {
            state.set_reg(word, 0);
        }
        state.pc = next;
    }
}

fn float(el1: &El1, state: &mut Context, word: u32, translated: bool) -> Result<(), Fault> {
    let neon = state.neon().ok_or(Fault::Unhandled)?;
    let mut operands = Operands {
        vd: neon.read(word),
        vn: neon.read(word >> 5),
        vm: neon.read(word >> 16),
    };
    let result = el1.masked(|masked| masked.float(word, &mut operands, neon.fpcr(), translated));
    match result & 255 {
        0 => return Err(Fault::Unhandled),
        2 => {
            state.set_reg(word, operands.vd[0]);
            state.cpsr = (state.cpsr & 0x0fff_ffff) | ((result >> 16 & 1) << 30);
        }
        _ => neon.write(word, operands.vd),
    }
    state
        .neon()
        .ok_or(Fault::Unhandled)?
        .add_flags(result >> 8 & 255);
    Ok(())
}

fn rcpc(el1: &El1, state: &mut Context, word: u32, translated: bool) -> Result<(), Fault> {
    let operation = (word >> 22) & 3;
    let width = 1 << (word >> 30);
    if (operation == 3 && width >= 4) || (operation == 2 && width == 8) {
        return Err(Fault::Unhandled);
    }
    let offset = i64::from(((word >> 12) & 511) ^ 256) - 256;
    let address = state.base(word >> 5).wrapping_add_signed(offset);
    let store = operation == 0;
    if !translated && unaligned::is_unaligned_atomic(unaligned::without_tag(address), width) {
        // Preserve the original FAR, including the tag, for the alignment handler.
        const ALIGNMENT_FAULT: u64 = 0x21;
        return Err(Fault::Abort {
            address,
            syndrome: memory::syndrome(ALIGNMENT_FAULT << 1, store),
        });
    }
    let mut value = if store { state.reg(word) } else { 0 };
    if store {
        memory::barrier();
    }
    el1.scalar(address, width, store, &mut value)?;
    memory::barrier();
    if !store {
        state.set_reg(word, arithmetic::extend_load(value, width, operation));
    }
    Ok(())
}

fn already_replaced(word: u32) -> bool {
    matches!(word, 0xd503_201f | 0xd65f_03c0 | 0xd503_3fdf)
        || matches!(word & 0xffff_fc1f, 0xd63f_0000 | 0xd61f_0000)
        || matches!(word & 0xffff_ffe0, 0xaa1f_03e0 | 0xd53b_e040 | 0xd53b_e020)
}
