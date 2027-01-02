//! End of the native station loop from wifi_native_boot.cpp at fc923d14.
use super::{Active, Endpoint, Worker, wcl_ffi};
use crate::link::Port;
use crate::link_ffi::scan::Dat1View;
use crate::reports::Quality;
use crate::sdio_ffi::{kpi_IOSleep, kpi_nanoseconds_to_absolutetime};
use crate::worker::timing::{CONNECTED, WorkerSchedule, schedule};
use core::cell::Cell;
use core::mem::offset_of;

// SAFETY: 26B131 KPI declared by kernel/runtime/darwin_abi.hpp.
unsafe extern "C" {
    fn kpi_mach_absolute_time() -> u64;
}

// Only the station worker changes these counters. Synchronous packet
// delivery during a firmware query can update tx and rx. Read both after
// confirming the peer and again after the command gate has returned.
#[repr(C)]
pub(super) struct Activity {
    tx: Cell<u64>,
    pub(super) rx: Cell<u64>,
    reported_us: Cell<u64>,
    reported_tx: Cell<u64>,
    reported_rx: Cell<u64>,
    last_telemetry_us: Cell<u64>,
}

const _: () = {
    assert!(size_of::<Activity>() == 48 && align_of::<Activity>() == 8);
    assert!(offset_of!(Activity, tx) == 0 && offset_of!(Activity, rx) == 8);
    assert!(offset_of!(Activity, reported_us) == 16 && offset_of!(Activity, reported_tx) == 24);
    assert!(
        offset_of!(Activity, reported_rx) == 32 && offset_of!(Activity, last_telemetry_us) == 40
    );
};

impl Activity {
    fn baseline(&self, now: u64) {
        self.reported_us.set(now);
        self.reported_tx.set(self.tx.get());
        self.reported_rx.set(self.rx.get());
    }

    fn update(
        &self,
        endpoint: &Endpoint,
        active: &mut Active<'_>,
        connected: bool,
        interval_us: u32,
    ) {
        let now = active.transport().split().1.now_us();
        if !connected {
            self.baseline(now);
            return;
        }
        if now.wrapping_sub(self.last_telemetry_us.get()) < u64::from(interval_us) {
            return;
        }
        self.last_telemetry_us.set(now);
        let rssi = active.read_rssi();
        let noise = active.read_noise();
        let rate = active.read_rate();
        let nrate = active.read_nrate();
        if rssi.is_some() || noise.is_some() || rate.is_some() || nrate.is_some() {
            endpoint.locked(|fields| {
                // SAFETY: Registry signal and rate getters take this lock.
                // Retain each previous measurement if its own query failed.
                unsafe {
                    if let Some(value) = rssi {
                        (*fields).cached_rssi = value;
                    }
                    if let Some(value) = noise {
                        (*fields).cached_noise = value;
                    }
                    if let Some(value) = rate {
                        (*fields).cached_rate_mbps = value;
                    }
                    if let Some(value) = nrate {
                        (*fields).cached_nrate = value;
                    }
                }
            });
        }
        let Some(rssi) = rssi else { return };
        // Preserve the independent five-second minimum between quality
        // posts even when packet traffic changes the measurement interval.
        if now.wrapping_sub(self.reported_us.get()) < 5_000_000 || !active.confirms_peer() {
            return;
        }
        let noise = endpoint.locked(|fields| {
            // SAFETY: Snapshot only this cached field before posting.
            unsafe { (*fields).cached_noise }
        });
        let link = Quality {
            rssi,
            noise,
            tx_packets: self.tx.get().wrapping_sub(self.reported_tx.get()) as u32,
            rx_packets: self.rx.get().wrapping_sub(self.reported_rx.get()) as u32,
        };
        // SAFETY: The registered station and local report remain live
        // through the synchronous post. No endpoint lock is held.
        unsafe { wcl_ffi::post_quality(endpoint.target(), &link) };
        self.baseline(now);
    }
}

fn deadline_ms(ms: u16) -> u64 {
    let mut delta = 0;
    // SAFETY: The conversion writes one local tick count. The original
    // worker samples mach_absolute_time only after converting the delay.
    unsafe {
        kpi_nanoseconds_to_absolutetime(u64::from(ms) * 1_000_000, &mut delta);
        kpi_mach_absolute_time().wrapping_add(delta)
    }
}

fn wait(
    endpoint: &Endpoint,
    active: &mut Active<'_>,
    dat1: Dat1View<'_>,
    schedule: WorkerSchedule,
) {
    if let (Some(filter), Some(registration)) = (dat1.filter, dat1.registration) {
        if schedule.interrupt_ms == 0 {
            return;
        }
        if filter.rearm(registration, active.transport().split().1.host) {
            filter.wait(deadline_ms(schedule.interrupt_ms));
            return;
        }
    }
    // The original idle path sampled radio_up without synchronization.
    // Use the setter's existing lock only when the two intervals differ.
    let poll_up = schedule.poll_up_ms == schedule.poll_down_ms
        || endpoint.locked(|fields| {
            // SAFETY: The registry and worker protect radio_up with this lock.
            unsafe { (*fields).radio_up }
        });
    let ms = if poll_up {
        schedule.poll_up_ms
    } else {
        schedule.poll_down_ms
    };
    // SAFETY: The station thread holds no lock while polling.
    unsafe { kpi_IOSleep(ms.into()) };
}

// SAFETY: After service and scan delivery, the native worker lends the
// registered station, its counters and the matching optional DAT1 view.
// Only the filter is shared with the interrupt handler.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_finish_pass(
    worker: Worker,
    endpoint: &Endpoint,
    activity: &Activity,
    dat1: Dat1View<'_>,
    tx: u8,
    rx_more: bool,
    retry_pending: bool,
) {
    let mut active = Active::new(&worker);
    let phase = active.events().phase;
    let schedule = schedule(phase, tx, rx_more, retry_pending);
    activity.update(
        endpoint,
        &mut active,
        phase == CONNECTED,
        schedule.telemetry_us,
    );
    wait(endpoint, &mut active, dat1, schedule);
}
