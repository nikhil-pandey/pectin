//! Synchronous transfer effects from native/retry.hpp.
use core::ffi::c_void;
use core::mem::{align_of, offset_of, size_of};

use super::bus::Tuner;
use super::engine::{Device, EngineOps};
use crate::bus::{self, Health};
use crate::card::CardKey;
use crate::engine::Request;
use crate::retry::{self, Port, Settings};

#[repr(C)]
pub struct Ops<'a> {
    settings: unsafe extern "C" fn(*mut c_void) -> Settings,
    engine: &'a EngineOps,
    request: unsafe extern "C" fn(*mut c_void) -> Request,
    absent: unsafe extern "C" fn() -> bool,
    removed: unsafe extern "C" fn(*mut c_void),
    retune_failed: unsafe extern "C" fn(u32),
    delay_us: unsafe extern "C" fn(u32),
    failed: unsafe extern "C" fn(*mut c_void, bool),
    health: unsafe extern "C" fn() -> Health,
    publish: unsafe extern "C" fn(Health),
    identity: unsafe extern "C" fn() -> CardKey,
    begin: unsafe extern "C" fn(u32) -> bool,
    initialize: unsafe extern "C" fn() -> bool,
    finish: unsafe extern "C" fn(bool),
    offline: unsafe extern "C" fn(u32),
    admit: unsafe extern "C" fn(*mut c_void, u32) -> bool,
    activity: unsafe extern "C" fn(bool),
}

const _: () = {
    assert!(size_of::<Settings>() == 8 && align_of::<Settings>() == 4);
    assert!(offset_of!(Settings, mhz) == 0 && offset_of!(Settings, adma) == 4);
    assert!(offset_of!(Settings, low_voltage) == 5 && offset_of!(Settings, recovering) == 6);
    assert!(size_of::<Ops>() == 136 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, settings) == 0 && offset_of!(Ops, engine) == 8);
    assert!(offset_of!(Ops, request) == 16 && offset_of!(Ops, absent) == 24);
    assert!(offset_of!(Ops, removed) == 32 && offset_of!(Ops, retune_failed) == 40);
    assert!(offset_of!(Ops, delay_us) == 48 && offset_of!(Ops, failed) == 56);
    assert!(offset_of!(Ops, health) == 64 && offset_of!(Ops, publish) == 72);
    assert!(offset_of!(Ops, identity) == 80 && offset_of!(Ops, begin) == 88);
    assert!(offset_of!(Ops, initialize) == 96 && offset_of!(Ops, finish) == 104);
    assert!(offset_of!(Ops, offline) == 112 && offset_of!(Ops, admit) == 120);
    assert!(offset_of!(Ops, activity) == 128);
};

pub(super) struct Transfer<'a> {
    pub(super) ops: &'a Ops<'a>,
    pub(super) tuner: &'a Tuner<'a>,
    pub(super) context: *mut c_void,
}

impl Port for Transfer<'_> {
    fn tuner(&self) -> &impl bus::Tuner {
        self.tuner
    }

    fn admit(&self, blocks: u32) -> bool {
        // SAFETY: The locked slot can check the live request against its capacity.
        unsafe { (self.ops.admit)(self.context, blocks) }
    }

    fn activity(&self, active: bool) {
        // SAFETY: The platform owns the activity LED for each paired request.
        unsafe { (self.ops.activity)(active) }
    }

    fn settings(&self) -> Settings {
        // SAFETY: The live request and locked controller supply a copy.
        unsafe { (self.ops.settings)(self.context) }
    }

    fn request(&self) -> Request {
        // SAFETY: The locked slot supplies the current mode and geometry.
        unsafe { (self.ops.request)(self.context) }
    }

    fn engine(&self) -> impl crate::engine::Port + '_ {
        Device {
            ops: self.ops.engine,
            context: self.context,
        }
    }

    fn absent(&self) -> bool {
        // SAFETY: The locked controller owns the card-detect input.
        unsafe { (self.ops.absent)() }
    }

    fn removed(&self) {
        // SAFETY: Only the live request's scalar fields are logged.
        unsafe { (self.ops.removed)(self.context) }
    }

    fn retune_failed(&self, loops: u32) {
        // SAFETY: The native diagnostic consumes the loop count by value.
        unsafe { (self.ops.retune_failed)(loops) }
    }

    fn delay_us(&self, us: u32) {
        // SAFETY: The platform performs a bounded synchronous delay.
        unsafe { (self.ops.delay_us)(us) }
    }

    fn failed(&self, adma: bool) {
        // SAFETY: The logged request is still live after the final attempt.
        unsafe { (self.ops.failed)(self.context, adma) }
    }

    fn health(&self) -> Health {
        // SAFETY: The locked slot supplies its counters by value.
        unsafe { (self.ops.health)() }
    }

    fn publish(&self, health: Health) {
        // SAFETY: The paired native owner updates the same locked slot.
        unsafe { (self.ops.publish)(health) }
    }

    fn identity(&self) -> CardKey {
        // SAFETY: The controller copies its CID and capacity under the lock.
        unsafe { (self.ops.identity)() }
    }

    fn begin(&self, next: u32) -> bool {
        // SAFETY: The serialized slot saves write protection before reentry.
        unsafe { (self.ops.begin)(next) }
    }

    fn initialize(&self) -> bool {
        // SAFETY: Nested verification owns its own command and transfer
        // contexts. Rust holds no references to the controller or buffers.
        unsafe { (self.ops.initialize)() }
    }

    fn finish(&self, read_only: bool) {
        // SAFETY: The same slot restores its saved state before returning.
        unsafe { (self.ops.finish)(read_only) }
    }

    fn offline(&self, next: u32) {
        // SAFETY: The native owner publishes offline and logs the speed.
        unsafe { (self.ops.offline)(next) }
    }
}

/// # Safety
/// Hold the controller lock and lend immutable callback tables, the matching
/// request and a valid transfer buffer throughout. Access each command result
/// only during its synchronous callback.
/// For ADMA, lend initialized segments and a separate, aligned descriptor
/// table with exclusive CPU access between the inhibit wait and cache clean.
/// Keep the data buffer mapped throughout DMA. PIO accesses one block at a time.
/// Keep callbacks synchronous and non-throwing, including nested verification.
// SAFETY: The native transfer retains each request's stack storage through return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_retry(
    ops: &Ops<'_>,
    tuner: &Tuner<'_>,
    context: *mut c_void,
    blocks: u32,
) -> bool {
    retry::run(
        &Transfer {
            ops,
            tuner,
            context,
        },
        blocks,
    )
}
