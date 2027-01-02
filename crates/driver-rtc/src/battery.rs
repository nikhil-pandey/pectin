#![forbid(unsafe_code)]

use core::mem::MaybeUninit;

const BATTERY_PRESENT_MIN_MV: u32 = 1_000;

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct BatteryTelemetry {
    pub bbat_ok: bool,
    pub chg_ok: bool,
    pub chg_range_ok: bool,
    pub bbat_uv: u32,
    pub chg_uv: u32,
    pub chg_min_uv: u32,
    pub chg_max_uv: u32,
}

fn uv_to_mv(uv: u32) -> u32 {
    (uv / 1_000).saturating_add(u32::from(uv % 1_000 >= 500))
}

fn is_battery_present(telemetry: &BatteryTelemetry) -> bool {
    telemetry.bbat_ok && uv_to_mv(telemetry.bbat_uv) >= BATTERY_PRESENT_MIN_MV
}

// Keep one slot for the C terminator, even when the caller truncates the log line.
struct LogBuffer<'a> {
    remaining: core::slice::IterMut<'a, MaybeUninit<u8>>,
    capacity: usize,
}

impl<'a> LogBuffer<'a> {
    fn new(bytes: &'a mut [MaybeUninit<u8>]) -> Self {
        Self {
            capacity: bytes.len(),
            remaining: bytes.iter_mut(),
        }
    }

    // Inlining the fixed prefix can emit a call to the target's memcpy,
    // which clobbers XNU's reserved x18. Keep one bounded byte loop.
    #[inline(never)]
    fn append(&mut self, text: &[u8]) {
        let available = self.remaining.len().saturating_sub(1);
        for (&byte, slot) in text.iter().take(available).zip(&mut self.remaining) {
            slot.write(byte);
        }
    }

    fn voltage(&mut self, readable: bool, uv: u32) {
        if !readable {
            self.append(b"n/a");
            return;
        }

        let mut mv = uv_to_mv(uv);
        let mut digits = [0; 10];
        let mut remaining = digits.iter_mut().rev();
        for digit in &mut remaining {
            *digit = b'0'.wrapping_add((mv % 10) as u8);
            mv /= 10;
            if mv == 0 {
                break;
            }
        }
        let start = remaining.len();
        if let Some(number) = digits.get(start..) {
            self.append(number);
        }
        self.append(b"mV");
    }

    fn finish(mut self) -> usize {
        let written = self.capacity.saturating_sub(self.remaining.len());
        if let Some(terminator) = self.remaining.next() {
            terminator.write(0);
        }
        written
    }
}

#[cfg(test)]
pub fn format_voltage(readable: bool, uv: u32, output: &mut [MaybeUninit<u8>]) -> usize {
    let mut buffer = LogBuffer::new(output);
    buffer.voltage(readable, uv);
    buffer.finish()
}

#[repr(C)]
pub(crate) struct BatteryReport {
    pub length: usize,
    pub battery_mv: u32,
    pub charge_mv: u32,
    pub present: bool,
}

pub(crate) fn report(
    telemetry: &BatteryTelemetry,
    output: &mut [MaybeUninit<u8>],
) -> BatteryReport {
    BatteryReport {
        length: format_battery_summary(telemetry, output),
        battery_mv: uv_to_mv(telemetry.bbat_uv),
        charge_mv: uv_to_mv(telemetry.chg_uv),
        present: is_battery_present(telemetry),
    }
}

fn format_battery_summary(telemetry: &BatteryTelemetry, output: &mut [MaybeUninit<u8>]) -> usize {
    let mut buffer = LogBuffer::new(output);
    buffer.append(b"bbat=");
    buffer.voltage(telemetry.bbat_ok, telemetry.bbat_uv);
    if telemetry.bbat_ok {
        buffer.append(if is_battery_present(telemetry) {
            b"(present)"
        } else {
            b"(absent)"
        });
    }
    buffer.append(b" chg=");
    buffer.voltage(telemetry.chg_ok, telemetry.chg_uv);
    buffer.finish()
}
