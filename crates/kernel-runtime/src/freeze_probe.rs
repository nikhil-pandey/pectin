//! Opt-in 100 ms heartbeat diagnostic from kernel/runtime/freeze_probe.cpp
//! at 7e46ede7. The production driver has no caller for this probe.
//! All GIC-400 reads are side-effect free. Never acknowledge an interrupt.
//! BCM2712 bases match kernel-el2/src/hardware.rs. Offsets follow Arm
//! GICv2 IHI 0048B. The worker stops reporting if all kernel threads stall.
#![no_std]
#![deny(
    unsafe_code,
    unsafe_op_in_unsafe_fn,
    clippy::undocumented_unsafe_blocks
)]

use core::ffi::CStr;

const SLEEP_MS: u32 = 100;
const MAX_EVENTS: u32 = 40;
const REPORT_US: u64 = 60_000_000;

struct Sample {
    cpu: u32,
    hppir: u32,
    irq: u32,
    running_priority: u32,
    active_priority: u32,
    control: u32,
    mask: u32,
    active: u32,
    pending: u32,
    enabled: u32,
    timer_control: u32,
    overdue_us: u32,
    unsignalled: bool,
}

#[derive(Default)]
struct Counters {
    loops: u32,
    late: u32,
    no_irq: u32,
    timer: u32,
    events: u32,
    max_late_ms: u32,
    max_overdue_us: u32,
}

impl Counters {
    fn record(&mut self, sample: &Sample, uptime: u32, slept_ms: u32) {
        self.loops = self.loops.wrapping_add(1);
        let late_ms = slept_ms.saturating_sub(SLEEP_MS);
        self.max_late_ms = self.max_late_ms.max(late_ms);
        self.max_overdue_us = self.max_overdue_us.max(sample.overdue_us);
        // A single event budget covers all three reports in this order.
        let mut event = |name, counter: &mut u32, detail| {
            *counter = counter.wrapping_add(1);
            if self.events < MAX_EVENTS {
                self.events += 1;
                native::event(name, *counter, uptime, detail, sample);
            }
        };
        if late_ms >= 1000 {
            event(c"LATE", &mut self.late, slept_ms);
        }
        if sample.unsignalled {
            event(c"NOIRQ", &mut self.no_irq, sample.hppir);
        }
        if sample.overdue_us >= 20_000 {
            event(c"TMR", &mut self.timer, sample.overdue_us / 1000);
        }
    }
}

#[allow(
    unsafe_code,
    reason = "EL1 registers, GIC mappings, Darwin timing and diagnostic thread"
)]
mod native {
    use super::*;
    use core::arch::asm;
    use core::ffi::{c_char, c_void};
    use pectin_kernel_iokit::{Mapping, delay_us, log_words};

    // SAFETY: Signatures match kernel/runtime/darwin_abi.hpp. The worker
    // takes no borrowed argument and runs for the rest of the boot.
    unsafe extern "C" {
        fn kpi_PE_parse_boot_argn(name: *const c_char, output: *mut u32, length: i32) -> i32;
        fn kpi_ml_io_map(address: u64, bytes: u64) -> usize;
        fn kpi_clock_get_uptime(ticks: *mut u64);
        fn kpi_absolutetime_to_nanoseconds(ticks: u64, ns: *mut u64);
        fn kpi_IOSleep(ms: u32);
        fn kpi_IOCreateThread(worker: extern "C" fn(*mut c_void), arg: *mut c_void) -> *mut c_void;
    }

    struct Gic {
        distributor: Mapping,
        cpu: Mapping,
    }
    static mut GIC: Gic = Gic {
        distributor: Mapping::EMPTY,
        cpu: Mapping::EMPTY,
    };

    fn now_us() -> u64 {
        let mut ticks = 0;
        let mut ns = 0;
        // SAFETY: Both outputs are exclusive stack words for the synchronous calls.
        unsafe {
            kpi_clock_get_uptime(&mut ticks);
            kpi_absolutetime_to_nanoseconds(ticks, &mut ns);
        }
        ns / 1000
    }

    impl Gic {
        fn sample(&self) -> Sample {
            let (mut hppir, mut irq, mut unsignalled) = (1023, 0, true);
            let (daif, mpidr, ctl, deadline, now, hz): (u64, u64, u64, u64, u64, u64);
            // SAFETY: Only called at EL1 after both mappings succeed. Mask
            // IRQ and FIQ while sampling the same core, then restore the
            // original DAIF before any logging, waiting or returning.
            unsafe {
                asm!("mrs {saved}, daif", "msr daifset, #3", "mrs {cpu}, mpidr_el1",
                     saved = out(reg) daif, cpu = out(reg) mpidr, options(nostack, preserves_flags));
                // EL2 exposes 0x80000000 | cpu_id through VMPIDR_EL2.
                let cpu = (mpidr & 0xff) as u32;
                for _ in 0..3 {
                    hppir = self.cpu.read32(0x18) & 0x3ff;
                    let isr: u64;
                    asm!("mrs {}, isr_el1", out(reg) isr, options(nostack, preserves_flags));
                    irq = ((isr >> 7) & 1) as u32;
                    if hppir == 1023 || irq != 0 {
                        unsignalled = false;
                        break;
                    }
                    delay_us(2);
                }
                let running_priority = self.cpu.read32(0x14);
                let active_priority = self.cpu.read32(0xd0);
                let control = self.cpu.read32(0);
                let mask = self.cpu.read32(4);
                let active = self.distributor.read32(0x300);
                let pending = self.distributor.read32(0x200);
                let enabled = self.distributor.read32(0x100);
                asm!("mrs {ctl}, cntv_ctl_el0", "mrs {deadline}, cntv_cval_el0",
                     "isb", "mrs {now}, cntvct_el0", "mrs {hz}, cntfrq_el0",
                     ctl = out(reg) ctl, deadline = out(reg) deadline, now = out(reg) now,
                     hz = out(reg) hz, options(nostack, preserves_flags));
                let timer_control = (ctl & 7) as u32;
                let overdue_us = if ctl & 3 == 1 && now > deadline {
                    let freq = if hz == 0 { 54_000_000 } else { hz };
                    let us = (now - deadline).wrapping_mul(1_000_000) / freq;
                    us.min(u32::MAX.into()) as u32
                } else {
                    0
                };
                asm!("msr daif, {}", in(reg) daif, options(nostack, preserves_flags));
                Sample {
                    cpu,
                    hppir,
                    irq,
                    running_priority,
                    active_priority,
                    control,
                    mask,
                    active,
                    pending,
                    enabled,
                    timer_control,
                    overdue_us,
                    unsignalled,
                }
            }
        }
    }

    pub(super) fn event(name: &CStr, n: u32, uptime: u32, detail: u32, s: &Sample) {
        // SAFETY: The name stays terminated and live while the logger consumes the 16 words.
        unsafe {
            log_words(c"[pectin:heartbeat] %s #%u up=%us v=%u cpu=%u hppir=%u isr=%u rpr=%x apr=%x act=%x pend=%x en=%x ctlr=%x pmr=%x cntv=%x ovd=%uus\n",
                &[name.as_ptr() as u64, n.into(), uptime.into(), detail.into(), s.cpu.into(),
                  s.hppir.into(), s.irq.into(), s.running_priority.into(), s.active_priority.into(),
                  s.active.into(), s.pending.into(), s.enabled.into(), s.control.into(), s.mask.into(),
                  s.timer_control.into(), s.overdue_us.into()]);
        }
    }

    extern "C" fn worker(_: *mut c_void) {
        let banks = &raw const GIC;
        // SAFETY: Thread creation follows mapping and publishes both permanent banks.
        let gic = unsafe { &*banks };
        let mut stats = Counters::default();
        let mut last = now_us();
        loop {
            let start = now_us();
            // SAFETY: Sleep only from the probe's kernel thread with interrupts enabled.
            unsafe { kpi_IOSleep(SLEEP_MS) };
            let end = now_us();
            let slept = (end.wrapping_sub(start) / 1000).min(u32::MAX.into()) as u32;
            let uptime = (end / 1_000_000) as u32;
            let sample = gic.sample();
            stats.record(&sample, uptime, slept);
            if end.wrapping_sub(last) >= REPORT_US {
                last = end;
                // SAFETY: Each argument is an unsigned word matching the native format.
                unsafe {
                    log_words(c"[pectin:heartbeat] HB up=%us n=%u late=%u noirq=%u tmr=%u win_late=%ums win_ovd=%uus cpu=%u hppir=%u isr=%u rpr=%x act=%x pend=%x cntv=%x\n",
                        &[uptime.into(), stats.loops.into(), stats.late.into(), stats.no_irq.into(),
                          stats.timer.into(), stats.max_late_ms.into(), stats.max_overdue_us.into(),
                          sample.cpu.into(), sample.hppir.into(), sample.irq.into(), sample.running_priority.into(),
                          sample.active.into(), sample.pending.into(), sample.timer_control.into()]);
                }
                stats.max_late_ms = 0;
                stats.max_overdue_us = 0;
            }
        }
    }

    /// # Safety
    /// Call once at EL1 on BCM2712 with XNU mapping and thread services available.
    /// The probe must have exclusive access to its mappings until the thread starts.
    pub unsafe fn start() -> bool {
        let mut mode = 0;
        let banks = &raw mut GIC;
        // SAFETY: One boot-time caller owns both windows. XNU retains the
        // page mappings for the whole boot and the worker only reads them.
        unsafe {
            kpi_PE_parse_boot_argn(c"pi5_hb".as_ptr(), &mut mode, 4);
            if mode == 0 {
                return false;
            }
            let gic = &mut *banks;
            let map = |address, bytes| kpi_ml_io_map(address, bytes);
            if !gic.distributor.map(0x107fff9000, 0x400, map)
                || !gic.cpu.map(0x107fffa000, 0x100, map)
            {
                log_words(
                    c"[pectin:heartbeat] GIC map failed -> freeze probe not started\n",
                    &[],
                );
                return false;
            }
            let sample = gic.sample();
            event(c"START", 0, (now_us() / 1_000_000) as u32, 0, &sample);
            if kpi_IOCreateThread(worker, core::ptr::null_mut()).is_null() {
                log_words(c"[pectin:heartbeat] thread create failed\n", &[]);
                return false;
            }
        }
        true
    }
}

pub use native::start;
