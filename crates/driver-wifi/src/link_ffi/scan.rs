//! Radio-worker scan loop and DAT1 waits from cyw43455_link.cpp at 3c52bbdb.
use super::station::Report;
use super::{Active, Port, Worker};
#[cfg(target_os = "none")]
use crate::dat1_ffi::{Filter, Registration};
#[cfg(native_wifi_link)]
use crate::link_host::radio;
use crate::station::TARGETED_BYTES;
use crate::station_ffi::EscanTarget;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr;
#[cfg(target_os = "none")]
use pectin_kernel_iokit::log_words;

const TIMEOUT_US: u64 = 6_000_000;
const MORE: u8 = 1;
const RETRY: u8 = 2;

#[repr(C)]
struct Completion {
    received: bool,
    firmware_status: u32,
}

#[repr(C)]
struct Dat1View {
    filter: *const c_void,
    registration: *mut c_void,
}

const _: () = {
    assert!(size_of::<Completion>() == 8 && align_of::<Completion>() == 4);
    assert!(offset_of!(Completion, received) == 0 && offset_of!(Completion, firmware_status) == 4);
    assert!(size_of::<Dat1View>() == 16 && align_of::<Dat1View>() == 8);
    assert!(offset_of!(Dat1View, filter) == 0 && offset_of!(Dat1View, registration) == 8);
};

struct Interrupt<'a> {
    #[cfg(target_os = "none")]
    filter: &'a Filter,
    #[cfg(target_os = "none")]
    registration: *mut Registration,
    #[cfg(native_wifi_link)]
    host: &'a radio::Interrupt,
}

impl Interrupt<'_> {
    fn rearm(&mut self, worker: &mut Active<'_>) -> bool {
        #[cfg(target_os = "none")]
        {
            // SAFETY: The worker exclusively borrows the matching host and
            // registration only during rearm. Interrupts access just the filter.
            unsafe {
                self.filter
                    .rearm(&mut *self.registration, &mut *worker.transport().host)
            }
        }
        #[cfg(native_wifi_link)]
        {
            let _ = worker;
            self.host.rearm()
        }
    }

    fn wait(&self, deadline: u64) {
        #[cfg(target_os = "none")]
        self.filter.wait(deadline);
        #[cfg(native_wifi_link)]
        self.host.wait(deadline);
    }

    fn count(&self) -> u32 {
        #[cfg(target_os = "none")]
        return self.filter.count();
        #[cfg(native_wifi_link)]
        return self.host.count();
    }
}

fn deadline(us: u64) -> u64 {
    #[cfg(target_os = "none")]
    {
        let mut now = 0;
        let mut interval = 0;
        // SAFETY: XNU writes each separate local word synchronously.
        unsafe {
            crate::sdio_ffi::kpi_clock_get_uptime(&mut now);
            crate::sdio_ffi::kpi_nanoseconds_to_absolutetime(us * 1000, &mut interval);
        }
        now.wrapping_add(interval)
    }
    #[cfg(native_wifi_link)]
    {
        radio::now().wrapping_add(us)
    }
}

struct Request<'a> {
    interrupt: Option<Interrupt<'a>>,
    report: Option<Report>,
    context: *mut c_void,
    completion: Option<&'a mut Completion>,
    target: &'a EscanTarget,
}

impl Request<'_> {
    fn pack<'a>(
        &self,
        storage: &'a mut [MaybeUninit<u8>; TARGETED_BYTES],
        version2: bool,
        id: u16,
    ) -> Option<&'a [u8]> {
        // SAFETY: Request borrows the caller's target arrays for the scan.
        // Both profiles write a separate full-sized request buffer.
        let size = unsafe {
            #[cfg(not(native_wifi_cpp))]
            let count = crate::station_ffi::pack_escan(
                storage.as_mut_ptr(),
                version2,
                id,
                Some(self.target),
            );
            #[cfg(native_wifi_cpp)]
            let count = crate::link_host::frames::pack_escan(
                storage.as_mut_ptr(),
                version2,
                id,
                self.target,
            );
            count
        };
        if size == 0 {
            return None;
        }
        let prefix = storage.get(..size as usize)?;
        // SAFETY: A successful pack initialized exactly this command prefix.
        Some(unsafe { prefix.assume_init_ref() })
    }
}

impl Active<'_> {
    fn service_queue(&mut self) -> u8 {
        let events = self.events();
        if events.phase != 3 {
            return 0;
        }
        let context = events.context;
        #[cfg(target_os = "none")]
        {
            let Some(service) = events.service else {
                return 0;
            };
            // SAFETY: The station retains its context for this worker pass.
            // No borrow of the event or transport records spans the call.
            unsafe { service(context) }
        }
        #[cfg(native_wifi_link)]
        {
            // SAFETY: A non-null context is the session's live traffic record.
            unsafe { crate::link_host::native::send_queued(context) }
        }
    }

    pub(super) fn scan_for_join(&mut self, selection: super::station::join::Selection<'_>) -> bool {
        // WCL holds at most ten channels in the same plan that receives
        // the selected beacon. Keep an independent copy while scanning so
        // a synchronous report may update the plan. The host uses a
        // separate, immutable channel list for the entire join.
        let channels = selection.channels();
        #[cfg(target_os = "none")]
        let mut storage = [0u16; 10];
        #[cfg(target_os = "none")]
        let channels = {
            let Some(slots) = storage.get_mut(..channels.len()) else {
                return false;
            };
            for (slot, channel) in slots.iter_mut().zip(channels) {
                *slot = *channel;
            }
            slots
        };
        let targeted = EscanTarget {
            channels: channels.as_ptr(),
            channel_count: channels.len() as u32,
            ..PASSIVE
        };
        let mut scanner = Active {
            worker: self.worker,
            selection: Some(selection),
        };
        let attempts = if targeted.channel_count == 0 { 0 } else { 2 };
        for attempt in 0..=attempts {
            let target = if attempt == attempts {
                &PASSIVE
            } else {
                &targeted
            };
            // The original worker keeps an accepted candidate even on a
            // failed scan. Only a miss warrants another targeted or full scan.
            scanner.scan(&mut Request {
                interrupt: None,
                report: None,
                context: ptr::null_mut(),
                completion: None,
                target,
            });
            if scanner
                .selection
                .as_ref()
                .is_some_and(|current| current.found())
            {
                return true;
            }
        }
        false
    }

    fn scan(&mut self, request: &mut Request<'_>) -> bool {
        // Each scan can consume most of a probe deadline. Renew even if
        // another scan already ran on this worker pass.
        #[cfg(target_os = "none")]
        self.transport().split().1.host.begin_probe();
        #[cfg(native_wifi_link)]
        radio::renew();
        if let Some(completion) = request.completion.as_mut() {
            completion.received = false;
            completion.firmware_status = 0;
        }
        let version2 = self.get(c"scan_ver", &mut [0; 4]);
        if !version2 && self.transport().firmware_status != (-23i32) as u32 {
            return false;
        }
        let mut events = [0; 16];
        if (!self.events().receiving() && !self.set(2, None, &[0; 4]))
            || !self.get(c"event_msgs", &mut events)
        {
            return false;
        }
        events[69 / 8] |= 1 << (69 % 8); // ESCAN_RESULT
        if !self.iovar(c"event_msgs", &events) || !self.iovar(c"mpc", &[0; 4]) {
            return false;
        }
        if let Some(irq) = &mut request.interrupt
            && !irq.rearm(self)
        {
            return false;
        }

        let scan = &mut self.events().scan;
        scan.reports = 0;
        scan.invalid = 0;
        scan.id = scan.id.wrapping_add(1);
        let mut storage = [MaybeUninit::uninit(); TARGETED_BYTES];
        let Some(command) = request.pack(&mut storage, version2, scan.id) else {
            return false;
        };
        scan.report = request.report;
        scan.context = request.context;
        scan.pending = true;
        // Delivery is synchronous, including events received while waiting
        // for the escan reply. Clear the borrow even if the command fails.
        let result = self.iovar(c"escan", command) && self.wait_scan(request, version2);
        let scan = &mut self.events().scan;
        scan.pending = false;
        scan.report = None;
        scan.context = ptr::null_mut();
        result
    }

    fn wait_scan(&mut self, request: &mut Request<'_>, version2: bool) -> bool {
        #[cfg(target_os = "none")]
        let label = if request.target.active {
            c"active"
        } else {
            c"passive"
        };
        #[cfg(native_wifi_link)]
        let _ = version2;
        #[cfg(target_os = "none")]
        // SAFETY: Static label address, version and token match the format.
        unsafe {
            log_words(
                c"[pectin:wifi] %s escan started (ABI=%u token=%04x)\n",
                &[
                    label.as_ptr() as u64,
                    if version2 { 2 } else { 1 },
                    self.events().scan.id.into(),
                ],
            );
        }
        let end = deadline(TIMEOUT_US);
        let start = self.transport().split().1.now_us();
        let mut tx = 0;
        while self.events().scan.pending
            && self.transport().split().1.now_us().wrapping_sub(start) < TIMEOUT_US
        {
            if let Some(irq) = &request.interrupt
                && !self.transport().mailbox.drain
                && tx != MORE
            {
                // A blocked transmit needs another chance even if firmware
                // does not advertise space in a new frame.
                irq.wait(if tx == RETRY { deadline(1000) } else { end });
            }
            if !self.service() {
                return false;
            }
            tx = self.service_queue();
            if !self.transport().mailbox.drain && self.events().scan.pending && tx != MORE {
                if let Some(irq) = &mut request.interrupt {
                    if !irq.rearm(self) {
                        return false;
                    }
                } else {
                    self.transport().split().1.sleep_ms(2);
                }
            }
        }
        let scan = &self.events().scan;
        if scan.pending {
            #[cfg(target_os = "none")]
            // SAFETY: Two unsigned words for the report and invalid counts.
            unsafe {
                log_words(
                    c"[pectin:wifi] escan timed out (reports=%u invalid=%u)\n",
                    &[scan.reports.into(), scan.invalid.into()],
                );
            }
            return false;
        }
        if let Some(completion) = request.completion.as_mut() {
            completion.received = true;
            completion.firmware_status = scan.status;
        }
        #[cfg(target_os = "none")]
        // SAFETY: A static string and five numeric stack words. The RSSI
        // is promoted to int and the channel to unsigned for the log.
        unsafe {
            log_words(
                c"[pectin:wifi] %s escan complete (status=%u reports=%u invalid=%u strongest_dbm=%d chanspec=%04x)\n",
                &[label.as_ptr() as u64, scan.status.into(), scan.reports.into(), scan.invalid.into(),
                    scan.strongest_rssi as i32 as u64, scan.strongest_chanspec.into()]);
        }
        if request
            .interrupt
            .as_ref()
            .is_some_and(|irq| irq.count() == 0)
        {
            #[cfg(target_os = "none")]
            // SAFETY: The static log message consumes no arguments.
            unsafe {
                log_words(c"[pectin:wifi] no SDIO2 DAT1 interrupt observed\n", &[])
            };
            return false;
        }
        scan.status == 0 && scan.invalid == 0
    }
}

const PASSIVE: EscanTarget = EscanTarget {
    active: false,
    channels: ptr::null(),
    channel_count: 0,
    ssids: ptr::null(),
    ssid_count: 0,
};

#[cfg(native_wifi_link)]
impl Worker {
    /// # Safety
    /// The caller owns the active station for the entire scan, including
    /// its registered interrupt and all synchronous traffic callbacks.
    pub(crate) unsafe fn passive_scan(&self, host: &radio::Interrupt) -> bool {
        Active::new(self).scan(&mut Request {
            interrupt: Some(Interrupt { host }),
            report: None,
            context: ptr::null_mut(),
            completion: None,
            target: &PASSIVE,
        })
    }
}

// SAFETY: Native callers lend a matching registered interrupt when present,
// a station worker, a separate completion slot, and a readable target and its
// arrays through the last callback. Each report context lives until return.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_scan(
    worker: Worker,
    dat1: Dat1View,
    report: Option<Report>,
    context: *mut c_void,
    completion: Option<&mut Completion>,
    target: Option<&EscanTarget>,
) -> bool {
    #[cfg(target_os = "none")]
    // SAFETY: A non-null view borrows the station's stable shared filter.
    let interrupt = unsafe { dat1.filter.cast::<Filter>().as_ref() }.map(|filter| Interrupt {
        filter,
        registration: dat1.registration.cast(),
    });
    #[cfg(native_wifi_link)]
    let interrupt = {
        // Hosted C++ joins poll. The fixture enters interrupt-driven scans
        // directly through Worker::passive_scan.
        assert!(dat1.filter.is_null() && dat1.registration.is_null());
        None
    };
    Active::new(&worker).scan(&mut Request {
        interrupt,
        report,
        context,
        completion,
        target: target.unwrap_or(&PASSIVE),
    })
}
