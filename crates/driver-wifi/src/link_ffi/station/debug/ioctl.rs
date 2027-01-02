//! Version 6 of drivers/wifi/cyw43455_debug_ioctl.h. The pending slot
//! doubles as XNU's stable wait address. No Rust borrow spans sleep.
use super::{Runtime, Shared, abi::*};
use crate::boot_ffi::{kpi_IOLockLock, kpi_IOLockUnlock};
use crate::sdio_ffi::{kpi_clock_get_uptime, kpi_nanoseconds_to_absolutetime};
use crate::{station::write_field, wipe};
use core::mem::MaybeUninit;
use core::slice;

use super::layout::{FINISH_SAE, IOCTL_INDEX, Request, SET_CCMP, STATUS, VERSION};

const DEBUG: u64 = 0xc000_0000 | ((size_of::<Request>() as u64) << 16) | (0x69 << 8) | IOCTL_INDEX;

impl Request {
    fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: Version 6 has no padding. All fields are integer arrays
        // or integers and every input byte is initialized by the ioctl copy.
        unsafe { slice::from_raw_parts_mut((self as *mut Self).cast(), size_of::<Self>()) }
    }
}

#[derive(PartialEq)]
#[repr(u8)]
enum State {
    Idle,
    Queued,
    Busy,
    Done,
    Abandoned,
}

pub(super) struct Pending {
    request: Request,
    state: State,
    result: i32,
    failed: bool,
}

pub(super) unsafe extern "C" fn ioctl(interface: Object, command: u64, data: Object) -> i32 {
    // SAFETY: ifnet_allocate registered the shared record as the softc.
    let shared = unsafe { &*kpi_ifnet_softc(interface).cast::<Shared>() };
    match command {
        0x8020_6910 => {
            // SAFETY: This is the calling ifnet.
            let up = unsafe { kpi_ifnet_flags(interface) & 1 != 0 };
            shared.queue(|queue| queue.admin_up = up);
            return 0;
        }
        0x8020_6931 | 0x8020_6932 => return 0,
        DEBUG => {}
        // SAFETY: Other commands retain their original BSD parameters.
        _ => return unsafe { kpi_ether_ioctl(interface, command as u32, data) },
    }
    // SAFETY: DEBUG encodes the size of a complete copy-in/copy-out record.
    let Some(request) = (unsafe { data.cast::<Request>().as_mut() }) else {
        return 22;
    };
    if request.version != VERSION
        || request.operation > FINISH_SAE
        || request.data_bytes as usize > request.data.len()
    {
        return 22;
    }
    // SAFETY: The ioctl callback executes in the calling thread.
    if request.operation != STATUS && unsafe { kpi_kauth_getuid() } != 0 {
        return 1;
    }
    let mut deadline = 0;
    let mut interval = 0;
    // SAFETY: The lock stays live on the interface. While locked, this
    // thread owns each access to pending. Sleep releases and reacquires it.
    unsafe {
        kpi_clock_get_uptime(&mut deadline);
        kpi_nanoseconds_to_absolutetime(15_000_000_000, &mut interval);
        deadline = deadline.wrapping_add(interval);
        let lock = shared.request_lock;
        let p = shared.pending.get();
        let event = (&raw mut (*p).request).cast();
        kpi_IOLockLock(lock);
        if (*p).failed || (*p).state != State::Idle {
            let result = if (*p).failed { 5 } else { 16 };
            kpi_IOLockUnlock(lock);
            return result;
        }
        write_field((*p).request.bytes(), request.bytes());
        (*p).state = State::Queued;
        while (*p).state != State::Done {
            kpi_IOLockSleepDeadline(lock, event, deadline, 0);
            let mut now = 0;
            kpi_clock_get_uptime(&mut now);
            if (*p).state != State::Done && now >= deadline {
                if (*p).state == State::Queued {
                    wipe::bytes((*p).request.bytes());
                    (*p).state = State::Idle;
                } else {
                    (*p).state = State::Abandoned;
                }
                kpi_IOLockUnlock(lock);
                return 60;
            }
        }
        write_field(request.bytes(), (*p).request.bytes());
        wipe::bytes((*p).request.bytes());
        (*p).state = State::Idle;
        let result = (*p).result;
        kpi_IOLockUnlock(lock);
        result
    }
}

impl Shared {
    fn take(&self, request: &mut Request) -> bool {
        // SAFETY: The request lock serializes pending with ioctl and wakeup.
        unsafe {
            kpi_IOLockLock(self.request_lock);
            let pending = &mut *self.pending.get();
            let queued = pending.state == State::Queued;
            if queued {
                write_field(request.bytes(), pending.request.bytes());
                wipe::bytes(pending.request.bytes());
                pending.state = State::Busy;
            }
            kpi_IOLockUnlock(self.request_lock);
            queued
        }
    }
    fn complete(&self, request: Option<&mut Request>, result: i32) -> bool {
        // SAFETY: This is the sole worker. The lock covers completion,
        // publication of failure and the wakeup of the matching waiter.
        unsafe {
            kpi_IOLockLock(self.request_lock);
            let pending = &mut *self.pending.get();
            let abandoned = pending.state == State::Abandoned;
            let notify = if let Some(request) = request {
                if abandoned {
                    pending.state = State::Idle;
                } else {
                    write_field(pending.request.bytes(), request.bytes());
                }
                !abandoned
            } else {
                pending.failed = true;
                if pending.state == State::Queued {
                    wipe::bytes(pending.request.bytes());
                    true
                } else {
                    false
                }
            };
            if notify {
                pending.result = result;
                pending.state = State::Done;
                kpi_IOLockWakeup(self.request_lock, (&raw mut pending.request).cast(), true);
            }
            kpi_IOLockUnlock(self.request_lock);
            abandoned
        }
    }
    pub(super) fn fail(&self) {
        self.complete(None, 5);
    }
}

impl Runtime<'_> {
    pub(super) fn service_request(&mut self, admin_up: bool) {
        // SAFETY: Every field is an integer or byte array.
        let mut request = unsafe { MaybeUninit::<Request>::zeroed().assume_init() };
        if !self.shared.take(&mut request) {
            return;
        }
        let result = self.process(&mut request, admin_up);
        if request.operation == SET_CCMP {
            wipe::bytes(&mut request.data);
        }
        if self.shared.complete(Some(&mut request), result)
            && request.operation != STATUS
            && self.inbox().owner == request.token
        {
            self.disconnect();
        }
    }
}
