//! AArch64 entry points used by interrupts.S, fast_path.S and AppleARMGICv2.
#![allow(
    unsafe_code,
    reason = "EL1 linker symbols and XNU-owned exception frames"
)]

use crate::context::Context;
use crate::float::Operands;
use crate::hardware::{Controller, El1, Masked};
use crate::{controller, shim};

/// # Safety
/// XNU passes an aligned saved-state pointer with a readable flavor and, for
/// 0x15, a readable CPSR. For a 64-bit EL0 fault the handler exclusively owns
/// the full 26B131 arm_context_t through return. General registers, PC and
/// NEON flavor are initialized, plus every NEON register for flavor 0x17.
/// The caller provides the live EL1 CPU, thread and direct-map bindings.
// SAFETY: platform.ld places this unique entry first in the support region.
// interrupts.S passes x19 and w20 and consumes the returned status in w0.
#[unsafe(no_mangle)]
#[cfg_attr(target_os = "none", unsafe(link_section = ".text.entry"))]
pub unsafe extern "C" fn pectin_arm64e_el1_shim(state: *mut Context, esr: u32) -> shim::Status {
    // SAFETY: Forward the caller's frame and EL1 guarantees unchanged.
    unsafe { handle(state, esr) }
}

/// # Safety
/// Same exception frame and live EL1 bindings as `pectin_arm64e_el1_shim`.
#[inline(always)]
pub(crate) unsafe fn handle(state: *mut Context, _esr: u32) -> shim::Status {
    // SAFETY: Check only the fields guaranteed for each flavor before
    // borrowing the full AArch64 EL0 frame, which includes the NEON slots.
    if state.is_null()
        || !state.is_aligned()
        // SAFETY: XNU guarantees the flavor and, for 0x15, the CPSR.
        || unsafe { (*state).flavor != 0x15 || (*state).cpsr & 15 != 0 }
    {
        return shim::Status::Unhandled;
    }
    // SAFETY: The caller now guarantees the complete, exclusive EL0 frame.
    unsafe { shim::dispatch(&El1::enter(), &mut *state) }
}

/// # Safety
/// fast_path.S supplies an exclusive, initialized 48-byte operand area with
/// IRQ/FIQ masked, FP enabled, and TPIDR_EL1 pointing to the current thread.
// SAFETY: The FP_FRAME slots and register arguments match fast_path.S.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn platform_float(word: u32, operands: &mut Operands, fpcr: u32) -> u32 {
    // SAFETY: Both the current thread and masked FP context are live here.
    unsafe { Masked::fast_path().float(word, operands, fpcr, El1::enter().translated()) }
}

/// # Safety
/// Supply a published 26B131 controller. A non-null distributor must
/// remain mapped for the duration of the call.
// SAFETY: el1.py redirects initSharedInterface with the original receiver.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gic_configure_shared(this: *const Controller) {
    // SAFETY: Forward the published receiver with any mapped distributor.
    unsafe { configure_shared(this) }
}

/// # Safety
/// Same published receiver and mappings as `gic_configure_shared`.
#[inline(always)]
pub(crate) unsafe fn configure_shared(this: *const Controller) {
    // SAFETY: The caller keeps the receiver and banks live through return.
    let (bank, lines) = unsafe { Controller::shared(this) };
    controller::shared(bank, lines);
}

/// # Safety
/// Supply a published controller. Each non-null bank must remain mapped
/// for the duration of the call.
// SAFETY: el1.py redirects initBankedInterface with the original receiver.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn gic_configure_banked(this: *const Controller) {
    // SAFETY: Forward the published receiver with any mapped banks.
    unsafe { configure_banked(this) }
}

/// # Safety
/// Same published receiver and mappings as `gic_configure_banked`.
#[inline(always)]
pub(crate) unsafe fn configure_banked(this: *const Controller) {
    // SAFETY: The caller keeps the receiver and banks live through return.
    let (bank, cpu) = unsafe { Controller::banked(this) };
    controller::banked(bank, cpu);
}

/// # Safety
/// Called at EL1 during FIQ initialization with XNU's globals mapped.
// SAFETY: platform_fiq branches on the C integer result in w0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gicv2_pe_fiq_init() -> i32 {
    // SAFETY: The FIQ entry establishes the 26B131 EL1 environment.
    controller::init(&unsafe { El1::enter() })
}

/// # Safety
/// Called at EL1 from the FIQ path with the CPU interface live.
// SAFETY: platform_ack saves the full token from x0 in x20.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gic_read_iar0() -> u64 {
    // SAFETY: The FIQ entry establishes the current CPU's GIC context.
    controller::acknowledge(&unsafe { El1::enter() })
}

/// # Safety
/// The token comes from the matching acknowledge on this CPU, at EL1.
// SAFETY: platform_finish passes the saved x20 token as the first argument.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gic_write_eoir0(token: u64) {
    // SAFETY: The FIQ path keeps the same per-CPU interface live.
    controller::finish(&unsafe { El1::enter() }, token);
}

/// # Safety
/// Called in the 26B131 IRQ handler at EL1 with the thread, CPU and GIC live.
// SAFETY: platform_irq consumes the controller pointer or zero from x0.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_gicv2_sleh_irq_hook() -> u64 {
    // SAFETY: The IRQ entry holds the current CPU through dispatch.
    controller::irq(&unsafe { El1::enter() })
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: No unwinding is possible across these assembly entry points.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
