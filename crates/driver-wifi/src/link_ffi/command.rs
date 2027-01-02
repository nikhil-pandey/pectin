//! Synchronous BCDC transactions from cyw43455_link.cpp at e696f017.

use super::{Active, Port, TX, Transport, Worker};
use crate::control::Header;
use crate::link_command::Command;
use crate::station_ffi::ByteView;
use core::ffi::{CStr, c_char};
use core::mem::MaybeUninit;
use core::slice;
#[cfg(target_os = "none")]
use pectin_kernel_iokit::log_words;

/// The channel-info query uses the same four bytes for selector and reply.
/// Borrow the input only during packing, and the output only after a match.
struct Buffers {
    input: ByteView,
    output: *mut MaybeUninit<u8>,
    read_bytes: *mut u32,
}

impl Buffers {
    fn send(&self, transport: &mut Transport, command: &Command<'_>, request: u16) -> bool {
        if transport.tx.is_null() {
            return false;
        }
        // SAFETY: The caller lends exactly the set payload or query selector.
        // The command allocation is separate and owned by this worker.
        let Some(input) = (unsafe { self.input.as_slice() }) else {
            return false;
        };
        // SAFETY: ready allocated TX bytes, and packing precedes delivery.
        let buffer = unsafe { slice::from_raw_parts_mut(transport.tx, TX) };
        let Some(padded) = command.prepare(buffer, transport.flow.sequence, request, input) else {
            return false;
        };
        let Some(frame) = buffer.get_mut(..padded) else {
            return false;
        };
        // SAFETY: Successful preparation wrote the entire padded transfer.
        let frame = unsafe { frame.assume_init_mut() };
        let written = transport.split().1.write_frame(frame);
        if command.erase_after_write() {
            crate::wipe::bytes(frame);
        }
        if written {
            transport.flow.sequence = transport.flow.sequence.wrapping_add(1);
        }
        written
    }

    fn complete(
        &self,
        transport: &mut Transport,
        command: &Command<'_>,
        request: u16,
        header: Header,
    ) -> bool {
        // SAFETY: receive completed the entire control frame. Dispatch
        // ignores this channel, so its header and bytes still correspond.
        let frame = unsafe { slice::from_raw_parts(transport.rx.cast::<u8>(), header.size.into()) };
        let Some(message) = frame.get(header.offset as usize..) else {
            return false;
        };
        if !command.accepted(message, request, &mut transport.firmware_status) {
            #[cfg(target_os = "none")]
            // SAFETY: The label remains NUL-terminated through this call.
            // Its address is followed by three initialized unsigned words.
            unsafe {
                log_words(
                    c"[pectin:wifi] BCDC response rejected (%s cmd=%u id=%u status=%08x)\n",
                    &[
                        command.name.unwrap_or(c"WLC").as_ptr() as u64,
                        command.code.into(),
                        request.into(),
                        transport.firmware_status.into(),
                    ],
                )
            }
            return false;
        }
        if command.set {
            return true;
        }
        let output = if command.bytes == 0 {
            &mut []
        } else {
            // SAFETY: The native get destination is writable for the declared
            // capacity. Any borrow of an overlapping selector ended on send.
            unsafe { slice::from_raw_parts_mut(self.output, command.bytes) }
        };
        let Some(count) = command.copy_reply(message, output) else {
            return false;
        };
        if !self.read_bytes.is_null() {
            // SAFETY: The caller supplied a disjoint output word.
            unsafe { self.read_bytes.write(count) };
        }
        true
    }
}

impl Active<'_> {
    fn exchange(&mut self, command: &Command<'_>, buffers: &Buffers) -> bool {
        let transport = self.transport();
        transport.firmware_status = 0;
        let start = transport.split().1.now_us();
        let request = transport.request.wrapping_add(1);
        transport.request = request;
        let mut sent = false;
        loop {
            let Some(signals) = self.poll() else {
                return false;
            };
            if self.transport().mailbox.drain {
                let Some(header) = self.receive() else {
                    #[cfg(target_os = "none")]
                    // SAFETY: The sole argument is a live NUL-terminated label.
                    unsafe {
                        log_words(
                            c"[pectin:wifi] invalid SDPCM receive frame (%s)\n",
                            &[command.name.unwrap_or(c"WLC").as_ptr() as u64],
                        )
                    }
                    return false;
                };
                self.transport().mailbox.drain = header.size != 0;
                if header.size != 0 && header.channel == 0 && sent {
                    return buffers.complete(self.transport(), command, request, header);
                }
            }
            let transport = self.transport();
            let credit = transport.flow.credit.wrapping_sub(transport.flow.sequence);
            if !sent && credit != 0 && credit < 0x80 && signals & (1 << 4) == 0 {
                if !buffers.send(transport, command, request) {
                    return false;
                }
                sent = true;
            }
            let (mailbox, mut bus) = transport.split();
            if !mailbox.drain {
                bus.sleep_ms(1);
            }
            if bus.now_us().wrapping_sub(start) >= 300_000 {
                #[cfg(target_os = "none")]
                // SAFETY: The live string address is followed by three
                // initialized unsigned words for command, ID and sent.
                unsafe {
                    log_words(
                        c"[pectin:wifi] BCDC timeout (%s cmd=%u id=%u sent=%u)\n",
                        &[
                            command.name.unwrap_or(c"WLC").as_ptr() as u64,
                            command.code.into(),
                            request.into(),
                            sent.into(),
                        ],
                    )
                }
                return false;
            }
        }
    }
}

// SAFETY: ControlLink::exchange lends its initialized worker exclusively.
// Each set owns a readable payload. A get supplies a writable destination,
// an optional initialized selector and an optional disjoint length word.
// The class and command inputs stay live across synchronous dispatch.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_wifi_link_exchange(
    worker: Worker,
    code: u32,
    set: bool,
    name: *const c_char,
    data: *mut u8,
    bytes: u32,
    allow_short: bool,
    selector: ByteView,
    read_bytes: *mut u32,
) -> bool {
    let name = if name.is_null() {
        None
    } else {
        // SAFETY: Every named command provides a NUL-terminated iovar.
        Some(unsafe { CStr::from_ptr(name) })
    };
    let command = Command {
        code,
        name,
        set,
        bytes: bytes as usize,
        allow_short,
    };
    if !command.fits(selector.count) || (bytes != 0 && data.is_null()) {
        return false;
    }
    let buffers = Buffers {
        input: if set {
            ByteView::new(data, bytes as usize)
        } else {
            selector
        },
        output: data.cast(),
        read_bytes,
    };
    Active(&worker).exchange(&command, &buffers)
}

impl Active<'_> {
    pub(super) fn get(&mut self, name: &CStr, output: &mut [u8]) -> bool {
        self.query(262, Some(name), output, false, &[]).is_some()
    }

    pub(super) fn query(
        &mut self,
        code: u32,
        name: Option<&CStr>,
        output: &mut [u8],
        allow_short: bool,
        selector: &[u8],
    ) -> Option<usize> {
        let command = Command {
            code,
            name,
            set: false,
            bytes: output.len(),
            allow_short,
        };
        let mut count = 0;
        let buffers = Buffers {
            input: selector.into(),
            output: output.as_mut_ptr().cast(),
            read_bytes: &mut count,
        };
        if !command.fits(selector.len()) || !self.exchange(&command, &buffers) {
            return None;
        }
        Some(count as usize)
    }

    pub(super) fn set(&mut self, code: u32, name: Option<&CStr>, input: &[u8]) -> bool {
        let command = Command {
            code,
            name,
            set: true,
            bytes: input.len(),
            allow_short: false,
        };
        let buffers = Buffers {
            input: input.into(),
            output: core::ptr::null_mut(),
            read_bytes: core::ptr::null_mut(),
        };
        command.fits(0) && self.exchange(&command, &buffers)
    }

    pub(super) fn iovar(&mut self, name: &CStr, input: &[u8]) -> bool {
        self.set(263, Some(name), input)
    }
}
