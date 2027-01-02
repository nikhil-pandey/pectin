//! Client transfer and one-time publication from drivers/gpu/service_class.hpp
//! at 25bb6a18. A registered metaclass cannot be constructed a second time.
#![forbid(unsafe_code)]

use core::ffi::c_void;
use core::mem::MaybeUninit;
use core::ptr;
use core::sync::atomic::{AtomicBool, AtomicPtr, Ordering};

pub(super) type Object = *mut c_void;

pub(super) const ERROR: i32 = 0xe000_02bc_u32 as i32;
pub(super) const NO_MEMORY: i32 = 0xe000_02bd_u32 as i32;
pub(super) const BAD_ARGUMENT: i32 = 0xe000_02c2_u32 as i32;

pub(super) fn open(
    provider: Object,
    reply: Option<&mut MaybeUninit<Object>>,
    create: impl FnOnce() -> Object,
    initialize: impl FnOnce(Object) -> bool,
    attach: impl FnOnce(Object, Object) -> bool,
    start: impl FnOnce(Object, Object) -> bool,
    release: impl FnOnce(Object),
) -> i32 {
    let Some(reply) = reply else {
        return BAD_ARGUMENT;
    };
    let client = create();
    if client.is_null() {
        return NO_MEMORY;
    }
    if initialize(client) && attach(client, provider) && start(client, provider) {
        reply.write(client);
        0
    } else {
        release(client);
        ERROR
    }
}

#[derive(Debug, PartialEq, Eq)]
#[repr(u8)]
pub(super) enum Claim {
    Build,
    Published,
    Unavailable,
}

pub(super) struct Publication {
    attempted: AtomicBool,
    instance: AtomicPtr<c_void>,
}

impl Publication {
    pub(super) const fn new() -> Self {
        Self {
            attempted: AtomicBool::new(false),
            instance: AtomicPtr::new(ptr::null_mut()),
        }
    }

    pub(super) fn claim(&self) -> Claim {
        if !self.attempted.swap(true, Ordering::AcqRel) {
            Claim::Build
        } else if self.current().is_null() {
            Claim::Unavailable
        } else {
            Claim::Published
        }
    }

    pub(super) fn finish(&self, instance: Object) {
        self.instance.store(instance, Ordering::Release);
    }

    pub(super) fn current(&self) -> Object {
        self.instance.load(Ordering::Acquire)
    }
}
