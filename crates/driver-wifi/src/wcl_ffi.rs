//! Synchronous WCL gate from drivers/wifi/wifi_native_wcl_kernel.cpp at b0ef3e73.
#![allow(
    unsafe_code,
    reason = "26B131 command gate, borrowed station and WCL event buffers"
)]

use crate::apple;
use crate::notifications::{self, Notice};
use crate::reports::{self, Quality};
use crate::station_ffi::ScanBss;
use core::ffi::c_void;
use core::mem::{MaybeUninit, offset_of};
use core::ptr;

type Object = *mut c_void;

#[repr(C)]
pub struct Target {
    controller: Object,
    station: Object,
    gate: Object,
}

const _: () = {
    assert!(size_of::<Target>() == 24 && align_of::<Target>() == 8);
    assert!(offset_of!(Target, controller) == 0 && offset_of!(Target, station) == 8);
    assert!(offset_of!(Target, gate) == 16);
    assert!(size_of::<Notice>() == 4 && align_of::<Notice>() == 4);
    // apple_wcl.hpp supplies these tags to the station worker.
    assert!(Notice::CountryChanged as u32 == 0 && Notice::AssociationFailed as u32 == 1);
    assert!(Notice::Associated as u32 == 2 && Notice::AssociatedAndConnected as u32 == 3);
    assert!(Notice::Connected as u32 == 4 && Notice::HandshakeFailed as u32 == 5);
    assert!(Notice::Deauthenticated as u32 == 6 && Notice::Disassociated as u32 == 7);
    assert!(Notice::LinkDown as u32 == 8);
};

struct Message<'a> {
    target: &'a Target,
    kind: u32,
    payload: &'a [u8],
}

type Action = unsafe extern "C" fn(Object, Object, Object, Object, Object) -> i32;

// SAFETY: gen_wifi_native_boot.py resolves IO80211CommandGate::runAction and
// verify_wifi_native_wcl.py checks IO80211Controller::postMessage on 26B131.
unsafe extern "C" {
    fn native_CommandGate_runAction(
        gate: Object,
        action: Action,
        context: Object,
        second: Object,
        third: Object,
        fourth: Object,
    ) -> i32;
    fn kpi_IO80211Controller_postMessage(
        controller: Object,
        station: Object,
        kind: u32,
        data: Object,
        count: usize,
        copy: bool,
    );
}

/// # Safety
/// Only run as the action of the synchronous gate call below.
unsafe extern "C" fn queue(_: Object, context: Object, _: Object, _: Object, _: Object) -> i32 {
    // SAFETY: The gate forwards the original stack message while the worker
    // retains both objects and the payload. The post office takes a copy.
    unsafe {
        let message = &*context.cast::<Message<'_>>();
        let data = if message.payload.is_empty() {
            ptr::null_mut()
        } else {
            message.payload.as_ptr().cast_mut().cast()
        };
        kpi_IO80211Controller_postMessage(
            message.target.controller,
            message.target.station,
            message.kind,
            data,
            message.payload.len(),
            true,
        );
    }
    0
}

// The station owns the controller, interface and gate through every post.
// Only the borrowed native entry points construct a Sender.
struct Sender<'a>(&'a Target);

impl Sender<'_> {
    fn send(&self, kind: u32, payload: &[u8]) {
        let mut message = Message {
            target: self.0,
            kind,
            payload,
        };
        // SAFETY: The gate invokes the action synchronously on the owning work loop.
        // A failed gate leaves the message on this stack and the worker continues.
        let result = unsafe {
            native_CommandGate_runAction(
                self.0.gate,
                queue,
                (&raw mut message).cast(),
                ptr::null_mut(),
                ptr::null_mut(),
                ptr::null_mut(),
            )
        };
        if result != 0 {
            // SAFETY: Two unsigned 32-bit values match the hex conversions.
            unsafe {
                pectin_kernel_iokit::log_words(
                    c"[pectin:wifi] native WCL event gate type=0x%x rc=0x%x\n",
                    &[kind.into(), u64::from(result as u32)],
                )
            };
        }
    }
}

/// # Safety
/// Keep the initialized station target and any peer live for the entire
/// event sequence. Supply one of the notice tags declared in apple_wcl.hpp.
// SAFETY: The station thread snapshots the peer and releases its lock before posting.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_notify(
    target: &Target,
    notice: Notice,
    peer: Option<&[u8; 6]>,
    reason: u16,
) {
    // SAFETY: The native worker retains the target and borrowed peer.
    unsafe { notify(target, notice, peer, reason) }
}

/// # Safety
/// Hold the initialized target and optional peer through all synchronous
/// command-gate deliveries. The endpoint lock must be released first.
pub(crate) unsafe fn notify(target: &Target, notice: Notice, peer: Option<&[u8; 6]>, reason: u16) {
    let sender = Sender(target);
    notifications::notify(notice, peer.unwrap_or(&[0; 6]), reason, |kind, bytes| {
        sender.send(kind, bytes)
    });
}

/// # Safety
/// Retain the station target and the initialized measurement until return.
// SAFETY: The worker owns this private snapshot across the synchronous post.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_post_quality(target: &Target, link: &Quality) {
    let mut payload = MaybeUninit::uninit();
    if reports::quality(&mut payload, link) {
        // SAFETY: The encoder initialized the complete fixed-size record.
        Sender(target).send(0x27, unsafe { payload.assume_init_ref() });
    }
}

/// # Safety
/// Retain the station target and any BSS with its byte views. Lend the
/// completion flag and separate event storage exclusively across the post.
// SAFETY: Only the radio worker dispatches a scan or completes a stopped request.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_post_scan(
    target: &Target,
    completed: &mut bool,
    bss: Option<&ScanBss>,
    status: u32,
    storage: &mut [MaybeUninit<u8>; apple::BEACON_HEADER + apple::BEACON_IE_MAX],
) {
    let record = if let Some(bss) = bss {
        // SAFETY: The callback holds this BSS through encoding.
        let Some(record) = (unsafe { bss.as_bss() }) else {
            return;
        };
        Some(record)
    } else {
        None
    };
    let event = apple::scan_event(completed, record.as_ref(), status, storage);
    if event.bytes != 0 {
        // SAFETY: The encoder publishes only the initialized prefix within
        // this buffer. The gate copies it before the worker can reuse storage.
        let payload =
            unsafe { core::slice::from_raw_parts(storage.as_ptr().cast(), event.bytes as usize) };
        Sender(target).send(event.kind, payload);
    }
}
