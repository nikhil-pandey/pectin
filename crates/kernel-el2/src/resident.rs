//! Boot, power management and synchronous exceptions for the Pi 5 image.

#![forbid(unsafe_code)]

use crate::entry::{Cpu, TrapFrame};
use crate::firmware::{self, PowerCall};
use crate::observer::{self, Diagnostic, report};
use core::sync::atomic::{AtomicBool, Ordering::Relaxed};

pub const CPU_COUNT: usize = 4;
pub const BOOT_ARGS: u64 = 0x4828_0000;
const KERNEL_ENTRY: u64 = 0x4300_4000 + (0x09ed_0480 - 0x0700_4000);

pub const HVC: u32 = 0x16;
const SMC: u32 = 0x17;
pub const SYSREG: u32 = 0x18;

pub const EL0_UNHANDLED: u64 = 0x7777_0001;
pub const EL0_TIER1: u64 = 0x7777_0002;
pub const BREADCRUMB: u64 = 0x7777_0003;
const SPI_ROUTE: u64 = 0x7777_0008;
const CLASS_COUNTS: u64 = 0x7777_000c;

static VERBOSE: AtomicBool = AtomicBool::new(false);

impl Cpu {
    fn puts(&self, text: &str) {
        for byte in text.bytes() {
            if byte == b'\n' {
                self.put_byte(b'\r');
            }
            self.put_byte(byte);
        }
    }

    fn field(&self, label: &str, value: u64) {
        self.puts(label);
        self.puts("0x");
        for shift in (0..16).rev() {
            let digit = ((value >> (shift * 4)) & 15) as usize;
            self.put_byte(b"0123456789abcdef"[digit]);
        }
    }

    fn enable_and_report_icache(&self) {
        let (before, after) = self.enable_icache();
        self.puts(" EL2.I=");
        self.put_byte(b'0' + u8::from(before));
        self.put_byte(b'>');
        self.put_byte(b'0' + u8::from(after));
    }
}

pub fn primary(cpu: &Cpu, port: usize) -> ! {
    let verbose = cpu.configure_console(port);
    VERBOSE.store(verbose, Relaxed);
    cpu.reset_handoff();

    cpu.puts("\n============================================================\n");
    cpu.puts("[pectin:el2] Cortex-A76 initialization\n");
    cpu.puts("[pectin:el2] Target: Apple macOS 27.2.1 (26B131) vma2\n");
    let midr = cpu.midr();
    let mmfr0 = cpu.mmfr0();
    let frequency = cpu.frequency();
    cpu.field("[pectin:el2] MIDR=", midr);
    cpu.field(" MMFR0=", mmfr0);
    cpu.field(" CNTFRQ=", frequency);
    cpu.puts("\n[pectin:el2] uart=");
    cpu.puts(if verbose { "verbose" } else { "quiet" });
    cpu.puts("\n");
    cpu.configure(0);

    cpu.field(
        "[pectin:el2] Entering macOS 27.2.1 (26B131) EL1 @ ",
        KERNEL_ENTRY,
    );
    cpu.field(" boot_args=", BOOT_ARGS);
    cpu.puts(" cpu=0");
    cpu.enable_and_report_icache();
    cpu.puts("\n============================================================\n");
    cpu.enter(KERNEL_ENTRY, BOOT_ARGS)
}

pub fn secondary(cpu: &Cpu, index: u64) -> ! {
    if index >= CPU_COUNT as u64 {
        cpu.park();
    }
    let (entry, context) = cpu.wait_for_entry(index as usize);
    cpu.configure(index as usize);
    cpu.field("[EL2 SMP] Secondary CPU online -> EL1 cpu=", index);
    cpu.enable_and_report_icache();
    cpu.puts("\n");
    cpu.enter(entry, context)
}

fn power_call(cpu: &Cpu, frame: &TrapFrame) -> u64 {
    let x = &frame.x;
    match firmware::power_request(x[0], x[1], CPU_COUNT as u32) {
        PowerCall::Reply(result) => result,
        PowerCall::PowerDown(function) => cpu.power_down(function),
        PowerCall::Wake(index) => {
            let status = cpu.wake(index, x[2], x[3]);
            if status != 0 {
                cpu.field("[EL2 wake] cpu=", u64::from(index));
                cpu.field(" status=", status);
                cpu.puts("\n");
            }
            firmware::wake_result(status)
        }
        PowerCall::Unknown => {
            if report(cpu, Diagnostic::Service) {
                cpu.field("[EL2 unknown service] ", x[0]);
                cpu.field(" at ", frame.elr);
                cpu.puts("\n");
            }
            u64::MAX
        }
    }
}

fn register_access(cpu: &Cpu, frame: &mut TrapFrame, iss: u32) {
    // ESR_EL2.ISS without Rt and direction. TID1 traps AIDR and REVIDR.
    const AIDR: u32 = (3 << 20) | (7 << 17) | (1 << 14);
    const REVIDR: u32 = (3 << 20) | (6 << 17);
    let read = iss & 1 != 0;
    let target = ((iss >> 5) & 31) as usize;
    let value = match (read, iss & 0x3f_fc1e) {
        // XNU requires bits 9, 19, 20 and 23 to start Intel programs.
        // EL1 supplies the corresponding Rosetta compatibility services.
        (true, AIDR) => 0x98_0200,
        (true, REVIDR) => cpu.revision(),
        _ => {
            if report(cpu, Diagnostic::RegisterAccess) {
                cpu.puts("[EL2 SYSREG] ");
                cpu.field(if read { "MRS " } else { "MSR " }, u64::from(iss));
                cpu.field(" @ ", frame.elr);
                cpu.puts("\n");
            }
            0
        }
    };
    if read && target < 31 {
        frame.x[target] = value;
    }
    frame.elr = frame.elr.wrapping_add(4);
}

fn service(cpu: &Cpu, frame: &mut TrapFrame, exception: u32) {
    let x = &frame.x;
    let result = match x[0] {
        CLASS_COUNTS if exception == HVC => return observer::snapshot(cpu, frame),
        SPI_ROUTE => cpu.route_spi(x[1] as u32, x[2] as u32 != 0),
        BREADCRUMB => {
            cpu.field("[BREADCRUMB] id=", x[1]);
            cpu.field(" a0=", x[2]);
            cpu.field(" a1=", x[3]);
            cpu.puts("\n");
            0
        }
        EL0_TIER1 => {
            if VERBOSE.load(Relaxed) && report(cpu, Diagnostic::Translation) {
                cpu.field("[EL1-(e) TIER1] pc=", x[1]);
                cpu.field(" insn=", x[2]);
                cpu.field(" page_rewrites=", x[3]);
                cpu.puts("\n");
            }
            0
        }
        EL0_UNHANDLED => {
            if report(cpu, Diagnostic::Unhandled) {
                cpu.field("[EL1-(e) UNHANDLED EL0] pc=", x[1]);
                cpu.field(" insn=", x[2]);
                cpu.field(" pa=", x[3]);
                cpu.puts("\n");
            }
            0
        }
        function if function & 0xffff_0000 == 0xc100_0000 => 0,
        _ => power_call(cpu, frame),
    };
    frame.x[0] = result;
    if exception == SMC {
        frame.elr = frame.elr.wrapping_add(4);
    }
}

pub fn handle_sync(cpu: &Cpu, frame: &mut TrapFrame) {
    let index = cpu.index();
    let begin = cpu.counter();
    let esr = cpu.syndrome();
    let exception = (esr >> 26) as u32 & 0x3f;
    let sampled = observer::sample(index, begin, exception, frame.x[0]);
    let far = cpu.fault_address();
    match exception {
        SYSREG => register_access(cpu, frame, esr as u32 & 0x01ff_ffff),
        HVC | SMC => service(cpu, frame, exception),
        _ => {
            cpu.field("\n[EL2 UNEXPECTED SYNC] EC=", u64::from(exception));
            fatal(cpu, frame, " ESR=", esr, far);
        }
    }
    if sampled {
        observer::finish(index, cpu.counter().wrapping_sub(begin));
    }
}

pub fn unhandled(cpu: &Cpu, frame: &TrapFrame) -> ! {
    fatal(
        cpu,
        frame,
        "\n[EL2 UNHANDLED] ESR=",
        cpu.syndrome(),
        cpu.fault_address(),
    )
}

fn fatal(cpu: &Cpu, frame: &TrapFrame, label: &str, esr: u64, far: u64) -> ! {
    cpu.field(label, esr);
    cpu.field(" ELR=", frame.elr);
    cpu.field(" FAR=", far);
    cpu.puts("\n");
    cpu.park()
}
