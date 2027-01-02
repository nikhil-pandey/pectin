//! Boot-lifetime object and simple lock from drivers/serial/pl011.cpp at f5c9d2c5.
use super::Object;
use crate::line::Line;
use crate::port::{self, Port};
use crate::pump::Registers;
use crate::queue::{Flow, Queue};
use core::mem::offset_of;
use core::sync::atomic::{AtomicU32, Ordering};
use pectin_driver_serial_stream::state;
use pectin_kernel_iokit::Mapping;

// SAFETY: These signatures match kernel/runtime/darwin_abi.hpp for 26B131.
// The port address is the stable XNU event for both its IRQ and clients.
unsafe extern "C" {
    fn kpi_IOSimpleLockLock(lock: Object);
    fn kpi_IOSimpleLockUnlock(lock: Object);
    fn kpi_ml_set_interrupts_enabled(enable: bool) -> bool;
    fn kpi_clock_get_uptime(result: *mut u64);
    fn kpi_nanoseconds_to_absolutetime(nanoseconds: u64, result: *mut u64);
    fn kpi_assert_wait_deadline(event: Object, interruptible: u32, deadline: u64) -> i32;
    fn kpi_thread_block(continuation: Option<unsafe extern "C" fn(Object, i32)>) -> i32;
    fn kpi_thread_wakeup_prim(event: Object, one_thread: bool, result: i32) -> i32;
}

pub(super) const BASE_BYTES: usize = 256;

#[repr(C)]
pub(super) struct Device {
    base: [u64; BASE_BYTES / 8],
    pub io: Uart,
    pub lock: Object,
    line: Line,
    tx: Queue,
    rx: Queue,
    pub vector: u32,
    flags: u32,
    pub flow: Flow,
}

// Clang's freestanding ARM64 layout at f5c9d2c5. XNU owns the prefix.
const _: () = {
    assert!(size_of::<Device>() == 16720 && align_of::<Device>() == 8);
    assert!(offset_of!(Device, base) == 0 && offset_of!(Device, io) == 256);
    assert!(offset_of!(Device, lock) == 272 && offset_of!(Device, line) == 280);
    assert!(offset_of!(Device, tx) == 300 && offset_of!(Device, rx) == 8500);
    assert!(offset_of!(Device, vector) == 16700 && offset_of!(Device, flags) == 16704);
    assert!(offset_of!(Device, flow) == 16708);
    assert!(align_of::<AtomicU32>() == align_of::<u32>());
};

#[repr(transparent)]
pub(super) struct Uart(pub Mapping);

impl Registers for Uart {
    fn read(&self, offset: u32) -> u32 {
        // SAFETY: Only the PL011 pump, port and IRQ use this private type.
        // All reads are aligned data, flag or interrupt words in 0..0x100.
        unsafe { self.0.read32(offset as usize) }
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: All writes target aligned PL011 words in the permanent
        // device window. An IRQ may also clear interrupts during first reset.
        unsafe { self.0.write_shared_device32(offset as usize, value) }
    }
}

/// # Safety
/// Call once between routing and attach. The unpublished, zeroed device
/// has an installed mapping and its IRQ cannot observe an active port yet.
pub(super) unsafe fn initial_stop(device: *mut Device) {
    // SAFETY: No clients exist. The IRQ only reads the aligned flag word
    // atomically while inactive, so startup has sole use of queues and flow.
    unsafe {
        let flags = AtomicU32::from_ptr(&raw mut (*device).flags);
        flags.store(
            flags.load(Ordering::Relaxed) & state::ACQUIRED,
            Ordering::Relaxed,
        );
        port::reset(
            &(*device).io,
            &mut (*device).tx,
            &mut (*device).rx,
            &mut (*device).flow,
        );
        kpi_thread_wakeup_prim(device.cast(), false, 0);
    }
}

pub(super) struct Guard {
    device: *mut Device,
    previous: Option<bool>,
}

impl Guard {
    /// # Safety
    /// The virtual method receiver must be a live, initialized RP1 port.
    pub(super) unsafe fn client(object: Object) -> Self {
        let mut guard = Self {
            device: object.cast(),
            previous: None,
        };
        guard.take();
        guard
    }

    fn take(&mut self) {
        // SAFETY: The device's lock lives for the boot. Save the previous
        // interrupt state on each acquisition, including after a wait.
        unsafe {
            self.previous = Some(kpi_ml_set_interrupts_enabled(false));
            kpi_IOSimpleLockLock((*self.device).lock);
        }
    }

    fn unlock(&mut self) {
        // SAFETY: This guard holds the simple lock. IRQ entry did not
        // change the interrupt mask and has no saved state to restore.
        unsafe {
            kpi_IOSimpleLockUnlock((*self.device).lock);
            if let Some(previous) = self.previous.take() {
                kpi_ml_set_interrupts_enabled(previous);
            }
        }
    }

    pub(super) fn port(&mut self) -> (Port<'_>, &Uart) {
        // SAFETY: The lock serializes these disjoint fields. An IRQ only
        // enters here after observing ACTIVE. No reference covers XNU's
        // object prefix or survives a mutable guard operation or unlock.
        unsafe {
            let device = self.device;
            let port = Port {
                line: &mut (*device).line,
                tx: &mut (*device).tx,
                rx: &mut (*device).rx,
                flags: &mut (*device).flags,
                flow: &mut (*device).flow,
            };
            (port, &(*device).io)
        }
    }

    pub(super) fn wake(&mut self) {
        // SAFETY: Wake all waiters on this permanent device under its lock.
        unsafe { kpi_thread_wakeup_prim(self.device.cast(), false, 0) };
    }

    pub(super) fn wait(&mut self, drain_ns: u64) -> bool {
        let mut deadline = 0;
        // SAFETY: XNU writes the time values synchronously. Enroll while
        // locked so the last receive IRQ cannot race past this waiter.
        // Only a client waiting for the shifter to drain uses a deadline.
        unsafe {
            if drain_ns != 0 {
                let mut delta = 0;
                kpi_clock_get_uptime(&mut deadline);
                kpi_nanoseconds_to_absolutetime(drain_ns, &mut delta);
                deadline = deadline.wrapping_add(delta);
            }
            let mut result = kpi_assert_wait_deadline(self.device.cast(), 2, deadline);
            self.unlock();
            if result == -1 {
                result = kpi_thread_block(None);
            }
            self.take();
            result != 2
        }
    }
}

impl Drop for Guard {
    fn drop(&mut self) {
        self.unlock();
    }
}

pub(super) unsafe extern "C" fn interrupt(_: Object, context: Object, _: Object, _: i32) {
    let device = context.cast::<Device>();
    // SAFETY: Routing installs a permanent initialized lock, mapping and
    // vector. While initial_stop can be concurrent, ACTIVE stays clear.
    // After attach, all flag and queue updates hold this same lock.
    unsafe {
        kpi_IOSimpleLockLock((*device).lock);
        let mut guard = Guard {
            device,
            previous: None,
        };
        let pending = (*device).io.read(0x40);
        (*device).io.write(0x44, pending);
        let flags = AtomicU32::from_ptr(&raw mut (*device).flags).load(Ordering::Relaxed);
        if flags & state::ACTIVE != 0 {
            let (mut port, io) = guard.port();
            port.pump(io, pending & 32 != 0);
        }
        pectin_driver_gpio::interrupts::acknowledge((*device).vector);
        guard.wake();
    }
}
