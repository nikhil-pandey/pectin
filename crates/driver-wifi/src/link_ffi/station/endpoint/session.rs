//! Synchronous native station receive and pending replies from
//! drivers/wifi/wifi_native_boot.cpp at d7e0f1ed.
use super::super::keys;
use super::telemetry::Activity;
use super::{Active, Endpoint, Worker};
use crate::link::Tx;
use crate::skywalk_ffi::{self, Service};
use crate::station::write_field;
use crate::wpa2::{Action, Response, Supplicant};
use crate::wpa2_auth::Block;
use core::cell::{Cell, UnsafeCell};
use core::mem::{MaybeUninit, offset_of};
use core::sync::atomic::Ordering;
use pectin_kernel_iokit::log_words;

// The platform supplies pectin::aes::aes128_decrypt_block from
// kernel/runtime/aes_accel.cpp. The station owns no AES implementation.
type Decrypt = unsafe extern "C" fn(*const u8, *const u8, *mut u8) -> bool;

#[repr(C)]
struct Pending {
    active: bool,
    frame: [u8; 370],
    len: usize,
    action: Action,
    tk: Block,
    gtk: Block,
    rsc: [u8; 6],
    gtk_index: u8,
    have_gtk: bool,
    attempts: u32,
}

// Station callbacks and radio commands run synchronously on one thread.
// A firmware command can deliver another frame, so no mutable borrow of
// the supplicant or pending reply may remain live across a command.
#[repr(C)]
pub(in crate::link_ffi::station) struct Session {
    wpa2: UnsafeCell<Supplicant>,
    pending: UnsafeCell<Pending>,
    last_join: UnsafeCell<[u8; crate::apple::JOIN_BYTES]>,
    have_last_join: Cell<bool>,
    join_retry_pending: Cell<bool>,
    join_retries: Cell<u8>,
    pub(in crate::link_ffi::station) roam_pending: Cell<bool>,
    activity: Activity,
    pub(super) endpoint: Endpoint,
    pub(super) service: Service,
    decrypt: Decrypt,
}

const _: () = {
    assert!(Tx::Sent as u8 == 0 && Tx::Blocked as u8 == 1 && Tx::Failed as u8 == 2);
    assert!(size_of::<Pending>() == 432 && align_of::<Pending>() == 8);
    assert!(offset_of!(Pending, active) == 0 && offset_of!(Pending, frame) == 1);
    assert!(offset_of!(Pending, len) == 376 && offset_of!(Pending, action) == 384);
    assert!(offset_of!(Pending, tk) == 385 && offset_of!(Pending, gtk) == 401);
    assert!(offset_of!(Pending, rsc) == 417 && offset_of!(Pending, gtk_index) == 423);
    assert!(offset_of!(Pending, have_gtk) == 424 && offset_of!(Pending, attempts) == 428);
    assert!(size_of::<Session>() == 20712 && align_of::<Session>() == 8);
    assert!(offset_of!(Session, wpa2) == 0 && offset_of!(Session, pending) == 448);
    assert!(offset_of!(Session, last_join) == 880 && offset_of!(Session, have_last_join) == 2668);
    assert!(
        offset_of!(Session, join_retry_pending) == 2669
            && offset_of!(Session, join_retries) == 2670
    );
    assert!(offset_of!(Session, roam_pending) == 2671 && offset_of!(Session, activity) == 2672);
    assert!(offset_of!(Session, endpoint) == 2720 && offset_of!(Session, service) == 20664);
    assert!(offset_of!(Session, decrypt) == 20704);
};

// SAFETY: The caller owns a full writable pending reply or response.
// Both admit all-zero initialization, including the None action.
unsafe fn erase<T>(record: *mut T) {
    for index in 0..size_of::<T>() {
        // SAFETY: Write the complete object, including any padding,
        // without reading uninitialized bytes or eliding the final wipe.
        unsafe { record.cast::<u8>().add(index).write_volatile(0) };
    }
}

impl Session {
    fn clear_reply(&self) {
        // SAFETY: The worker has finished every use of the previous reply.
        unsafe { erase(self.pending.get()) }
    }

    // Copy only the fields needed by a later retry. The original response
    // never borrows a receive buffer and is wiped before another command.
    fn queue(&self, response: &Response) -> bool {
        match response.action {
            Action::SendM2 | Action::InstallPtkGtkAndSendM4 | Action::InstallGtkAndSendG2 => {}
            Action::MicMismatch => {
                // SAFETY: Literal diagnostic with no substitutions.
                unsafe {
                    log_words(
                        c"[pectin:wifi] native WPA2 EAPOL MIC mismatch (wrong password?)\n",
                        &[],
                    )
                };
                return false;
            }
            Action::None => return false,
        }
        self.clear_reply();
        let Some(frame) = response.reply.get(..response.len) else {
            return false;
        };
        // SAFETY: Only this synchronous step accesses the new pending slot.
        let pending = unsafe { &mut *self.pending.get() };
        pending.active = true;
        write_field(&mut pending.frame, frame);
        pending.len = frame.len();
        pending.action = response.action;
        write_field(&mut pending.tk, &response.tk);
        write_field(&mut pending.gtk, &response.gtk);
        write_field(&mut pending.rsc, &response.rsc);
        pending.gtk_index = response.gtk_index;
        pending.have_gtk = response.have_gtk;
        true
    }

    fn respond(&self, prepare: impl FnOnce(&mut Supplicant, &mut Response)) -> bool {
        let mut slot = MaybeUninit::<Response>::zeroed();
        // SAFETY: Zero is a valid None action, boolean and integer.
        // Both this scratch slot and the station state are exclusive
        // through the existing supplicant operation. No radio I/O occurs.
        let response = unsafe { slot.assume_init_mut() };
        response.gtk_index = 1;
        // SAFETY: No other station operation can run until prepare returns.
        prepare(unsafe { &mut *self.wpa2.get() }, response);
        let queued = self.queue(response);
        // SAFETY: The pending slot now owns every byte needed for retries.
        unsafe { erase(slot.as_mut_ptr()) };
        queued
    }

    pub(in crate::link_ffi::station) fn receive(
        &self,
        phase: u8,
        frame: &[u8],
        eapol: bool,
    ) -> bool {
        // SAFETY: Only the worker reads the armed bit while dispatching.
        if eapol && unsafe { (*self.wpa2.get()).armed } {
            return self.respond(|supplicant, out| {
                let mut block = |key: &Block, input: &Block, result: &mut Block| {
                    // SAFETY: The platform reads two full blocks and writes
                    // a separate result synchronously. No pointer escapes.
                    unsafe { (self.decrypt)(key.as_ptr(), input.as_ptr(), result.as_mut_ptr()) }
                };
                supplicant.receive(frame, &mut block, out);
            });
        }
        if phase != 3 && !(phase == 2 && eapol) {
            return false;
        }
        let fields = self.endpoint.0.get();
        // SAFETY: Registration installs both pointers before the worker
        // runs. They remain stable until all packet delivery has stopped.
        let (pool, queue) = unsafe { ((*fields).pool, (*fields).rx) };
        if pool.is_null() || queue.is_null() {
            return false;
        }
        // SAFETY: The worker owns the live pool, completion queue and
        // borrowed input until Skywalk takes ownership or the copy fails.
        let ok = unsafe { skywalk_ffi::receive(pool, queue, frame) };
        if ok {
            let received = self.activity.rx.get().wrapping_add(1);
            self.activity.rx.set(received);
            // SAFETY: The registry reads this individual counter atomically.
            // No other station state is published by the counter store.
            unsafe { (*fields).rx_packets.store(received, Ordering::Relaxed) }
        }
        if eapol {
            // SAFETY: A size_t followed by an unsigned boolean.
            unsafe {
                log_words(
                    c"[pectin:wifi] native EAPOL RX bytes=%zu enqueued=%u\n",
                    &[frame.len() as u64, ok.into()],
                )
            }
        }
        false
    }

    fn install_group(&self, active: &mut Active<'_>) -> bool {
        // SAFETY: Copy the current fields before the command can dispatch
        // another event and replace the pending reply.
        let (index, mut key, mut sequence) = unsafe {
            let pending = &*self.pending.get();
            (pending.gtk_index, pending.gtk, pending.rsc)
        };
        let ok = active.install_key(false, index.into(), Some(&key), Some(&sequence));
        crate::wipe::bytes(&mut key);
        crate::wipe::bytes(&mut sequence);
        ok
    }

    pub(in crate::link_ffi::station) fn flush(&self, active: &mut Active<'_>) {
        let (tx, action) = {
            // SAFETY: SDPCM send only writes the FIFO. No command, receive
            // or callback can change the pending slot during this send.
            let pending = unsafe { &mut *self.pending.get() };
            if !pending.active {
                return;
            }
            let phase = active.events().phase;
            // The queue checked this bound when storing the response.
            let Some(frame) = pending.frame.get(..pending.len) else {
                return;
            };
            let tx = active.transport().send(phase, frame, 0);
            if matches!(tx, Tx::Blocked) {
                pending.attempts = pending.attempts.wrapping_add(1);
                if pending.attempts < 100 {
                    return;
                }
            }
            (tx, pending.action)
        };
        match action {
            Action::SendM2 => {
                // SAFETY: No command has intervened. The status, length
                // and retry count match the original promoted log fields.
                unsafe {
                    let pending = &*self.pending.get();
                    log_words(
                        c"[pectin:wifi] native WPA2 M1->M2 tx=%u bytes=%zu attempts=%u\n",
                        &[tx as u64, pending.len as u64, pending.attempts.into()],
                    );
                }
            }
            Action::InstallPtkGtkAndSendM4 if matches!(tx, Tx::Sent) => {
                // SAFETY: Copy before dispatch, as in install_group.
                let mut key = unsafe { (*self.pending.get()).tk };
                let ptk_ok = active.install_key(true, 0, Some(&key), None);
                crate::wipe::bytes(&mut key);
                // SAFETY: Re-read the pending flag after synchronous events.
                let gtk_ok =
                    !unsafe { (*self.pending.get()).have_gtk } || self.install_group(active);
                let authorized = ptk_ok && gtk_ok && keys::authorize(active.events());
                // SAFETY: Five promoted unsigned values. The index is read
                // after all commands, with no mutable pending borrow live.
                unsafe {
                    log_words(
                        c"[pectin:wifi] native WPA2 M3->M4 tx=%u ptk=%u gtk=%u(idx=%u) auth=%u\n",
                        &[
                            tx as u64,
                            ptk_ok.into(),
                            gtk_ok.into(),
                            (*self.pending.get()).gtk_index.into(),
                            authorized.into(),
                        ],
                    );
                }
            }
            Action::InstallGtkAndSendG2 => {
                let ok = matches!(tx, Tx::Sent) && self.install_group(active);
                // SAFETY: Three promoted unsigned values after any command.
                unsafe {
                    log_words(
                        c"[pectin:wifi] native WPA2 G1->G2 tx=%u gtk=%u(idx=%u)\n",
                        &[tx as u64, ok.into(), (*self.pending.get()).gtk_index.into()],
                    );
                }
            }
            _ => {}
        }
        self.clear_reply();
    }
}

// SAFETY: The native worker owns its pinned session while polling retries.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_flush_reply(worker: Worker, session: &Session) {
    session.flush(&mut Active::new(&worker));
}

// SAFETY: The worker owns its pinned session, including association data.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_confirm_assoc(worker: Worker, session: &Session) {
    let mut active = Active::new(&worker);
    let mut ies = [0; 512];
    // Repeat the RSN element the firmware actually sent to the router.
    let Some((rsn, _)) = active.association(&mut ies) else {
        // SAFETY: Literal diagnostic with no substitutions.
        unsafe {
            log_words(
                c"[pectin:wifi] native WPA2 association RSNE unavailable\n",
                &[],
            )
        };
        return;
    };
    if session.respond(|state, out| state.set_association(rsn, out)) {
        session.flush(&mut active);
    }
}
