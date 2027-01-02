//! The BSD callbacks retain only the shared queue and request records.
//! The worker drops the simple lock before any mbuf, ifnet or SDIO call.
use super::{CONNECTED, Runtime, Shared, Station, abi::*, ioctl, worker};
use crate::dat1_ffi::{
    kpi_IOSimpleLockLock, kpi_IOSimpleLockUnlock, kpi_ml_set_interrupts_enabled,
};
use crate::link::Tx;
use crate::sdio_ffi::kpi_IOSleep;
use crate::station::dhcp_frame;
use core::mem::MaybeUninit;
use core::ptr::{null, null_mut};
use core::sync::atomic::Ordering;
use pectin_kernel_iokit::log_words;

pub(super) struct Queue {
    packets: [Object; 32],
    head: usize,
    queued: usize,
    state: u32,
    pub admin_up: bool,
}

impl Shared {
    pub(super) fn queue<T>(&self, action: impl FnOnce(&mut Queue) -> T) -> T {
        // SAFETY: Both callbacks and the worker disable local interrupts
        // before taking this live simple lock. The borrow ends before unlock.
        unsafe {
            let previous = kpi_ml_set_interrupts_enabled(false);
            kpi_IOSimpleLockLock(self.lock);
            let result = action(&mut *self.queue.get());
            kpi_IOSimpleLockUnlock(self.lock);
            kpi_ml_set_interrupts_enabled(previous);
            result
        }
    }

    pub(super) fn state(&self) -> u32 {
        self.queue(|queue| queue.state)
    }

    pub(super) fn publish(&self, status: u32) {
        let previous = self.queue(|queue| core::mem::replace(&mut queue.state, status));
        if previous == status {
            return;
        }
        let up = status == CONNECTED;
        if up != (previous == CONNECTED) {
            // XNU kern_event_msg and net_event_data, followed by "wdbg".
            let mut event = [
                48u32,
                1,
                1,
                2,
                0,
                if up { 13 } else { 12 },
                2,
                0,
                u32::from_le_bytes(*b"wdbg"),
                0,
                0,
                0,
            ];
            // SAFETY: The attached ifnet retains no pointer to the local
            // 48-byte record. Only IFF_RUNNING changes in this transition.
            unsafe {
                kpi_ifnet_set_flags(self.interface, if up { 0x40 } else { 0 }, 0x40);
                let error = kpi_ifnet_event(self.interface, event.as_mut_ptr().cast());
                if error != 0 {
                    log_words(
                        c"[pectin:wifi] BSD link event failed (err=%d)\n",
                        &[error as u64],
                    );
                }
            }
        }
        // SAFETY: Single unsigned status word.
        unsafe {
            log_words(
                c"[pectin:wifi] wifi-debug station state=%u\n",
                &[status.into()],
            )
        }
    }
}

unsafe extern "C" fn output(interface: Object, packet: Object) -> i32 {
    // SAFETY: The interface owns the registered shared record.
    let shared = unsafe { &*kpi_ifnet_softc(interface).cast::<Shared>() };
    let error = shared.queue(|queue| {
        if !queue.admin_up || queue.state != CONNECTED {
            50
        } else if queue.queued == 32 {
            55
        } else {
            queue.packets[(queue.head.wrapping_add(queue.queued)) % 32] = packet;
            queue.queued += 1;
            0
        }
    });
    if error != 0 {
        // SAFETY: A rejected packet never entered the worker queue.
        unsafe { kpi_mbuf_freem(packet) }
    }
    error
}

impl Runtime<'_> {
    pub(super) fn send(&mut self, frame: &[u8]) -> Tx {
        let phase = self.phase();
        // SAFETY: Only the worker accesses this transport, and no event
        // callback can borrow it during a packet write.
        unsafe { (*self.worker.transport).send(phase, frame, 0) }
    }

    pub(super) fn drain(&mut self, ready: bool) {
        for _ in 0..32 {
            let Some(packet) = self
                .shared
                .queue(|queue| (queue.queued != 0).then(|| queue.packets[queue.head % 32]))
            else {
                return;
            };
            // SAFETY: Only this worker removes queue entries. The head
            // mbuf remains owned until the free following a completed send.
            let bytes = unsafe { kpi_mbuf_pkthdr_len(packet) };
            let mut frame = [MaybeUninit::<u8>::uninit(); 1514];
            let mut result = Tx::Failed;
            let mut dhcp = false;
            if ready
                && bytes >= 14
                && let Some(data) = frame.get_mut(..bytes)
            {
                // SAFETY: Copy exactly the checked packet length into the
                // stack prefix. A successful copy initializes that full prefix.
                unsafe {
                    if kpi_mbuf_copydata(packet, 0, bytes, data.as_mut_ptr().cast()) == 0 {
                        let data = data.assume_init_ref();
                        result = self.send(data);
                        dhcp = matches!(result, Tx::Sent) && dhcp_frame(data);
                    }
                }
            }
            if matches!(result, Tx::Blocked) {
                return;
            }
            self.shared.queue(|queue| {
                queue.packets[queue.head % 32] = null_mut();
                queue.head = (queue.head + 1) % 32;
                queue.queued -= 1;
            });
            let sent = matches!(result, Tx::Sent);
            // SAFETY: This worker removed the sole mbuf reference and owns
            // a live interface. The statistics contain one send or one error.
            unsafe {
                kpi_mbuf_freem(packet);
                kpi_ifnet_stat_increment_out(
                    self.shared.interface,
                    sent.into(),
                    if sent { bytes as u64 } else { 0 },
                    (!sent).into(),
                );
            }
            if dhcp {
                let inbox = self.inbox();
                inbox.dhcp_tx = inbox.dhcp_tx.wrapping_add(1);
                if inbox.dhcp_tx <= 8 {
                    // SAFETY: A promoted unsigned counter and byte count.
                    unsafe {
                        log_words(
                            c"[pectin:wifi] DHCP TX #%u (bytes=%zu)\n",
                            &[inbox.dhcp_tx.into(), bytes as u64],
                        )
                    }
                }
            }
        }
    }
}

/// # Safety
/// Startup pins the station and all callback slots. A failed attach
/// does not return until the newly created worker acknowledges cancellation.
pub(super) unsafe fn attach(station: *mut Station) -> bool {
    const ID: &core::ffi::CStr = c"cyw43455-wifi-debug";
    static BROADCAST: [u8; 6] = [255; 6];
    // SAFETY: Only startup writes interface before IOCreateThread. All
    // addresses retained by XNU are static functions or pinned records.
    unsafe {
        let shared = &raw mut (*station).shared;
        let init = Init {
            unique: ID.as_ptr(),
            unique_len: ID.count_bytes() as u32,
            name: c"wdbg".as_ptr(),
            unit: 0,
            family: 2,
            kind: 6,
            output,
            demux: kpi_ether_demux,
            add: kpi_ether_add_proto,
            delete: kpi_ether_del_proto,
            check_multi: kpi_ether_check_multi,
            framer: kpi_ether_frameout,
            softc: shared.cast(),
            ioctl: ioctl::ioctl,
            unused: [null(); 3],
            broadcast: BROADCAST.as_ptr(),
            broadcast_len: 6,
        };
        if kpi_ifnet_allocate(&init, &raw mut (*shared).interface) != 0 {
            return false;
        }
        let shared = &*shared;
        let interface = shared.interface;
        kpi_ifnet_set_mtu(interface, 1500);
        kpi_ifnet_set_addrlen(interface, 6);
        kpi_ifnet_set_hdrlen(interface, 14);
        kpi_ifnet_set_flags(interface, 0x8802, 0xffff);
        let mut address = Address {
            length: size_of::<Address>() as u8,
            family: 18,
            index: 0,
            kind: 6,
            name_len: 0,
            addr_len: 6,
            selector_len: 0,
            data: [0; 12],
        };
        let inbox = &mut *(*station).inbox.get();
        inbox.interface = interface;
        crate::station::write_field(&mut address.data, &inbox.mac);
        if kpi_IOCreateThread(worker, station.cast()).is_null() {
            return false;
        }
        if kpi_ifnet_attach(interface, &address) != 0 {
            shared.gate.store(2, Ordering::Release);
            while shared.gate.load(Ordering::Acquire) != 3 {
                kpi_IOSleep(1);
            }
            return false;
        }
        kpi_bpfattach(interface, 1, 14);
        shared.gate.store(1, Ordering::Release);
        true
    }
}
