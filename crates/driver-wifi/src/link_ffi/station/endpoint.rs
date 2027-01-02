//! StationEndpoint in drivers/wifi/wifi_native_registry.hpp at f7858d46, after removing the worker pointer.
//! The registry can change one field while the radio owns another. Borrow
//! only the fields protected by the current lock or worker operation.
use super::{Active, Worker, settings};
use crate::apple::{FIRMWARE_CHANNELS, FirmwareChannel, Inventory};
use crate::boot_ffi::{kpi_IOLockLock, kpi_IOLockUnlock};
use crate::notifications::Notice;
use crate::wcl_ffi::{self, Target};
use core::cell::UnsafeCell;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::sync::atomic::{AtomicU8, AtomicU64, Ordering};
use pectin_kernel_iokit::log_words;

#[cfg(not(feature = "debug-station"))]
mod scan;
#[cfg(not(feature = "debug-station"))]
mod session;
#[cfg(not(feature = "debug-station"))]
pub(super) use session::Session;
#[cfg(not(feature = "debug-station"))]
mod telemetry;
#[cfg(not(feature = "debug-station"))]
pub(in crate::link_ffi) use scan::Delivery;

type Object = *mut c_void;

// The firmware settings occupy the beginning of the endpoint. The
// intervening association, rate, join and queue storage belongs to the
// native worker and is never read through these opaque byte ranges.
#[repr(C)]
struct Fields {
    lock: Object,
    address: [AtomicU8; 6],
    radio_address: [u8; 6],
    pending_address: [u8; 6],
    mac_pending: bool,
    accepting: bool,
    radio_up: bool,
    power_pending: bool,
    power_target: bool,
    announce_pending: bool,
    country_pending: bool,
    pending_country: [u8; 3],
    scan_pending: bool,
    scan_running: bool,
    join_pending: bool,
    leave_pending: bool,
    join_abort_pending: bool,
    link_up_done: bool,
    associated: bool,
    connected: bool,
    connect_complete_sent: bool,
    channels: Inventory,
    association: [MaybeUninit<u8>; 3608 - 1120],
    cached_rssi: i16,
    cached_noise: i16,
    cached_rate_mbps: u32,
    cached_nrate: u32,
    tx_packets: u64,
    rx_packets: AtomicU64,
    scan_request: [u8; crate::apple::SCAN_BYTES],
    scan_event: [MaybeUninit<u8>; crate::apple::BEACON_HEADER + crate::apple::BEACON_IE_MAX],
    join: [MaybeUninit<u8>; 13752 - 11212],
    wcl: Target,
    pool: Object,
    rx: Object,
    queues: [MaybeUninit<u8>; 17944 - 13792],
}

#[repr(transparent)]
struct Endpoint(UnsafeCell<Fields>);

const _: () = {
    assert!(size_of::<AtomicU8>() == 1 && align_of::<AtomicU8>() == 1);
    assert!(size_of::<Endpoint>() == 17944 && align_of::<Endpoint>() == 8);
    assert!(offset_of!(Fields, lock) == 0 && offset_of!(Fields, address) == 8);
    assert!(offset_of!(Fields, radio_address) == 14 && offset_of!(Fields, pending_address) == 20);
    assert!(offset_of!(Fields, mac_pending) == 26 && offset_of!(Fields, radio_up) == 28);
    assert!(offset_of!(Fields, power_pending) == 29 && offset_of!(Fields, power_target) == 30);
    assert!(
        offset_of!(Fields, announce_pending) == 31 && offset_of!(Fields, country_pending) == 32
    );
    assert!(offset_of!(Fields, pending_country) == 33 && offset_of!(Fields, join_pending) == 38);
    assert!(offset_of!(Fields, associated) == 42 && offset_of!(Fields, connected) == 43);
    assert!(offset_of!(Fields, channels) == 48 && offset_of!(Fields, association) == 1120);
    assert!(offset_of!(Fields, accepting) == 27 && offset_of!(Fields, scan_pending) == 36);
    assert!(offset_of!(Fields, scan_running) == 37 && offset_of!(Fields, cached_noise) == 3610);
    assert!(
        offset_of!(Fields, cached_rssi) == 3608 && offset_of!(Fields, cached_rate_mbps) == 3612
    );
    assert!(offset_of!(Fields, cached_nrate) == 3616);
    assert!(offset_of!(Fields, tx_packets) == 3624 && offset_of!(Fields, rx_packets) == 3632);
    assert!(offset_of!(Fields, scan_request) == 3640 && offset_of!(Fields, scan_event) == 9096);
    assert!(offset_of!(Fields, join) == 11212);
    assert!(offset_of!(Fields, wcl) == 13752 && offset_of!(Fields, pool) == 13776);
    assert!(offset_of!(Fields, rx) == 13784 && offset_of!(Fields, queues) == 13792);
};

impl Endpoint {
    /// No firmware operation or WCL notification may run while locked.
    fn locked<T>(&self, action: impl FnOnce(*mut Fields) -> T) -> T {
        let fields = self.0.get();
        // SAFETY: The station installs the lock before starting its radio
        // and destroys it only after the worker and registry detach.
        unsafe {
            let lock = (*fields).lock;
            kpi_IOLockLock(lock);
            let result = action(fields);
            kpi_IOLockUnlock(lock);
            result
        }
    }

    fn target(&self) -> &Target {
        // SAFETY: WCL installs this target before accepting requests.
        // It remains stable during synchronous work-loop deliveries.
        unsafe { &(*self.0.get()).wcl }
    }

    // Registry getters can run during a restart and need no other
    // state from the worker. Keep their existing byte-wise snapshots
    // without taking a sleeping lock or racing ordinary Rust accesses.
    fn address(&self) -> &[AtomicU8; 6] {
        // SAFETY: The station owns this fixed array until registry teardown.
        // During registration the initial publication has already finished.
        unsafe { &(*self.0.get()).address }
    }

    fn publish_channels(&self, channels: &Inventory, initial: bool) {
        self.locked(|fields| {
            // SAFETY: Radio address and channel inventory publication are
            // serialized with the registry's per-interface getters.
            unsafe {
                if initial {
                    for (dst, src) in (*fields).radio_address.iter_mut().zip(self.address()) {
                        *dst = src.load(Ordering::Relaxed);
                    }
                }
                let current = &mut (*fields).channels;
                current.count = channels.count;
                current.country = channels.country;
                // Each entry is three initialized u16 words with no padding.
                // Keep this bounded copy out of the x18-using memcpy helper.
                const BYTES: usize = size_of::<[FirmwareChannel; FIRMWARE_CHANNELS]>();
                crate::station::write_field(
                    core::slice::from_raw_parts_mut(current.entries.as_mut_ptr().cast(), BYTES),
                    core::slice::from_raw_parts(channels.entries.as_ptr().cast(), BYTES),
                );
            }
        });
    }
}

fn inventory(worker: &Worker, endpoint: &Endpoint, initial: bool) {
    let mut channels = Inventory {
        count: 0,
        country: [0; 4],
        entries: [FirmwareChannel {
            chanspec: 0,
            flags: 0,
            widths: 0,
        }; FIRMWARE_CHANNELS],
    };
    settings::channels(&mut Active::new(worker), &mut channels);
    // First initialization always publishes, including an empty inventory.
    if initial || channels.count != 0 {
        endpoint.publish_channels(&channels, initial);
        if !initial {
            // SAFETY: The country request follows WCL registration. No
            // endpoint lock or borrow of the inventory survives publication.
            unsafe { wcl_ffi::notify(endpoint.target(), Notice::CountryChanged, None, 0) }
        }
    }
}

// SAFETY: The two native getters provide distinct writable six-byte
// output slots and hold the registered endpoint alive for the copy.
#[cfg(not(feature = "debug-station"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_board_address(
    endpoint: &Endpoint,
    out: &mut [MaybeUninit<u8>; 6],
) {
    for (dst, src) in out.iter_mut().zip(endpoint.address()) {
        dst.write(src.load(Ordering::Relaxed));
    }
}

// Native startup and restart from wifi_native_boot.cpp at ad5e0632.
// SAFETY: The station owns a fresh controller, the verified mapping and
// all worker records through teardown. The worker pins the session until
// radio shutdown, including all receive, roam and Skywalk operations.
#[cfg(not(feature = "debug-station"))]
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_start_firmware(
    worker: Worker,
    image: &pectin_kernel_iokit::Mapping,
    descriptor: &crate::firmware::Descriptor,
    session: *mut Session,
) -> bool {
    // SAFETY: The station constructed the complete session before this call.
    // Keep the original pinned pointers for use after registration.
    let endpoint = unsafe { &(*session).endpoint };
    let mut active = Active::new(&worker);
    if !crate::backplane_ffi::identify(active.transport().split().1, true) {
        return false;
    }
    active.transport().split().1.host.begin_probe();
    let Some(mac) = active.board_address(descriptor) else {
        return false;
    };
    // Publish immediately after reading the board MAC, before CR4 halt,
    // just as the original upload's output slot did on a later failure.
    for (dst, value) in endpoint.address().iter().zip(mac) {
        dst.store(value, Ordering::Relaxed);
    }
    // SAFETY: The station holds the live mapping and verified bundle.
    if !unsafe { active.start_radio(image, descriptor, &mac) } || !active.configure() {
        return false;
    }
    let events = active.events();
    events.context = session.cast();
    // SAFETY: Only successful configuration enables synchronous dispatch.
    // The native owner initialized the service before starting the radio.
    events.service = unsafe { &raw const (*session).service };
    inventory(&worker, endpoint, true);
    true
}

// SAFETY: Called only by the station worker on its current radio. The
// caller sends the availability event before checking for a MAC request.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_service_power(worker: Worker, endpoint: &Endpoint) -> bool {
    let (pending, target, announce) = endpoint.locked(|fields| {
        // SAFETY: The registry updates these flags under this same lock.
        unsafe {
            let pending = (*fields).power_pending;
            let target = !pending || (*fields).power_target;
            if pending {
                (*fields).power_pending = false;
            }
            let used = (*fields).associated || (*fields).connected || (*fields).join_pending;
            let announce = (*fields).announce_pending && !used;
            (*fields).announce_pending = false;
            (pending, target, announce)
        }
    });
    if pending {
        let ok = settings::set_power(&mut Active::new(&worker), target);
        // SAFETY: Two promoted booleans.
        unsafe {
            log_words(
                c"[pectin:wifi] native radio power=%u ok=%u\n",
                &[target.into(), ok.into()],
            )
        }
        if !ok {
            return false;
        }
    }
    announce && target
}

// SAFETY: The native radio owns the worker and a registered endpoint.
// Country codes are two uppercase bytes followed by a zero terminator.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_service_country(worker: Worker, endpoint: &Endpoint) {
    let country = endpoint.locked(|fields| {
        // SAFETY: Both the setter and the restart path use the endpoint
        // lock to write the pending country before setting the flag.
        unsafe {
            if !(*fields).country_pending || !(*fields).radio_up {
                return None;
            }
            (*fields).country_pending = false;
            Some((*fields).pending_country)
        }
    });
    let Some(country) = country else { return };
    let ok = settings::set_country(&mut Active::new(&worker), country);
    // SAFETY: The terminated local country and promoted result are live.
    unsafe {
        log_words(
            c"[pectin:wifi] country %s ok=%u\n",
            &[country.as_ptr() as u64, ok.into()],
        )
    }
    if ok {
        inventory(&worker, endpoint, false);
    }
}

// SAFETY: The native station keeps the controller and endpoint live until
// the address command and any synchronous event dispatch have completed.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_service_address(worker: Worker, endpoint: &Endpoint) {
    let pending = endpoint.locked(|fields| {
        // SAFETY: The pending address and active radio address are
        // protected by the endpoint lock. Copy before issuing the command.
        unsafe {
            if !(*fields).mac_pending {
                return None;
            }
            let mac = (*fields).pending_address;
            (*fields).mac_pending = false;
            (mac != (*fields).radio_address).then_some(mac)
        }
    });
    if let Some(mac) = pending
        && settings::set_address(&mut Active::new(&worker), &mac)
    {
        endpoint.locked(|fields| {
            // SAFETY: Accept only the address successfully sent to firmware.
            unsafe {
                (*fields).radio_address = mac;
            }
        });
    }
}
