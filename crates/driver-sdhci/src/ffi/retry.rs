//! Synchronous transfer effects from native/retry.hpp.
use core::mem::{align_of, offset_of, size_of};

use super::bus::Card;
use super::engine::{Buffer, Device, EngineOps};
use crate::bus::{self, Health};
use crate::card::CardKey;
use crate::engine::Request;
use crate::retry::{self, Port, Settings};
use crate::transfer::Segment;
use core::ffi::c_void;

#[repr(C)]
pub struct Ops<'a> {
    settings: unsafe extern "C" fn(&Buffer) -> Settings,
    engine: &'a EngineOps,
    request: unsafe extern "C" fn(&Buffer) -> Request,
    absent: unsafe extern "C" fn() -> bool,
    removed: unsafe extern "C" fn(&Buffer),
    retune_failed: unsafe extern "C" fn(u32),
    delay_us: unsafe extern "C" fn(u32),
    failed: unsafe extern "C" fn(&Buffer, bool),
    health: unsafe extern "C" fn() -> Health,
    publish: unsafe extern "C" fn(Health),
    identity: unsafe extern "C" fn() -> CardKey,
    begin: unsafe extern "C" fn(u32) -> bool,
    finish: unsafe extern "C" fn(bool),
    offline: unsafe extern "C" fn(u32),
    admit: unsafe extern "C" fn(&Buffer, u32) -> bool,
    activity: unsafe extern "C" fn(bool),
}

const _: () = {
    assert!(size_of::<Settings>() == 8 && align_of::<Settings>() == 4);
    assert!(offset_of!(Settings, mhz) == 0 && offset_of!(Settings, adma) == 4);
    assert!(offset_of!(Settings, low_voltage) == 5 && offset_of!(Settings, recovering) == 6);
    assert!(size_of::<Ops>() == 128 && align_of::<Ops>() == 8);
    assert!(offset_of!(Ops, settings) == 0 && offset_of!(Ops, engine) == 8);
    assert!(offset_of!(Ops, request) == 16 && offset_of!(Ops, absent) == 24);
    assert!(offset_of!(Ops, removed) == 32 && offset_of!(Ops, retune_failed) == 40);
    assert!(offset_of!(Ops, delay_us) == 48 && offset_of!(Ops, failed) == 56);
    assert!(offset_of!(Ops, health) == 64 && offset_of!(Ops, publish) == 72);
    assert!(offset_of!(Ops, identity) == 80 && offset_of!(Ops, begin) == 88);
    assert!(offset_of!(Ops, finish) == 96 && offset_of!(Ops, offline) == 104);
    assert!(offset_of!(Ops, admit) == 112 && offset_of!(Ops, activity) == 120);
};

pub(super) struct Transfer<'a> {
    card: &'a Card<'a>,
    request: Buffer,
}

impl<'a> Transfer<'a> {
    pub(super) fn new(
        card: &'a Card<'a>,
        lba: u64,
        count: u32,
        read: bool,
        buffer: *mut u8,
    ) -> Self {
        Self {
            card,
            request: Buffer {
                lba,
                count,
                read,
                buffer,
                segments: core::ptr::null(),
                segment_count: 0,
                cache: core::ptr::null_mut(),
            },
        }
    }

    // The block walker lends its immutable runs only for this attempt.
    // The native mapping and descriptor table stay with the locked slot.
    pub(super) fn direct(mut self, segments: &[Segment], cache: *mut c_void) -> bool {
        self.request.segments = segments.as_ptr();
        self.request.segment_count = segments.len() as u32;
        self.request.cache = cache;
        self.request().adma(&self.engine())
    }

    pub(super) fn run(self) -> bool {
        retry::run(&self, self.request.count)
    }
}

impl Port for Transfer<'_> {
    fn tuner(&self) -> &impl bus::Tuner {
        self.card.tuner
    }

    fn admit(&self, blocks: u32) -> bool {
        // SAFETY: The locked slot can check the live request against its capacity.
        unsafe { (self.card.retry.admit)(&self.request, blocks) }
    }

    fn activity(&self, active: bool) {
        // SAFETY: The platform owns the activity LED for each paired request.
        unsafe { (self.card.retry.activity)(active) }
    }

    fn settings(&self) -> Settings {
        // SAFETY: The live request and locked controller supply a copy.
        unsafe { (self.card.retry.settings)(&self.request) }
    }

    fn request(&self) -> Request {
        // SAFETY: The locked slot supplies the current mode and geometry.
        unsafe { (self.card.retry.request)(&self.request) }
    }

    fn engine(&self) -> impl crate::engine::Port + '_ {
        Device {
            ops: self.card.retry.engine,
            context: &self.request,
        }
    }

    fn absent(&self) -> bool {
        // SAFETY: The locked controller owns the card-detect input.
        unsafe { (self.card.retry.absent)() }
    }

    fn removed(&self) {
        // SAFETY: Only the live request's scalar fields are logged.
        unsafe { (self.card.retry.removed)(&self.request) }
    }

    fn retune_failed(&self, loops: u32) {
        // SAFETY: The native diagnostic consumes the loop count by value.
        unsafe { (self.card.retry.retune_failed)(loops) }
    }

    fn delay_us(&self, us: u32) {
        // SAFETY: The platform performs a bounded synchronous delay.
        unsafe { (self.card.retry.delay_us)(us) }
    }

    fn failed(&self, adma: bool) {
        // SAFETY: The logged request is still live after the final attempt.
        unsafe { (self.card.retry.failed)(&self.request, adma) }
    }

    fn health(&self) -> Health {
        // SAFETY: The locked slot supplies its counters by value.
        unsafe { (self.card.retry.health)() }
    }

    fn publish(&self, health: Health) {
        // SAFETY: The paired native owner updates the same locked slot.
        unsafe { (self.card.retry.publish)(health) }
    }

    fn identity(&self) -> CardKey {
        // SAFETY: The controller copies its CID and capacity under the lock.
        unsafe { (self.card.retry.identity)() }
    }

    fn begin(&self, next: u32) -> bool {
        // SAFETY: The serialized slot saves write protection before reentry.
        unsafe { (self.card.retry.begin)(next) }
    }

    fn initialize(&self) -> bool {
        // begin set recovering, so these reads cannot trigger a second
        // speed reduction. Rust owns each request and holds no buffer borrow.
        crate::start::initialize(self.card)
    }

    fn finish(&self, read_only: bool) {
        // SAFETY: The same slot restores its saved state before returning.
        unsafe { (self.card.retry.finish)(read_only) }
    }

    fn offline(&self, next: u32) {
        // SAFETY: The native owner publishes offline and logs the speed.
        unsafe { (self.card.retry.offline)(next) }
    }
}

/// # Safety
/// Hold the slot lock and satisfy pectin_sdhci_initialize's controller and
/// callback requirements throughout, including any nested verification.
/// Supply an aligned buffer covering every block admitted by the slot.
/// For ADMA, lend initialized segments and a separate, aligned descriptor
/// table with exclusive CPU access between the inhibit wait and cache clean.
/// Keep the data buffer mapped throughout DMA. PIO accesses one block at a time.
// SAFETY: The serialized native transfer retains its buffers through return.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_sdhci_retry(
    card: &Card<'_>,
    lba: u64,
    blocks: u32,
    read: bool,
    buffer: *mut u8,
) -> bool {
    Transfer::new(card, lba, blocks, read, buffer).run()
}
