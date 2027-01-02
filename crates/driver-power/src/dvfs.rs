//! Pi 5 ARM clock policy from cpu_dvfs_governor.hpp. The Linux ondemand
//! defaults and raspberrypi-cpufreq spacing are retained. Pectin scales
//! load by the current rate to avoid cycling at a steady workload.
#![forbid(unsafe_code)]

use core::mem::MaybeUninit;

mod layout;
pub(crate) mod reporting;

pub const MAX_LEVELS: usize = 32;
pub const MAX_CPUS: usize = 8;
const STEP_HZ: u32 = 100_000_000;

#[repr(C)]
pub struct Table {
    pub count: u32,
    pub hz: [u32; MAX_LEVELS],
}

#[derive(Clone, Copy)]
#[repr(C)]
pub struct Params {
    pub up_permille: u32,
    pub down_factor: u32,
    pub target_permille: u32,
}

impl Params {
    pub fn new(up_permille: u32, down_factor: u32) -> Self {
        Self {
            up_permille,
            down_factor,
            target_permille: up_permille.wrapping_mul(4) / 5,
        }
    }
}

#[repr(C)]
pub struct State {
    pub idx: u32,
    pub rate_mult: u32,
}

/// Boot arguments and the initial firmware and kernel readings.
#[repr(C)]
pub struct Options {
    pub on: u32,
    pub sample_ms: u32,
    pub up_percent: u32,
    pub down_factor: u32,
    pub pmic_s: u32,
    pub min_hz: u32,
    pub max_hz: u32,
    pub current_hz: u32,
    pub tick_hz: i32,
    pub cpus: u32,
}

#[repr(u32)]
pub enum Status {
    Enabled,
    Disabled,
    NoRange,
    NoTicks,
}

#[repr(C)]
pub struct Startup {
    pub tick_ns: u64,
    pub params: Params,
    pub state: State,
    pub cpus: u32,
    pub sample_ms: u32,
    pub pmic_s: u32,
    pub status: Status,
}

#[repr(C)]
pub struct ArmReply {
    pub failures: u64,
    pub consecutive: u32,
    pub index: u32,
    pub changed: bool,
    pub accepted: bool,
    pub log_failure: bool,
}

#[repr(C)]
pub struct V3dCheck {
    pub exact: bool,
    pub restore: bool,
    pub satisfied: bool,
}

pub fn check_v3d(target: u32, current: u32) -> V3dCheck {
    let exact = ack_exact(target, current);
    V3dCheck {
        exact,
        // Do not attempt a write on a failed read or without a target.
        restore: target != 0 && current != 0 && !exact,
        satisfied: target == 0 || exact,
    }
}

#[repr(C)]
pub struct Load {
    pub prev_idle: [u32; MAX_CPUS],
    pub prev_sample_ns: u64,
    pub weighted: u64,
    pub ms: u64,
    pub peak: u32,
}

impl Load {
    pub fn sample(
        &mut self,
        now_ns: u64,
        tick_ns: u64,
        idle: &[u32; MAX_CPUS],
        valid: u32,
        cpu_count: u32,
    ) -> u32 {
        let elapsed = now_ns.wrapping_sub(self.prev_sample_ns);
        self.prev_sample_ns = now_ns;
        let mut busiest = 0;
        let counters = self.prev_idle.iter_mut().zip(idle).take(cpu_count as usize);
        for (cpu, (previous, &ticks)) in counters.enumerate() {
            // An unreadable CPU must never lower the clock. Keep its last
            // counter, but continue updating the other CPUs in this window.
            if valid & (1 << cpu) == 0 {
                busiest = 1000;
                continue;
            }
            busiest = busiest.max(load_permille(*previous, ticks, tick_ns, elapsed));
            *previous = ticks;
        }
        let ms = elapsed / 1_000_000;
        self.weighted = self
            .weighted
            .wrapping_add(u64::from(busiest).wrapping_mul(ms));
        self.ms = self.ms.wrapping_add(ms);
        self.peak = self.peak.max(busiest);
        busiest
    }
}

// Charge the window to the acknowledged level before the governor can request another.
pub fn account_time(
    times: &mut [u64; MAX_LEVELS],
    previous_ns: &mut u64,
    level: u32,
    count: u32,
    now_ns: u64,
) {
    let index = if level < count { level as usize } else { 0 };
    if let Some(time) = times.get_mut(index) {
        *time = time.wrapping_add(now_ns.wrapping_sub(*previous_ns));
    }
    *previous_ns = now_ns;
}

#[repr(C)]
pub struct OperatingPoint {
    pub hz: u32,
    pub sram_mv: u32,
}

impl Table {
    pub fn start(&mut self, options: Options) -> Startup {
        self.build(options.min_hz, options.max_hz);
        let tick_ns = match options.tick_hz {
            1..=10_000 => 1_000_000_000 / options.tick_hz as u64,
            _ => 0,
        };
        // Preserve the first disabled reason printed by the mailbox driver.
        let status = if options.on == 0 {
            Status::Disabled
        } else if self.count < 2 {
            Status::NoRange
        } else if tick_ns == 0 {
            Status::NoTicks
        } else {
            Status::Enabled
        };
        Startup {
            tick_ns,
            params: Params::new(
                options.up_percent.clamp(10, 95) * 10,
                options.down_factor.clamp(1, 100),
            ),
            state: State {
                idx: self.nearest_index(options.current_hz.into()),
                rate_mult: 1,
            },
            cpus: options.cpus.clamp(1, MAX_CPUS as u32),
            sample_ms: options.sample_ms.clamp(20, 1000),
            pmic_s: match options.pmic_s {
                0 => 0,
                seconds => seconds.max(5),
            },
            status,
        }
    }

    // Record a nonzero firmware rate even when it exceeds the requested
    // rate. A missing reply leaves both the clock and level untouched.
    pub fn arm_reply(
        &self,
        request: u32,
        actual: u32,
        previous: u32,
        failures: u64,
        consecutive: u32,
    ) -> ArmReply {
        let accepted = ack_accepted(request, actual);
        let failures = failures.wrapping_add(u64::from(!accepted));
        ArmReply {
            failures,
            consecutive: if accepted {
                0
            } else {
                consecutive.wrapping_add(1)
            },
            index: if actual == 0 {
                0
            } else {
                self.nearest_index(actual.into())
            },
            changed: actual != 0 && actual != previous,
            accepted,
            log_failure: !accepted && failures <= 4,
        }
    }

    pub fn build(&mut self, min: u32, max: u32) {
        // Reserve the last slot for the exact firmware maximum, even off-grid.
        let mut rate = if min == 0 { max } else { min };
        self.count = 0;
        for (index, level) in self.hz.iter_mut().enumerate() {
            if max == 0 || rate == 0 {
                *level = 0;
                continue;
            }
            if rate >= max || index == MAX_LEVELS - 1 {
                *level = max;
                rate = 0;
            } else {
                *level = rate;
                rate = rate.saturating_add(STEP_HZ);
            }
            self.count += 1;
        }
    }

    fn levels(&self) -> &[u32] {
        self.hz.get(..self.count as usize).unwrap_or(&self.hz)
    }

    pub fn cap_index(&self, cap: u32) -> u32 {
        self.levels()
            .iter()
            .rposition(|&hz| cap == 0 || hz <= cap)
            .unwrap_or(0) as u32
    }

    pub fn nearest_index(&self, hz: u64) -> u32 {
        // Prefer the faster rate on a tie.
        let mut best = 0;
        let mut distance = u64::MAX;
        for (i, &level) in self.levels().iter().enumerate() {
            let delta = hz.abs_diff(u64::from(level));
            if delta <= distance {
                best = i as u32;
                distance = delta;
            }
        }
        best
    }

    #[cfg(test)]
    pub fn collapse_to_endpoints(&mut self) {
        if self.count > 2 {
            if let Some(&top) = self.levels().last() {
                self.hz[1] = top;
            }
            for level in self.hz.iter_mut().take(self.count as usize).skip(2) {
                *level = 0;
            }
            self.count = 2;
        }
    }

    // The governor thread records the actual level only after firmware responds.
    pub fn evaluate(&self, params: Params, state: &mut State, busiest: u32, cap: u32) -> u32 {
        if self.count == 0 {
            return 0;
        }
        let top = self.cap_index(cap);
        state.idx = state.idx.min(self.count - 1);
        if busiest > params.up_permille {
            if state.idx < top {
                state.rate_mult = params.down_factor;
            }
            state.rate_mult = state.rate_mult.max(1);
            return top;
        }

        state.rate_mult = 1;
        if state.idx > top {
            return top;
        }
        let Some(&current) = self.hz.get(state.idx as usize) else {
            return top;
        };
        let current = u64::from(current);
        let next_hz =
            current * u64::from(busiest.min(1000)) / u64::from(params.target_permille.max(1));
        let next = self.nearest_index(next_hz).min(top);
        // A proportional change must exceed a full step. Boosts and caps bypass this rule.
        if next_hz.abs_diff(current) <= u64::from(STEP_HZ) {
            state.idx
        } else {
            next
        }
    }

    pub fn encode(&self, points: &mut [MaybeUninit<OperatingPoint>; MAX_LEVELS]) -> bool {
        if !(2..=MAX_LEVELS).contains(&(self.count as usize)) {
            return false;
        }
        let mut previous = 0;
        for (&hz, point) in self.levels().iter().zip(points) {
            if hz <= previous {
                return false;
            }
            // Firmware doesn't provide per-level SRAM voltages.
            point.write(OperatingPoint { hz, sram_mv: 0 });
            previous = hz;
        }
        true
    }

    pub fn format_time(&self, times: &[u64], output: &mut [MaybeUninit<u8>]) -> u32 {
        let mut text = Text::new(output);
        for (i, &hz) in self.levels().iter().enumerate() {
            if i != 0 {
                text.push(b' ');
            }
            let tenths = times.get(i).copied().unwrap_or(0) / 100_000_000;
            text.decimal(u64::from(hz / 1_000_000));
            text.push(b':');
            text.decimal(tenths / 10);
            text.push(b'.');
            text.decimal(tenths % 10);
        }
        text.finish()
    }
}

// Firmware can cap a request below the requested rate. A higher rate beyond
// half a step signals that the clock did not come down.
pub fn ack_accepted(request: u32, actual: u32) -> bool {
    actual != 0 && actual <= request.saturating_add(STEP_HZ / 2)
}

pub fn ack_exact(request: u32, actual: u32) -> bool {
    actual != 0 && actual.abs_diff(request) <= STEP_HZ / 2
}

pub fn load_permille(previous: u32, now: u32, tick_ns: u64, elapsed_ns: u64) -> u32 {
    if elapsed_ns == 0 || tick_ns == 0 {
        return 0;
    }
    // XNU's idle counter is a wrapping 32-bit count of truncated ticks.
    let idle_ns = u64::from(now.wrapping_sub(previous)).wrapping_mul(tick_ns);
    let busy_ns = elapsed_ns.saturating_sub(idle_ns);
    (busy_ns.wrapping_mul(1000) / elapsed_ns) as u32
}

// The IORegistry value is a truncated C string. Reserve a byte for the terminator.
struct Text<'a> {
    bytes: core::slice::IterMut<'a, MaybeUninit<u8>>,
    written: u32,
}

impl<'a> Text<'a> {
    fn new(output: &'a mut [MaybeUninit<u8>]) -> Self {
        Self {
            bytes: output.iter_mut(),
            written: 0,
        }
    }

    fn push(&mut self, byte: u8) {
        if self.bytes.len() > 1
            && let Some(slot) = self.bytes.next()
        {
            slot.write(byte);
            self.written += 1;
        }
    }

    fn decimal(&mut self, mut value: u64) {
        let mut digits = [0u8; 20];
        let mut count = 0;
        for digit in &mut digits {
            *digit = b'0' + (value % 10) as u8;
            count += 1;
            value /= 10;
            if value == 0 {
                break;
            }
        }
        for &digit in digits.iter().take(count).rev() {
            self.push(digit);
        }
    }

    fn finish(mut self) -> u32 {
        if let Some(slot) = self.bytes.next() {
            slot.write(0);
        }
        self.written
    }
}

#[cfg(test)]
pub fn append_dec(output: &mut [MaybeUninit<u8>], pos: u32, value: u64) -> u32 {
    let start = (pos as usize).min(output.len().saturating_sub(1));
    let mut text = Text::new(output.get_mut(start..).unwrap_or_default());
    text.decimal(value);
    start as u32 + text.finish()
}
