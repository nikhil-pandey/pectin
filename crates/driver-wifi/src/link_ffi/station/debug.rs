//! Diagnostic BSD station from drivers/wifi/cyw43455_debug.cpp at a5fffc73.
//! The ifnet callbacks share only the two locked queues. One worker owns
//! SDIO and station state. Synchronous radio events borrow the inbox only.
use super::{Active, Events, Worker};
use crate::backplane::Card;
use crate::boot_ffi::{kpi_IOFreeData, kpi_IOMallocData};
use crate::dat1_ffi::{kpi_IOSimpleLockAlloc, kpi_IOSimpleLockFree};
use crate::firmware::Descriptor;
use crate::link_ffi::Transport;
use crate::sdio_ffi::{Radio, kpi_IOSleep};
use crate::station::StationBss;
use abi::*;
use core::cell::UnsafeCell;
use core::mem::MaybeUninit;
use core::sync::atomic::{AtomicU32, Ordering};
use pectin_kernel_iokit::{Mapping, Operations};
use receive::Inbox;

mod abi;
mod ioctl;
mod layout;
mod network;
mod receive;
mod requests;

use layout::{ASSOCIATED, CONNECTED, FAILED, IDLE, JOINING, ROAMING, TRANSPORT_FAILED};
const JOIN_US: u64 = 20_000_000;
const OWNER_US: u64 = 10_000_000;

// The C runtime uses the same early-boot monotonic microsecond clock.
fn now() -> u64 {
    let mut time = 0;
    let mut ns = 0;
    // SAFETY: Both XNU functions initialize their respective local word.
    unsafe {
        crate::sdio_ffi::kpi_clock_get_uptime(&mut time);
        crate::sdio_ffi::kpi_absolutetime_to_nanoseconds(time, &mut ns);
    }
    ns / 1000
}

/// # Safety
/// The context must belong to this debug worker. Its inbox is exclusively
/// lent to one synchronous event handler until that handler returns.
pub(super) unsafe fn inbox(context: &mut Object) -> &mut Inbox {
    // SAFETY: The context points to the pinned inbox cell owned by this worker.
    unsafe { &mut *(*context.cast::<UnsafeCell<Inbox>>()).get() }
}

struct Shared {
    interface: Object,
    gate: AtomicU32,
    lock: Object,
    queue: UnsafeCell<network::Queue>,
    request_lock: Object,
    pending: UnsafeCell<ioctl::Pending>,
}

struct Connection {
    bss: StationBss,
    owner_until: u64,
    join_until: u64,
    rssi: i16,
    next_rssi: u64,
    rsn: [MaybeUninit<u8>; 257],
    rsn_bytes: u32,
    extension: [MaybeUninit<u8>; 17],
    extension_bytes: u32,
}

struct Station {
    shared: Shared,
    host: Radio,
    controller: Mapping,
    card: Card,
    transport: Transport,
    events: Events,
    inbox: UnsafeCell<Inbox>,
    connection: Connection,
}

struct Runtime<'a> {
    shared: &'a Shared,
    host: *mut Radio,
    worker: Worker,
    inbox: &'a UnsafeCell<Inbox>,
    connection: &'a mut Connection,
}

impl Runtime<'_> {
    fn inbox(&mut self) -> &mut Inbox {
        // SAFETY: All input, roam and authentication events are synchronous
        // on this worker. The mutable borrow prevents dispatch until it ends.
        unsafe { &mut *self.inbox.get() }
    }
    fn service(&mut self) -> bool {
        // SAFETY: This worker owns the live link and its pinned inbox.
        unsafe { self.worker.service() }
    }
    fn phase(&self) -> u8 {
        // SAFETY: Only this worker updates events. No borrow escapes.
        unsafe { (*self.worker.events).phase }
    }
    fn run(&mut self) {
        loop {
            // SAFETY: The worker renews its exclusive controller deadline
            // only at the beginning of a bounded pass.
            unsafe { (*self.host).begin_probe() };
            let up = self.shared.queue(|queue| queue.admin_up);
            self.service_request(up);
            if self.inbox().owner != 0 && (!up || now() >= self.connection.owner_until) {
                if up {
                    // SAFETY: Literal diagnostic with no conversions.
                    unsafe {
                        pectin_kernel_iokit::log_words(
                            c"[pectin:wifi] wifi-debug authentication owner expired\n",
                            &[],
                        )
                    };
                }
                self.disconnect();
            }
            if !self.service() {
                self.shared.publish(TRANSPORT_FAILED);
                self.shared.fail();
                self.drain(false);
                return;
            }
            if core::mem::take(&mut self.inbox().peer_check) {
                super::metrics::log_current_peer(&self.worker);
            }
            if self.phase() == 4 {
                self.shared.publish(ROAMING);
                self.drain(false);
                let connection = &mut self.connection;
                connection.rsn_bytes = 0;
                connection.extension_bytes = 0;
                connection.rssi = 0;
                connection.next_rssi = 0;
                // SAFETY: Only worker-owned connection fields are lent.
                // Event handlers access the separate inbox.
                if unsafe {
                    super::association::confirm_roam(
                        &self.worker,
                        &raw mut connection.bss,
                        &raw mut connection.rsn,
                        &raw mut connection.rsn_bytes,
                    )
                } {
                    connection.join_until = now().wrapping_add(JOIN_US);
                    self.shared.publish(ASSOCIATED);
                } else {
                    self.disconnect();
                    self.shared.publish(FAILED);
                }
            }
            let phase = self.phase();
            if phase == 5 || (matches!(phase, 1 | 2) && now() >= self.connection.join_until) {
                self.disconnect();
                self.shared.publish(FAILED);
            } else if phase == 2 && self.shared.state() != ASSOCIATED {
                super::metrics::log_current_peer(&self.worker);
                let connection = &mut self.connection;
                // SAFETY: The initialized controller and three output slots
                // are disjoint, including during synchronous radio events.
                connection.rsn_bytes = unsafe {
                    super::association::association_rsn(
                        &self.worker,
                        &raw mut connection.rsn,
                        &raw mut connection.extension,
                        &raw mut connection.extension_bytes,
                    )
                };
                if connection.rsn_bytes == 0 {
                    // SAFETY: Literal diagnostic with no conversions.
                    unsafe {
                        pectin_kernel_iokit::log_words(c"[pectin:wifi] firmware did not provide the association request RSNE\n",&[])
                    };
                }
                if self.phase() == 2 {
                    self.shared.publish(ASSOCIATED);
                }
            }
            self.drain(up && phase == 3);
            // SAFETY: The worker may sleep and holds neither queue lock.
            unsafe { kpi_IOSleep(if phase == 0 { 12 } else { 2 }) }
        }
    }
}

unsafe extern "C" fn worker(context: Object) {
    let station = context.cast::<Station>();
    // SAFETY: IOCreateThread receives a pinned station. On attach failure
    // startup waits for gate 3 before releasing the allocation. Gate 1
    // permanently transfers the radio, inbox and connection to this worker.
    unsafe {
        let shared = &(*station).shared;
        while shared.gate.load(Ordering::Acquire) == 0 {
            kpi_IOSleep(1);
        }
        if shared.gate.load(Ordering::Acquire) != 1 {
            shared.gate.store(3, Ordering::Release);
        } else {
            Runtime {
                shared,
                host: &raw mut (*station).host,
                worker: Worker {
                    transport: &raw mut (*station).transport,
                    events: &raw mut (*station).events,
                },
                inbox: &(*station).inbox,
                connection: &mut (*station).connection,
            }
            .run();
        }
        kpi_IOExitThread();
    }
}

/// # Safety
/// Only the serialized startup probe may claim the radio. The image and
/// descriptor must be the validated handoff and DMA operations permanent.
pub(in crate::link_ffi) unsafe fn start(
    d0: bool,
    image: &Mapping,
    descriptor: &Descriptor,
    operations: &'static Operations,
) -> bool {
    // SAFETY: The kernel allocation is aligned for these primitive fields.
    // Zero is the initial value of all pointer, count, lock, request and
    // gate slots. The bus records remain at these addresses through cleanup.
    unsafe {
        let allocation = kpi_IOMallocData(size_of::<Station>());
        if allocation.is_null() {
            return false;
        }
        let station = allocation.cast::<Station>();
        station.write_bytes(0, 1);
        let host = &raw mut (*station).host;
        let card = &raw mut (*station).card;
        (*card).window = u32::MAX;
        (*station).transport = Transport::new(host, card);
        (*station).events = Events::new();
        (*station).connection.bss.rssi = -128;
        let shared = &mut (*station).shared;
        shared.request_lock = kpi_IOLockAlloc();
        shared.lock = kpi_IOSimpleLockAlloc();
        if !shared.request_lock.is_null()
            && !shared.lock.is_null()
            && (*host).setup(&raw mut (*station).controller, operations, d0)
            && crate::backplane_ffi::identify((*station).transport.split().1, true)
        {
            (*host).begin_probe();
            let link = Worker {
                transport: &raw mut (*station).transport,
                events: &raw mut (*station).events,
            };
            let mut active = Active::new(&link);
            if let Some(mac) = active.board_address(descriptor)
                && active.start_radio(image, descriptor, &mac)
                && active.configure()
            {
                let inbox = (*station).inbox.get();
                (*inbox).mac = mac;
                (*station).events.context = (&raw mut (*station).inbox).cast();
                if network::attach(station) {
                    pectin_kernel_iokit::log_words(
                        c"[pectin:wifi] wifi-debug ready (BSD interface wdbg0)\n",
                        &[],
                    );
                    return true;
                }
            }
        }
        let shared = &(*station).shared;
        if !shared.interface.is_null() {
            kpi_ifnet_release(shared.interface);
        }
        if !shared.lock.is_null() {
            kpi_IOSimpleLockFree(shared.lock);
        }
        if !shared.request_lock.is_null() {
            kpi_IOLockFree(shared.request_lock);
        }
        (*station).transport.release_buffers();
        (*host).shutdown();
        kpi_IOFreeData(allocation, size_of::<Station>());
        false
    }
}
