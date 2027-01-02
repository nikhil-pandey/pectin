//! Native lock, GEM register and timer operations for the BCM54213PE.

use crate::gem::{self, Mode, Probe, Setup, State};
use core::ffi::c_void;
use core::mem::offset_of;

type Context = *mut c_void;

#[repr(C)]
struct Mdio {
    context: Context,
    lock: unsafe extern "C" fn(Context),
    unlock: unsafe extern "C" fn(Context),
    read: unsafe extern "C" fn(Context, u32) -> u32,
    write: unsafe extern "C" fn(Context, u32, u32),
    delay: unsafe extern "C" fn(Context, u32),
}

const _: () = {
    assert!(size_of::<Mdio>() == 48 && align_of::<Mdio>() == 8);
    assert!(offset_of!(Mdio, context) == 0 && offset_of!(Mdio, lock) == 8);
    assert!(offset_of!(Mdio, unlock) == 16 && offset_of!(Mdio, read) == 24);
    assert!(offset_of!(Mdio, write) == 32 && offset_of!(Mdio, delay) == 40);
};

impl gem::Mdio for Mdio {
    fn lock(&self) {
        // SAFETY: The native MDIO lock is live and the caller does not hold it.
        unsafe { (self.lock)(self.context) }
    }

    fn unlock(&self) {
        // SAFETY: The same synchronous transaction acquired this lock once.
        unsafe { (self.unlock)(self.context) }
    }

    fn read(&self, offset: u32) -> u32 {
        // SAFETY: The driver maps both GEM registers for the full transaction.
        unsafe { (self.read)(self.context, offset) }
    }

    fn write(&self, offset: u32, value: u32) {
        // SAFETY: The management register is mapped and protected by the lock.
        unsafe { (self.write)(self.context, offset, value) }
    }

    fn delay(&self, us: u32) {
        // SAFETY: Native code provides the synchronous microsecond timer.
        unsafe { (self.delay)(self.context, us) }
    }
}

/// # Safety
/// Supply a live GEM, timer and MDIO lock to the synchronous callbacks.
/// The caller must be able to acquire the lock without reentry.
// SAFETY: The native owner lends an immutable callback table until return.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_access(
    bus: &Mdio,
    operation: u32,
    phy: u32,
    reg: u32,
    data: u16,
) -> i32 {
    gem::access(bus, operation, phy, reg, data)
}

#[repr(C)]
struct Link {
    bus: Mdio,
    response: unsafe extern "C" fn(Context, bool, u16),
    publish: unsafe extern "C" fn(Context, Mode, bool),
    promiscuous: unsafe extern "C" fn(Context) -> bool,
    apply: unsafe extern "C" fn(Context, u32, u64),
    reserve_log: unsafe extern "C" fn(Context) -> bool,
    log: unsafe extern "C" fn(Context, u16, u16, u16, u16),
    event: unsafe extern "C" fn(bool),
    initial: unsafe extern "C" fn(Context, u16, bool),
}

const _: () = {
    assert!(size_of::<Probe>() == 12 && align_of::<Probe>() == 4);
    assert!(offset_of!(Probe, address) == 0 && offset_of!(Probe, id) == 4);
    assert!(offset_of!(Probe, responding) == 8);
    assert!(size_of::<Setup>() == 14 && align_of::<Setup>() == 2);
    assert!(offset_of!(Setup, previous) == 0 && offset_of!(Setup, restarted) == 2);
    assert!(offset_of!(Setup, advertised) == 4 && offset_of!(Setup, ctrl1000) == 6);
    assert!(offset_of!(Setup, misc) == 8 && offset_of!(Setup, clock) == 10);
    assert!(offset_of!(Setup, rx_skew) == 12 && offset_of!(Setup, tx_delay) == 13);
    assert!(size_of::<State>() == 12 && align_of::<State>() == 4);
    assert!(offset_of!(State, mode) == 0 && offset_of!(State, known) == 8);
    assert!(offset_of!(State, responding) == 9 && offset_of!(State, up) == 10);
    assert!(size_of::<Link>() == 112 && align_of::<Link>() == 8);
    assert!(offset_of!(Link, bus) == 0 && offset_of!(Link, response) == 48);
    assert!(offset_of!(Link, publish) == 56 && offset_of!(Link, promiscuous) == 64);
    assert!(offset_of!(Link, apply) == 72 && offset_of!(Link, reserve_log) == 80);
    assert!(offset_of!(Link, log) == 88 && offset_of!(Link, event) == 96);
    assert!(offset_of!(Link, initial) == 104);
};

impl gem::Link for Link {
    fn response(&self, responding: bool, bmsr: u16) {
        // SAFETY: The driver owns its cached PHY state and log budget.
        unsafe { (self.response)(self.bus.context, responding, bmsr) }
    }

    fn publish(&self, mode: Mode, up: bool) {
        // SAFETY: Only the startup thread or its successor worker publishes link state.
        unsafe { (self.publish)(self.bus.context, mode, up) }
    }

    fn promiscuous(&self) -> bool {
        // SAFETY: Native code supplies the current interface filter flag.
        unsafe { (self.promiscuous)(self.bus.context) }
    }

    fn apply(&self, config: u32, up: bool, speed_mbps: u32) {
        let baud = gem::baud_rate(up, speed_mbps);
        // SAFETY: The MAC and attached XNU interface remain native-owned.
        unsafe { (self.apply)(self.bus.context, config, baud) };
        // Publish the same sample after setting the ifnet rate and before
        // reserving a log or posting a carrier event.
        #[cfg(target_os = "none")]
        crate::registry::publish_link(up, baud);
    }

    fn reserve_log(&self) -> bool {
        // SAFETY: The caller owns the driver and its diagnostic counter.
        unsafe { (self.reserve_log)(self.bus.context) }
    }

    fn log(&self, bmsr: u16, aux: u16, partner: u16, gigabit: u16) {
        // SAFETY: A reserved native log receives only copied register values.
        unsafe { (self.log)(self.bus.context, bmsr, aux, partner, gigabit) }
    }

    fn event(&self, up: bool) {
        // SAFETY: The event callback checks native attachment before posting.
        unsafe { (self.event)(up) }
    }

    fn initial(&self, status: u16, done: bool) {
        // SAFETY: The initializing caller owns the native diagnostics.
        unsafe { (self.initial)(self.bus.context, status, done) }
    }
}

/// # Safety
/// Keep the same mapping, lock and timer as for a single access through all
/// probe attempts. The supplied address is retained on failure.
// SAFETY: The startup owner lends its table synchronously after GPIO reset.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_probe(bus: &Mdio, address: u32) -> Probe {
    gem::probe(bus, address)
}

/// # Safety
/// Keep the live MDIO callbacks until the last readback. Configuration
/// runs during startup before the worker can poll the selected PHY.
// SAFETY: The setup report contains only copied register values and flags.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_configure(bus: &Mdio, address: u32) -> Setup {
    gem::configure(bus, address)
}

/// # Safety
/// Start with a live MDIO table and no lock held. Keep native driver state
/// and callbacks valid until return. Serialize startup and worker polls.
// SAFETY: This call holds no Rust reference into mutable driver state.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_ethernet_poll(
    link: &Link,
    address: u32,
    previous: State,
    worker: bool,
) {
    gem::poll(&link.bus, link, address, previous, worker)
}
