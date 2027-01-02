//! SD block service methods from drivers/storage/sdhci/sdhci_bcm2712.cpp
//! at cec6be16. A terminated instance keeps its identity after card removal.

use super::start::Ops;
use core::ffi::{c_char, c_void};
use core::mem::offset_of;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, AtomicU32, Ordering};

const SUCCESS: i32 = 0;
const BAD_ARGUMENT: i32 = 0xe000_02c2u32 as i32;
const UNSUPPORTED: i32 = 0xe000_02c7u32 as i32;
const NOT_READY: i32 = 0xe000_02d8u32 as i32;
const OFFLINE: i32 = 0xe000_02d9u32 as i32;

#[repr(C)]
struct Identity {
    name: [c_char; 6],
    revision: [c_char; 4],
    transport: [c_char; 48],
}

const GENERATION: usize = 0x1f0;
const IDENTITY: usize = GENERATION - size_of::<Identity>();

#[repr(C)]
struct Source {
    active: &'static AtomicU32,
    online: &'static AtomicBool,
    ejected: &'static AtomicBool,
    start: &'static Ops,
    root: unsafe extern "C" fn() -> bool,
    read_only: unsafe extern "C" fn() -> bool,
    capacity: unsafe extern "C" fn() -> u64,
    blocks: unsafe extern "C" fn() -> u64,
    lock: unsafe extern "C" fn() -> bool,
    unlock: unsafe extern "C" fn(bool),
}

const _: () = {
    assert!(size_of::<Identity>() == 58 && IDENTITY == 0x1b6);
    assert!(offset_of!(Identity, revision) == 6 && offset_of!(Identity, transport) == 10);
    assert!(size_of::<Source>() == 80 && align_of::<Source>() == 8);
    assert!(offset_of!(Source, active) == 0 && offset_of!(Source, online) == 8);
    assert!(offset_of!(Source, ejected) == 16 && offset_of!(Source, start) == 24);
    assert!(offset_of!(Source, root) == 32 && offset_of!(Source, read_only) == 40);
    assert!(offset_of!(Source, capacity) == 48 && offset_of!(Source, blocks) == 56);
    assert!(offset_of!(Source, lock) == 64 && offset_of!(Source, unlock) == 72);
};

static SOURCE: AtomicPtr<Source> = AtomicPtr::new(ptr::null_mut());

// SAFETY contract: only installed methods may use this accessor. The source
// is published once before the vptr and is never cleared or reclaimed.
unsafe fn source() -> &'static Source {
    // SAFETY: The native slot, controller atomics and callbacks are static.
    unsafe { &*SOURCE.load(Ordering::Acquire) }
}

type Instance = *mut c_void;

impl Source {
    unsafe fn active(&self, instance: Instance) -> bool {
        if instance.is_null() {
            return false;
        }
        // SAFETY: Each instance owns a 512-byte allocation. The naturally
        // aligned generation word is accessed atomically after publication.
        let generation = unsafe {
            let word = instance.byte_add(GENERATION).cast::<u32>();
            AtomicU32::from_ptr(word).load(Ordering::Acquire)
        };
        let active = self.active.load(Ordering::Acquire);
        generation != 0 && generation == active
    }

    unsafe fn online(&self, instance: Instance) -> bool {
        // SAFETY: The method receiver lives until the report completes.
        unsafe { self.active(instance) && self.online.load(Ordering::Acquire) }
    }
}

unsafe extern "C" fn eject(instance: Instance) -> i32 {
    // SAFETY: These are the controller's immutable operations. The lock
    // callback returns true only after taking the live slot lock.
    let slot = unsafe { source() };
    // SAFETY: Neither check retains data from the instance.
    unsafe {
        if (slot.root)() {
            return UNSUPPORTED;
        }
        if !(slot.lock)() {
            return OFFLINE;
        }
    }
    // SAFETY: The slot lock protects generation and mappings until unlock.
    let active = unsafe { slot.active(instance) };
    if active {
        slot.ejected.store(true, Ordering::Release);
        slot.online.store(false, Ordering::Release);
        slot.start.power_off();
    }
    // SAFETY: Pair the acquired lock once. Only after releasing the lock
    // may the native owner update registry properties and log the result.
    unsafe { (slot.unlock)(active) };
    SUCCESS
}

unsafe extern "C" fn format(_: Instance, _: u64) -> i32 {
    UNSUPPORTED
}

unsafe extern "C" fn capacities(instance: Instance, out: *mut u64, count: u32) -> u32 {
    // SAFETY: The published receiver carries the generation word. A positive
    // count with a non-null output lends the first capacity entry.
    unsafe {
        let slot = source();
        if !slot.active(instance) {
            return 0;
        }
        if !out.is_null() && count != 0 {
            out.write((slot.capacity)());
        }
    }
    // A size-only request still reports one format for an active SD card.
    1
}

unsafe extern "C" fn unsupported(_: Instance, _: bool) -> i32 {
    UNSUPPORTED
}

unsafe fn ready(instance: Instance) -> i32 {
    // SAFETY: The sync methods retain the receiver throughout this query.
    if unsafe { source().online(instance) } {
        SUCCESS
    } else {
        NOT_READY
    }
}

unsafe extern "C" fn sync_cache(instance: Instance) -> i32 {
    // SAFETY: The slot method lends its receiver for this call.
    unsafe { ready(instance) }
}

unsafe extern "C" fn sync(instance: Instance, _: u64, _: u64, _: u32) -> i32 {
    // SAFETY: The slot method lends its receiver for this call.
    unsafe { ready(instance) }
}

unsafe extern "C" fn vendor(_: Instance) -> *mut c_char {
    static mut EMPTY: c_char = 0;
    &raw mut EMPTY
}

unsafe fn identity(instance: Instance) -> *mut Identity {
    // SAFETY: The identity lies immediately before the generation word in
    // this allocation, even if a replacement card has since been published.
    unsafe { instance.byte_add(IDENTITY).cast() }
}

unsafe extern "C" fn product(instance: Instance) -> *mut c_char {
    // SAFETY: The receiver owns the terminated name.
    unsafe { ptr::addr_of_mut!((*identity(instance)).name).cast() }
}

unsafe extern "C" fn revision(instance: Instance) -> *mut c_char {
    // SAFETY: The receiver owns the terminated revision.
    unsafe { ptr::addr_of_mut!((*identity(instance)).revision).cast() }
}

unsafe extern "C" fn details(instance: Instance) -> *mut c_char {
    // SAFETY: The receiver owns the terminated transport description.
    unsafe { ptr::addr_of_mut!((*identity(instance)).transport).cast() }
}

unsafe extern "C" fn size(_: Instance, out: *mut u64) -> i32 {
    if out.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: The caller lends one writable size.
    unsafe { out.write(512) };
    SUCCESS
}

unsafe extern "C" fn last(instance: Instance, out: *mut u64) -> i32 {
    if out.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: Use the current block count only for the matching instance.
    // The caller lends one writable block number for either result.
    unsafe {
        let slot = source();
        let count = if slot.active(instance) {
            (slot.blocks)()
        } else {
            0
        };
        out.write(count.saturating_sub(1));
        if count == 0 { OFFLINE } else { SUCCESS }
    }
}

unsafe extern "C" fn state(instance: Instance, present: *mut bool, changed: *mut bool) -> i32 {
    // SAFETY: The receiver and both optional, sequential outputs are live.
    unsafe {
        let slot = source();
        let online = slot.online(instance) && !slot.ejected.load(Ordering::Acquire);
        if !present.is_null() {
            present.write(online);
        }
        if !changed.is_null() {
            changed.write(false);
        }
    }
    SUCCESS
}

unsafe extern "C" fn removable(_: Instance, out: *mut bool) -> i32 {
    if out.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: The caller lends one writable flag and the slot is published.
    unsafe { out.write(!(source().root)()) };
    SUCCESS
}

unsafe extern "C" fn disabled(_: Instance, out: *mut bool) -> i32 {
    if out.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: The caller lends one writable flag.
    unsafe { out.write(false) };
    SUCCESS
}

unsafe extern "C" fn protected(_: Instance, out: *mut bool) -> i32 {
    if out.is_null() {
        return BAD_ARGUMENT;
    }
    // SAFETY: Use the published controller's live write-protection flag.
    unsafe { out.write((source().read_only)()) };
    SUCCESS
}

unsafe extern "C" fn poll(_: Instance, required: *mut bool, expensive: *mut bool) -> i32 {
    for out in [required, expensive] {
        if !out.is_null() {
            // SAFETY: The caller lends each non-null output for one store.
            unsafe { out.write(false) };
        }
    }
    SUCCESS
}

/// # Safety
/// Supply the unpublished 26B131 table and static source. Keep each
/// instance, its generation word and its identity alive through every call.
// SAFETY: The native owner publishes instances only after installation.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_sdhci_install_media(table: &mut [usize; 326], slot: &'static Source) {
    SOURCE.store(ptr::from_ref(slot).cast_mut(), Ordering::Release);
    table[272] = eject as *const () as usize;
    table[273] = format as *const () as usize;
    table[274] = capacities as *const () as usize;
    table[275] = unsupported as *const () as usize;
    table[276] = sync_cache as *const () as usize;
    table[277] = vendor as *const () as usize;
    table[278] = product as *const () as usize;
    table[279] = revision as *const () as usize;
    table[280] = details as *const () as usize;
    table[281] = size as *const () as usize;
    table[282] = removable as *const () as usize;
    table[283] = disabled as *const () as usize;
    table[284] = last as *const () as usize;
    table[285] = state as *const () as usize;
    table[286] = poll as *const () as usize;
    table[287] = removable as *const () as usize;
    table[288] = protected as *const () as usize;
    table[289] = disabled as *const () as usize;
    table[290] = unsupported as *const () as usize;
    table[296] = sync as *const () as usize;
}
