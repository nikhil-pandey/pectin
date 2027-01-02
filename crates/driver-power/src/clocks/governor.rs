//! Firmware clock governor and XNU reporting from vc_mailbox.cpp at be8add84.

use super::{
    CEILING, GOVERNED, MHZ, Object, Range, argument, arm_clock, channel, hot, kpi_IOCreateThread,
    limits, sleep, soc_temperature,
};
use crate::cpu_report;
use crate::dvfs::reporting::{Readings, Schedule, TEXT_BYTES};
use crate::dvfs::{
    self, Load, MAX_CPUS, MAX_LEVELS, Options, Params, Startup, State, Status, Table,
};
use crate::pmic_ffi::{self, now_nsec};
use core::ffi::{CStr, c_char};
use core::mem::MaybeUninit;
use core::ptr;
use core::sync::atomic::{
    AtomicU32,
    Ordering::{Acquire, Relaxed, Release},
};
use pectin_kernel_iokit::log_words;
use pectin_platform_mailbox_channel::{ARM, MEASURED, RATE, clock};

// SAFETY: XNU 26B131 declarations and method table symbols from darwin_abi.hpp.
unsafe extern "C" {
    static kpi_hz: i32;
    static kpi_gMetaClass_IOService: u64;
    static kpi_vtable_IOService: u64;
    fn kpi_ml_get_cpu_count() -> u32;
    fn kpi_cpu_to_processor(cpu: i32) -> Object;
    fn kpi_processor_info(
        processor: Object,
        flavor: i32,
        host: *mut Object,
        info: *mut u32,
        count: *mut u32,
    ) -> i32;
    fn kpi_IOService_getPlatform() -> Object;
    fn kpi_IORegistryEntry_setPropU64(
        entry: Object,
        key: *const c_char,
        value: u64,
        bits: u32,
    ) -> bool;
    fn kpi_IORegistryEntry_setPropStr(
        entry: Object,
        key: *const c_char,
        value: *const c_char,
    ) -> bool;
}

// The boot thread initializes the worker, then hands it exclusively to
// IOCreateThread. Registry and SMC clients never borrow this mutable state.
struct Worker {
    enabled: bool,
    config: Startup,
    table: Table,
    current: AtomicU32,
    transitions: u64,
    failures: u64,
    consecutive: u32,
    restores: u64,
    load: Load,
    times: [u64; MAX_LEVELS],
    time_text: [MaybeUninit<u8>; TEXT_BYTES],
    pmic_text: [u8; 1024],
    state: [u8; 48],
}

static mut WORKER: Worker = Worker {
    enabled: false,
    config: Startup {
        tick_ns: 0,
        params: Params {
            up_permille: 0,
            down_factor: 0,
            target_permille: 0,
        },
        state: State {
            idx: 0,
            rate_mult: 0,
        },
        cpus: 0,
        sample_ms: 0,
        pmic_s: 0,
        status: Status::Enabled,
    },
    table: Table {
        count: 0,
        hz: [0; MAX_LEVELS],
    },
    current: AtomicU32::new(0),
    transitions: 0,
    failures: 0,
    consecutive: 0,
    restores: 0,
    load: Load {
        prev_idle: [0; MAX_CPUS],
        prev_sample_ns: 0,
        weighted: 0,
        ms: 0,
        peak: 0,
    },
    times: [0; MAX_LEVELS],
    time_text: [MaybeUninit::new(0); TEXT_BYTES],
    pmic_text: [0; 1024],
    state: [0; 48],
};

fn arm_read(tag: u32) -> u32 {
    clock::request(tag, ARM, 0, 0, |words| channel().send(words)).unwrap_or_default()
}

fn idle_ticks(cpu: usize) -> Option<u32> {
    let mut info = [0; 4];
    let mut count = 4;
    let mut host = ptr::null_mut();
    // SAFETY: CPU is bounded by MAX_CPUS. PROCESSOR_CPU_LOAD_INFO (2)
    // writes four counters, with CPU_STATE_IDLE at index 2.
    unsafe {
        let processor = kpi_cpu_to_processor(cpu as i32);
        if processor.is_null()
            || kpi_processor_info(processor, 2, &mut host, info.as_mut_ptr(), &mut count) != 0
            || count < 4
        {
            return None;
        }
    }
    Some(info[2])
}

impl Worker {
    fn set_state(&mut self, state: &CStr) {
        let mut text = state.to_bytes().iter().copied();
        for slot in &mut self.state[..47] {
            *slot = text.next().unwrap_or_default();
            if *slot == 0 {
                return;
            }
        }
        self.state[47] = 0;
    }

    // A missing counter counts as fully busy. A failed reading must
    // never be the reason for lowering the CPU clock.
    fn busiest(&mut self, now: u64) -> u32 {
        let mut idle = [0; MAX_CPUS];
        let mut valid = 0;
        for (cpu, slot) in idle.iter_mut().take(self.config.cpus as usize).enumerate() {
            if let Some(value) = idle_ticks(cpu) {
                *slot = value;
                valid |= 1 << cpu;
            }
        }
        self.load
            .sample(now, self.config.tick_ns, &idle, valid, self.config.cpus)
    }

    fn set_hz(&mut self, mut hz: u32, release: bool) {
        let Some(ack) = channel().with_clocks(|clocks| {
            // Recheck after taking the lock. The load sample may predate
            // a thermal event or a lower user ceiling.
            let ceiling = limits(clocks, hot()).arm;
            if release || (ceiling != 0 && hz > ceiling) {
                hz = ceiling;
            }
            let ack = if hz == 0 { 0 } else { arm_clock(clocks, hz) };
            if release {
                GOVERNED.store(false, Release);
            }
            ack
        }) else {
            return;
        };
        let reply = self.table.arm_reply(
            hz,
            ack,
            self.current.load(Relaxed),
            self.failures,
            self.consecutive,
        );
        if ack != 0 {
            if reply.changed {
                self.transitions = self.transitions.wrapping_add(1);
            }
            self.current.store(ack, Release);
            self.config.state.idx = reply.index;
        }
        self.failures = reply.failures;
        self.consecutive = reply.consecutive;
        if reply.log_failure {
            // SAFETY: The three unsigned fields occupy Darwin argument words.
            unsafe {
                log_words(c"[pectin:clock] SET_CLOCK_RATE(ARM, %u MHz) not honoured: call=%u ack=%u MHz\n",
                    &[(hz/MHZ).into(), u64::from(ack != 0), (ack/MHZ).into()]);
            }
        }
    }

    // A change in ARM turbo can move V3D. Use the current policy in a
    // separate lock interval, including requests made since the ARM change.
    fn keep_v3d(&mut self) {
        let restored = channel().with_clocks(|clocks| {
            let want = limits(clocks, hot()).v3d;
            let current = clocks.v3d(0).unwrap_or_default();
            if !dvfs::check_v3d(want, current).restore {
                return None;
            }
            let ack = clocks.v3d(want).unwrap_or_default();
            Some((current, want, ack))
        });
        let Some(Some((current, want, ack))) = restored else {
            return;
        };
        self.restores = self.restores.wrapping_add(1);
        if self.restores <= 4 {
            // SAFETY: Three unsigned MHz values, after unlocking.
            unsafe {
                log_words(c"[pectin:clock] V3D was %u MHz after the ARM change; requested %u MHz -> %u MHz\n",
                    &[(current/MHZ).into(), (want/MHZ).into(), (ack/MHZ).into()]);
            }
        }
    }

    fn sample_rails(&mut self) {
        if self.config.pmic_s != 0 {
            pmic_ffi::sample(channel(), &mut self.pmic_text);
        }
    }

    fn publish(&mut self) {
        // SAFETY: The platform expert is borrowed. Each setter copies its
        // value synchronously. The formatter writes a NUL in this fixed buffer.
        unsafe {
            let pe = kpi_IOService_getPlatform();
            if pe.is_null() {
                return;
            }
            let measured = arm_read(MEASURED);
            let number = |key: &CStr, value| {
                kpi_IORegistryEntry_setPropU64(pe, key.as_ptr(), value, 64);
            };
            kpi_IORegistryEntry_setPropStr(pe, c"Pi5CPUDVFS".as_ptr(), self.state.as_ptr().cast());
            number(c"Pi5CPUFrequencyHz", self.current.load(Acquire).into());
            number(c"Pi5CPUMeasuredFrequencyHz", measured.into());
            number(c"Pi5CPUFrequencyMinHz", super::ARM_LOW.load(Relaxed).into());
            number(
                c"Pi5CPUFrequencyMaxHz",
                super::ARM_HIGH.load(Relaxed).into(),
            );
            number(c"Pi5CPUFrequencyCeilingHz", CEILING.load(Acquire).into());
            number(c"Pi5CPUFrequencyTransitions", self.transitions);
            number(c"Pi5CPUDVFSSetFailures", self.failures);
            number(c"Pi5CPUDVFSV3DRestores", self.restores);
            self.table.format_time(&self.times, &mut self.time_text);
            kpi_IORegistryEntry_setPropStr(
                pe,
                c"Pi5CPUTimeInStateSeconds".as_ptr(),
                self.time_text.as_ptr().cast(),
            );
        }
    }

    fn summary(&mut self) {
        let measured_hz = arm_read(MEASURED);
        let milli_c = soc_temperature().unwrap_or_default();
        let arm_hz = self.current.load(Relaxed);
        let core = crate::latest_pmic();
        let (core_uv, core_ua) = core.unwrap_or_default();
        let sample = Readings {
            core_uv,
            core_ua,
            arm_hz,
            measured_hz,
            milli_c,
            paired: core.is_some(),
        };
        self.load.summarize(&self.table, &self.times, &sample, &mut self.time_text, |s, times| {
            // SAFETY: Both strings are terminated and live until return.
            // Keep all 15 Darwin argument words in the native log order.
            unsafe {
                let format = c"[pectin:clock] %s arm=%u MHz meas=%u MHz busiest-cpu load avg=%llu.%llu%% peak=%u.%u%% \
                             transitions=%llu set-failures=%llu v3d-restores=%llu die=%u.%u C core=%llu uV %llu uA \
                             tis[s] %s\n";
                log_words(format,
                    &[self.state.as_ptr() as u64, s.arm_mhz.into(), s.measured_mhz.into(), s.average, s.average_tenth,
                      s.peak.into(), s.peak_tenth.into(), self.transitions, self.failures, self.restores,
                      s.degrees.into(), s.degree_tenth.into(), s.core_uv, s.core_ua, times.as_ptr() as u64]);
            }
        });
    }

    fn give_up(&mut self) {
        self.enabled = false;
        // Transfer ownership as part of the final governor write. Until
        // then external ARM requests change only the ceiling.
        self.set_hz(CEILING.load(Acquire), true);
        self.keep_v3d();
        self.set_state(c"off (self-test or mailbox failure)");
        // SAFETY: Static reason followed by the acknowledged MHz word.
        unsafe {
            log_words(
                c"[pectin:clock] governor off: %s; ARM back at %u MHz\n",
                &[
                    c"SET_CLOCK_RATE kept failing".as_ptr() as u64,
                    (self.current.load(Relaxed) / MHZ).into(),
                ],
            );
        }
    }

    fn run(&mut self) {
        sleep(60_000);
        let mut previous = now_nsec();
        if self.enabled {
            channel().with_clocks(|_| GOVERNED.store(true, Release));
            self.set_state(c"ondemand");
            let params = self.config.params;
            let count = self.table.count;
            let top = self
                .table
                .hz
                .get(count.wrapping_sub(1) as usize)
                .copied()
                .unwrap_or_default();
            // SAFETY: All fields are unsigned words. Zero means skip_turbo
            // is disabled on every clock write, as on the native path.
            unsafe {
                let format = c"[pectin:clock] governor on: %u levels %u..%u MHz, sample %u ms, up %u%%, target %u%%, \
                             down factor %u, skip_turbo=%u\n";
                log_words(
                    format,
                    &[
                        count.into(),
                        (self.table.hz[0] / MHZ).into(),
                        (top / MHZ).into(),
                        self.config.sample_ms.into(),
                        (params.up_permille / 10).into(),
                        (params.target_permille / 10).into(),
                        params.down_factor.into(),
                        0,
                    ],
                );
            }
        }
        self.sample_rails();
        let now = now_nsec();
        self.load.prev_sample_ns = now;
        for (cpu, slot) in self
            .load
            .prev_idle
            .iter_mut()
            .take(self.config.cpus as usize)
            .enumerate()
        {
            if let Some(value) = idle_ticks(cpu) {
                *slot = value;
            }
        }
        let mut schedule = Schedule::start(
            now,
            self.config.pmic_s,
            self.enabled,
            self.config.sample_ms,
            self.config.state.rate_mult,
        );
        loop {
            sleep(schedule.sleep_ms);
            let now = now_nsec();
            dvfs::account_time(
                &mut self.times,
                &mut previous,
                self.config.state.idx,
                self.table.count,
                now,
            );
            if self.enabled {
                let busiest = self.busiest(now);
                let next = self.table.evaluate(
                    self.config.params,
                    &mut self.config.state,
                    busiest,
                    CEILING.load(Acquire),
                );
                if next != self.config.state.idx
                    && let Some(&hz) = self.table.hz.get(next as usize)
                {
                    self.set_hz(hz, false);
                    self.keep_v3d();
                }
                if self.consecutive >= 20 {
                    self.give_up();
                }
            }
            schedule.tick(
                now,
                self.enabled,
                self.config.sample_ms,
                self.config.state.rate_mult,
            );
            if schedule.sample_rails {
                self.sample_rails();
            }
            if schedule.publish {
                self.publish();
            }
            if schedule.summarize {
                self.summary();
            }
        }
    }
}

unsafe extern "C" fn thread(_: Object) {
    let worker = &raw mut WORKER;
    // SAFETY: Startup relinquishes this state before spawning the sole worker.
    unsafe { (*worker).run() }
}

/// # Safety
/// Board discovery supplies checked IOService slots and starts this worker once.
pub(super) unsafe fn start(slots: &[u32; 3], arm: Range) {
    let on = argument(c"pi5_dvfs", 1);
    let sample_ms = argument(c"pi5_dvfs_ms", 100);
    let up_percent = argument(c"pi5_dvfs_up", 50);
    let down_factor = argument(c"pi5_dvfs_down", 50);
    let pmic_s = argument(c"pi5_dvfs_pmic_s", 30);
    let current_hz = arm_read(RATE);
    let storage = &raw mut WORKER;
    // SAFETY: XNU supplies the tick rate and processor count. Discovery
    // has exclusive access to the worker's storage until IOCreateThread.
    let (tick_hz, cpus, worker) = unsafe { (kpi_hz, kpi_ml_get_cpu_count(), &mut *storage) };
    let config = worker.table.start(Options {
        on,
        sample_ms,
        up_percent,
        down_factor,
        pmic_s,
        min_hz: arm.low,
        max_hz: arm.high,
        current_hz,
        tick_hz,
        cpus,
    });
    // Store the fields individually. A full copy of the 48-byte boot
    // configuration pulls in a memcpy that uses XNU's reserved x18.
    worker.config.sample_ms = config.sample_ms;
    worker.config.params = config.params;
    worker.config.state = config.state;
    worker.current.store(current_hz, Relaxed);
    worker.config.tick_ns = config.tick_ns;
    worker.config.cpus = config.cpus;
    worker.config.pmic_s = config.pmic_s;
    worker.config.status = config.status;
    let why = match worker.config.status {
        Status::Enabled => None,
        Status::Disabled => Some(c"pi5_dvfs=0"),
        Status::NoRange => Some(c"firmware reported no ARM clock range"),
        Status::NoTicks => Some(c"kernel hz unavailable"),
    };
    worker.enabled = why.is_none();
    let [methods, configure, update] = *slots;
    // SAFETY: The selected release supplies live table and metaclass
    // addresses. Both generated report slots are checked by the linker.
    unsafe {
        if worker.enabled
            && !cpu_report::start(
                &worker.table,
                current_hz,
                (&raw const kpi_gMetaClass_IOService).cast(),
                &raw const kpi_vtable_IOService,
                methods,
                configure,
                update,
            )
        {
            log_words(c"[pectin:clock] CPU residency reporting unavailable\n", &[]);
        }
        worker.set_state(if worker.enabled {
            c"starting (boot clock for 60 s)"
        } else {
            c"off"
        });
        let mode = if worker.enabled {
            c"starts after the 60 s boot hold"
        } else {
            c"off"
        };
        let separator = if why.is_some() { c" - " } else { c"" };
        log_words(
            c"[pectin:clock] ARM %u..%u MHz, %u CPUs, hz=%d: governor %s%s%s\n",
            &[
                (arm.low / MHZ).into(),
                (arm.high / MHZ).into(),
                worker.config.cpus.into(),
                tick_hz as u64,
                mode.as_ptr() as u64,
                separator.as_ptr() as u64,
                why.unwrap_or(c"").as_ptr() as u64,
            ],
        );
        if !worker.enabled && on == 0 {
            worker.set_state(c"off (pi5_dvfs=0)");
        }
        kpi_IOCreateThread(thread, ptr::null_mut());
    }
}
