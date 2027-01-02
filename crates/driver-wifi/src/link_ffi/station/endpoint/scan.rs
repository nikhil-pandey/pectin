//! Scan worker and cancellation from wifi_native_boot.cpp at f7858d46.
use super::{Active, Endpoint, FIRMWARE_CHANNELS, Worker, log_words, wcl_ffi};
use crate::apple::{self, ScanRequest};
use crate::link_ffi::scan::{Consumer, Dat1View};
use crate::station::{MAX_SSIDS, ScanBss};
use core::mem::MaybeUninit;

const ERROR: u32 = 0xe00002bc;
const BAD_ARGUMENT: u32 = 0xe00002c2;
const OFFLINE: u32 = 0xe00002d9;

pub(in crate::link_ffi) struct Delivery<'a> {
    endpoint: &'a Endpoint,
    request: &'a ScanRequest<'a>,
    channels: &'a [u16],
    fallback_noise: i16,
    results: &'a mut Results,
}

#[derive(Default)]
struct Results {
    completed: bool,
    seen: u32,
    reported: u32,
}

impl Delivery<'_> {
    pub(in crate::link_ffi) fn report(&mut self, bss: &mut ScanBss<'_>) {
        self.results.seen = self.results.seen.wrapping_add(1);
        if !apple::matches_scan(self.request.bssid, self.request.ssids, self.channels, bss) {
            return;
        }
        self.results.reported = self.results.reported.wrapping_add(1);
        if bss.phy_noise == 0 && (-127..0).contains(&self.fallback_noise) {
            bss.phy_noise = self.fallback_noise as i8;
            bss.snr = (i32::from(bss.rssi) - i32::from(bss.phy_noise)).max(0) as i16;
        }
        self.endpoint
            .post(&mut self.results.completed, Some(bss), 0);
    }
}

impl Endpoint {
    fn post(&self, completed: &mut bool, bss: Option<&ScanBss<'_>>, status: u32) {
        // SAFETY: Only the radio worker accesses scan_event. The gate
        // copies the encoded prefix before the next record can arrive.
        unsafe {
            wcl_ffi::post_scan(
                self.target(),
                completed,
                bss,
                status,
                &mut (*self.0.get()).scan_event,
            );
        }
    }

    fn refresh_noise(&self, worker: &Worker) {
        // SAFETY: This synchronous query runs on the station's only
        // worker, outside the scan command and without the endpoint lock.
        if let Some(noise) = unsafe { worker.read_noise() } {
            self.locked(|fields| {
                // SAFETY: The lock serializes registry signal getters.
                unsafe { (*fields).cached_noise = noise }
            });
        }
    }

    fn run_scan(
        &self,
        worker: &Worker,
        dat1: Dat1View<'_>,
        request: &ScanRequest<'_>,
    ) -> Option<()> {
        let mut slots = [MaybeUninit::uninit(); FIRMWARE_CHANNELS];
        // SAFETY: Only this worker changes the published channel list.
        // It does so before checking for a pending scan.
        let inventory = unsafe { &(*self.0.get()).channels };
        let plan = apple::scan_target(
            request.scan_type,
            !request.name.is_empty(),
            request.channel_count,
            request.ssid_count,
            request.channels,
            inventory,
            &mut slots,
        )?;
        let mut names: [&[u8]; MAX_SSIDS] = [&[]; MAX_SSIDS];
        if !plan.names(
            request.name,
            request.ssids,
            request.ssid_count,
            |index, ssid| {
                if let Some(slot) = names.get_mut(index) {
                    *slot = ssid;
                }
            },
        ) {
            return None;
        }
        let count = if plan.single { 1 } else { request.ssid_count };
        let names = names.get(..count as usize)?;
        let prefix = slots.get(..plan.channel_count as usize)?;
        // SAFETY: scan_target initialized this exact prefix of the array.
        let channels = unsafe { prefix.assume_init_ref() };
        // SAFETY: Five promoted unsigned values match the log format.
        unsafe {
            log_words(c"[pectin:wifi] native WCL scan requested type=%u private=%u active=%u channels=%u ssids=%u\n",
                &[request.scan_type.into(), request.private_address.into(), plan.active.into(), plan.channel_count.into(), count.into()]);
        }
        self.refresh_noise(worker);
        let fallback_noise = self.locked(|fields| {
            // SAFETY: Take the same locked snapshot used by signal getters.
            unsafe { (*fields).cached_noise }
        });
        let mut results = Results::default();
        let delivery = Delivery {
            endpoint: self,
            request,
            channels,
            fallback_noise,
            results: &mut results,
        };
        let mut scanner = Active {
            worker,
            consumer: Consumer::Wcl(delivery),
        };
        // SAFETY: The radio lends the worker's own DAT1 registration (or
        // an empty view). All events borrow the frame only during delivery.
        let (ok, completion) = unsafe { scanner.native_scan(dat1, plan.active, channels, names) };
        self.refresh_noise(worker);
        let status = if ok {
            0
        } else {
            completion
                .filter(|status| *status != 0)
                .map_or(ERROR, apple::scan_status)
        };
        self.post(&mut results.completed, None, status);
        // SAFETY: Three unsigned values match the completion log.
        unsafe {
            log_words(
                c"[pectin:wifi] native WCL scan complete status=0x%x seen=%u reported=%u\n",
                &[status.into(), results.seen.into(), results.reported.into()],
            );
        }
        Some(())
    }
}

// SAFETY: The station lends its unique worker and matching DAT1 view.
// The registry and its WCL gate remain registered through delivery.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_service_scan(
    worker: Worker,
    endpoint: &Endpoint,
    dat1: Dat1View<'_>,
) {
    let pending = endpoint.locked(|fields| {
        // SAFETY: The request, busy bit and pending bit share this lock.
        unsafe {
            if !(*fields).scan_pending {
                return false;
            }
            (*fields).scan_running = true;
            (*fields).scan_pending = false;
            true
        }
    });
    if !pending {
        return;
    }

    // SAFETY: queue_scan refuses to overwrite the request while scan_running
    // is set. An abort can clear pending but cannot change these bytes.
    let request = apple::scan_request(unsafe { &(*endpoint.0.get()).scan_request });
    if request
        .as_ref()
        .and_then(|request| endpoint.run_scan(&worker, dat1, request))
        .is_none()
    {
        let (requested, active) =
            request.map_or((0, false), |req| (req.channel_count, req.scan_type == 1));
        // SAFETY: Both values are promoted unsigned words.
        unsafe {
            log_words(c"[pectin:wifi] native WCL scan has no eligible channels (requested=%u active=%u)\n",
                &[requested.into(),active.into()]);
        }
        endpoint.post(&mut false, None, BAD_ARGUMENT);
    }
    endpoint.locked(|fields| {
        // SAFETY: All request borrows ended before reopening the slot.
        unsafe { (*fields).scan_running = false }
    });
}

// SAFETY: Only the station worker suspends requests during restart. It
// retains the existing gate until a queued request has been completed.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_stop_requests(endpoint: &Endpoint) {
    let queued = endpoint.locked(|fields| {
        // SAFETY: Queue writers hold this lock while checking accepting.
        unsafe {
            (*fields).accepting = false;
            let pending = (*fields).scan_pending;
            (*fields).scan_pending = false;
            pending
        }
    });
    if queued {
        endpoint.post(&mut false, None, OFFLINE);
    }
}
