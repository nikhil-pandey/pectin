//! BCM2712 physical register map and EL2 system instructions. The EL2 entry
//! in kernel/shim/cpu.S runs with physical addressing on every core.

#![allow(
    unsafe_code,
    reason = "EL2 register, firmware and physical memory access"
)]

use crate::entry::Cpu;
use crate::firmware::{CPU_ON64, INVALID_PARAMETERS, PowerDown};
use crate::resident::{BOOT_ARGS, CPU_COUNT};
use core::arch::asm;
use core::ptr::{read_volatile, without_provenance, without_provenance_mut, write_volatile};
use core::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering::Relaxed};

const RP1_UART0: usize = 0x1c00030000;
const BCM_UART10: usize = 0x107d001000;
const GICD: usize = 0x107fff9000;
const GICC: usize = 0x107fffa000;
const ICACHE: u64 = 1 << 12;
const HCR_RW: u64 = 1 << 31;
const HCR_TIDCP: u64 = 1 << 20;
const HCR_TSC: u64 = 1 << 19;
const HCR_TID1: u64 = 1 << 16;

// SAFETY: Both assembly entries are provided by kernel/shim/cpu.S. PSCI
// starts the trampoline with the logical CPU in x0. ERET never returns here.
unsafe extern "C" {
    fn el2_secondary_trampoline() -> !;
    fn enter_el1_kernel(entry: u64, argument: u64) -> !;
}

// Constructed here only for aligned PL011 and GIC-400 register addresses.
// These devices are outside Rust allocations and use physical 32-bit accesses.
struct Register(usize);

impl Register {
    fn read(&self) -> u32 {
        // SAFETY: The selected register is readable in the physical map above.
        unsafe { read_volatile(without_provenance(self.0)) }
    }

    fn write(&self, value: u32) {
        // SAFETY: Each write targets a writable aligned device word as above.
        unsafe { write_volatile(without_provenance_mut(self.0), value) }
    }
}

macro_rules! read_register {
    ($register:literal) => {{
        let value: u64;
        // SAFETY: Only fixed EL2-accessible system registers are read here.
        unsafe { asm!(concat!("mrs {}, ", $register), out(reg) value, options(nostack)) }
        value
    }};
}

static CONSOLE: AtomicUsize = AtomicUsize::new(0);
static STOPPED: AtomicBool = AtomicBool::new(false);

impl Cpu {
    pub fn configure_console(&self, port: usize) -> bool {
        if !matches!(port, RP1_UART0 | BCM_UART10) {
            return false;
        }
        CONSOLE.store(port, Relaxed);
        // BootArguments in kernel/image.py supplies a NUL-padded 1024-byte
        // field. Stage 1 appends the serial suffix only for the verbose console.
        const SUFFIX: &[u8] = b" serial=3";
        let mut matched = 0;
        for offset in 0..1024 {
            // SAFETY: Stage 1 has finished writing this boot argument field.
            // It lies in the packed image, outside the EL2 allocation.
            let byte = unsafe {
                read_volatile(without_provenance::<u8>(BOOT_ARGS as usize + 0x6c + offset))
            };
            if byte == 0 {
                break;
            }
            if byte == SUFFIX[matched] {
                matched += 1;
                if matched == SUFFIX.len() {
                    return true;
                }
            } else {
                matched = usize::from(byte == SUFFIX[0]);
            }
        }
        false
    }

    pub fn put_byte(&self, byte: u8) {
        let base = CONSOLE.load(Relaxed);
        if base == 0 || STOPPED.load(Relaxed) {
            return;
        }
        // PL011 FR.TXFF. Keep the selected port and stop on a stuck FIFO.
        let flags = Register(base + 0x18);
        if flags.read() & (1 << 5) != 0 {
            let start = self.counter();
            let budget = self.frequency() >> 5;
            while flags.read() & (1 << 5) != 0 {
                if self.counter().wrapping_sub(start) >= budget {
                    STOPPED.store(true, Relaxed);
                    return;
                }
            }
        }
        Register(base).write(u32::from(byte));
    }

    pub fn counter(&self) -> u64 {
        let value;
        // SAFETY: EL2 can synchronize and read the physical counter on this PE.
        unsafe { asm!("isb", "mrs {}, cntpct_el0", out(reg) value, options(nostack)) }
        value
    }

    pub fn frequency(&self) -> u64 {
        read_register!("cntfrq_el0")
    }

    pub fn midr(&self) -> u64 {
        read_register!("midr_el1")
    }

    pub fn mmfr0(&self) -> u64 {
        read_register!("id_aa64mmfr0_el1")
    }

    pub fn revision(&self) -> u64 {
        read_register!("revidr_el1")
    }

    pub fn syndrome(&self) -> u64 {
        read_register!("esr_el2")
    }

    pub fn fault_address(&self) -> u64 {
        read_register!("far_el2")
    }

    pub fn index(&self) -> usize {
        let index = (read_register!("vmpidr_el2") & 0xff) as usize;
        if index < CPU_COUNT { index } else { 0 }
    }

    pub fn enable_icache(&self) -> (bool, bool) {
        let before = read_register!("sctlr_el2");
        let after: u64;
        // SAFETY: Stage 1 has cleaned this immutable code to PoC. Discard
        // local instruction lines before enabling I on each PE, preserving
        // every other control bit and synchronizing the resulting context.
        unsafe {
            asm!(
                "dsb sy", "ic iallu", "dsb sy", "isb",
                "msr sctlr_el2, {next}", "isb", "mrs {after}, sctlr_el2",
                next = in(reg) before | ICACHE, after = lateout(reg) after,
                options(nostack)
            )
        }
        (before & ICACHE != 0, after & ICACHE != 0)
    }

    pub fn configure(&self, index: usize) {
        let midr = self.midr();
        configure_gic(index);
        // SAFETY: This CPU is in EL2 before the guest starts. Preserve the
        // 26B131 trap policy and synchronize before publishing the interface.
        unsafe {
            asm!("msr hcr_el2, {}", "isb",
                 in(reg) HCR_RW | HCR_TIDCP | HCR_TSC | HCR_TID1, options(nostack))
        }
        if let Some(interface) = INTERFACES.get(index) {
            interface
                .mask
                .store(Register(GICD + 0x800).read() & 0xff, Relaxed);
            // SAFETY: Publish the banked ITARGETSR0 value before online.
            unsafe { asm!("dmb ish", options(nostack)) }
            interface.online.store(true, Relaxed);
        }
        // Enable EL1 counter access and wake IRQ-masked WFE loops, without
        // disturbing cores sleeping in WFI before XNU configures CNTKCTL_EL1.
        let control = 7 | (event_interval(self.frequency()) << 4);
        // SAFETY: Set the timer, coprocessor and ID state of the current PE.
        // These writes precede ERET and the CPU index comes from the entry path.
        unsafe {
            asm!(
                "msr cnthctl_el2, {control}", "msr cntvoff_el2, xzr",
                "msr cptr_el2, {cptr}", "msr vpidr_el2, {midr}", "msr vmpidr_el2, {affinity}",
                control = in(reg) control, cptr = in(reg) 0x33ff_u64,
                midr = in(reg) midr, affinity = in(reg) 0x8000_0000 | index,
                options(nostack)
            )
        }
        if (read_register!("id_aa64pfr0_el1") >> 24) & 0xf != 0 {
            // SAFETY: PFR0.GIC reports the GICv3 system register interface.
            // Enable ICC_SRE_EL2 and clear ICH_HCR_EL2 only when present.
            unsafe {
                asm!("msr S3_4_C12_C9_5, {}", "msr S3_4_C12_C11_0, xzr",
                     in(reg) 0xf_u64, options(nostack))
            }
        }
        // SAFETY: Set the same EL1 control and FP access fields on each CPU
        // before entering the guest with the MMU disabled.
        unsafe {
            asm!("msr sctlr_el1, {}", "msr cpacr_el1, {}", "isb",
                 in(reg) 0x30d0_0800_u64, in(reg) 3_u64 << 20, options(nostack))
        }
    }

    pub fn route_spi(&self, interrupt: u32, enable: bool) -> u64 {
        if !(32..512).contains(&interrupt) {
            return INVALID_PARAMETERS;
        }
        if !enable {
            return 0;
        }
        let mut mask = 0;
        for interface in &INTERFACES {
            if interface.online.load(Relaxed) {
                mask |= interface.mask.load(Relaxed);
            }
        }
        if mask == 0 {
            mask = 1;
        }
        // In the GIC-400 1-N model any online interface may deliver this SPI.
        let target = Register(GICD + 0x800 + (interrupt as usize & !3));
        let shift = 8 * (interrupt & 3);
        let current = target.read();
        target.write((current & !(0xff << shift)) | ((mask & 0xff) << shift));
        sync();
        0
    }

    pub fn wait(&self) {
        // SAFETY: WFE can be resumed by the SEV after CPU_ON or an event tick.
        unsafe { asm!("wfe", options(nostack)) }
    }

    pub fn park(&self) -> ! {
        loop {
            self.wait();
        }
    }

    pub fn enter(&self, entry: u64, context: u64) -> ! {
        // SAFETY: cpu.S takes the guest's physical entry and x0, selects
        // masked EL1h and executes ERET. No Rust borrow enters the guest.
        unsafe { enter_el1_kernel(entry, context) }
    }
}

struct Interface {
    mask: AtomicU32,
    online: AtomicBool,
}

static INTERFACES: [Interface; CPU_COUNT] = [const {
    Interface {
        mask: AtomicU32::new(0),
        online: AtomicBool::new(false),
    }
}; CPU_COUNT];

fn sync() {
    // SAFETY: Complete physical GIC accesses before subsequent configuration.
    unsafe { asm!("dsb sy", "isb", options(nostack)) }
}

fn configure_gic(index: usize) {
    Register(GICD).write(3);
    Register(GICD + 0x80).write(u32::MAX);
    let words = if index == 0 { 80 } else { 8 };
    for word in 0..words {
        Register(GICD + 0x400 + word * 4).write(0xa0a0_a0a0);
    }
    Register(GICD + 0x100).write(0x0800_ffff);
    Register(GICC + 8).write(0);
    let priority = Register(GICC + 4);
    priority.write(0xf0);
    sync();
    if priority.read() & 0xff < 0xf0 {
        priority.write(0xff);
        sync();
    }
    let control = Register(GICC);
    control.write((control.read() & 0x60) | 1);
    sync();
}

// 2^(EVNTI + 1) counter ticks per event. At 24 MHz, EVNTI=7 gives about 11 µs.
fn event_interval(frequency: u64) -> u64 {
    let ticks = nonzero_frequency(frequency) / 90_000;
    let mut interval = 0;
    while interval < 15 && 1 << (interval + 2) <= ticks {
        interval += 1;
    }
    interval
}

pub fn nonzero_frequency(frequency: u64) -> u64 {
    if frequency == 0 {
        54_000_000
    } else {
        frequency
    }
}

// Separate arrays keep the entry word and context in the same layout as
// kernel/shim/el2.c. Atomics express the shared access without creating
// mutable aliases. Explicit barriers and cache maintenance publish the pair.
static ENTRIES: [AtomicU64; CPU_COUNT] = [const { AtomicU64::new(0) }; CPU_COUNT];
static CONTEXTS: [AtomicU64; CPU_COUNT] = [const { AtomicU64::new(0) }; CPU_COUNT];

impl Cpu {
    pub fn reset_handoff(&self) {
        for index in 0..CPU_COUNT {
            ENTRIES[index].store(0, Relaxed);
            CONTEXTS[index].store(0, Relaxed);
        }
    }

    pub fn wait_for_entry(&self, index: usize) -> (u64, u64) {
        let entry = &ENTRIES[index];
        while entry.load(Relaxed) == 0 {
            self.wait();
        }
        // SAFETY: The observed entry is the wake flag for the paired context.
        unsafe { asm!("dmb ish", options(nostack)) }
        (entry.load(Relaxed), CONTEXTS[index].load(Relaxed))
    }

    pub fn wake(&self, cpu: u8, start: u64, context: u64) -> u64 {
        let index = usize::from(cpu);
        if !(1..CPU_COUNT).contains(&index) {
            return INVALID_PARAMETERS;
        }
        let entry_word = &ENTRIES[index];
        let context_word = &CONTEXTS[index];
        context_word.store(context, Relaxed);
        // SAFETY: Order the context before publishing a nonzero entry.
        unsafe { asm!("dmb ishst", options(nostack)) }
        entry_word.store(start, Relaxed);
        // SAFETY: Both words are permanent, naturally aligned resident storage
        // at their physical addresses. Clean them before either wake path runs.
        unsafe {
            asm!("dsb ishst", "dc civac, {}", "dc civac, {}", "dsb sy",
                 in(reg) context_word, in(reg) entry_word, options(nostack))
        }
        clean_handoff();
        // BCM2712 numbers cores in Aff1. PSCI passes the logical ID in x0.
        let status = smc(
            CPU_ON64,
            u64::from(cpu) << 8,
            el2_secondary_trampoline as *const () as u64,
            u64::from(cpu),
        );
        // SAFETY: Wake a secondary already parked by firmware as well.
        unsafe { asm!("sev", options(nostack)) }
        status
    }

    pub fn power_down(&self, function: PowerDown) -> u64 {
        smc(function as u64, 0, 0, 0)
    }
}

fn smc(function: u64, first: u64, second: u64, third: u64) -> u64 {
    let status;
    // SAFETY: Only PSCI CPU_ON64 with the resident trampoline, SYSTEM_RESET
    // and SYSTEM_OFF reach firmware. SMCCC uses x0-x3 and returns status in x0.
    unsafe {
        asm!("smc #0",
             inlateout("x0") function => status,
             inlateout("x1") first => _, inlateout("x2") second => _, inlateout("x3") third => _,
             clobber_abi("C"), options(nostack))
    }
    status
}

fn clean_range(address: u64, bytes: u64) {
    let mut line = address & !63;
    while line < address + bytes {
        // SAFETY: These are the fixed XNU handoff fields or physical ranges
        // from its CPU table, in the identity map. Cortex-A76 lines are 64 bytes.
        unsafe { asm!("dc civac, {}", in(reg) line, options(nostack)) }
        line += 64;
    }
    // SAFETY: Complete this clean to PoC before reading the next pointer.
    unsafe { asm!("dsb sy", options(nostack)) }
}

// Secondaries enter with SCTLR_EL1.M=0. Clean the 26B131 ResetHandlerData,
// const_boot_args, boot page tables, cpu_ttep, CpuDataEntries and cpu_data_t
// so they see CPU0's updates with caching disabled.
fn clean_handoff() {
    const RESET_DATA: u64 = 0x4389_0000;
    const RAM: core::ops::Range<u64> = 0x4000_0000..0x4_0000_0000;
    clean_range(RESET_DATA, 0x100);
    clean_range(0x438a_4c40, 0x1000);
    clean_range(0x438a_8000, 0x20000);
    clean_range(0x4393_0000, 0x100);

    // SAFETY: XNU supplies the aligned, initialized physical table address in
    // ResetHandlerData. Its handoff storage is outside the EL2 allocation.
    let entries = unsafe { read_volatile(without_provenance::<u64>((RESET_DATA + 8) as usize)) };
    if !RAM.contains(&entries) || !entries.is_multiple_of(8) {
        return;
    }
    clean_range(entries, 0x200);
    for index in 0..32 {
        let pointer = without_provenance::<u64>(entries as usize + index * 16);
        // SAFETY: CpuDataEntries is the 512-byte table just cleaned, with
        // a natural u64 physical pointer at the start of each 16-byte slot.
        let data = unsafe { read_volatile(pointer) };
        if RAM.contains(&data) {
            clean_range(data, 0x1000);
        }
    }
}
