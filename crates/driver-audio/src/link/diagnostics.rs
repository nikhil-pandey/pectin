// SPDX-License-Identifier: MIT
//! Paired log delivery from drivers/audio/hdmi_audio_bcm2712.cpp and
//! platform/bcm2712/uart_log.hpp at e2cc3ae1. Start and finish at 1a768668.
#![forbid(unsafe_code)]

use super::dma::Start;
use super::session::{Finish, Report, Request, Session};
use super::{Registers, dma};
use core::ffi::CStr;

/// Keep the original argument types visible to the hosted diagnostic checks.
#[cfg(not(target_os = "none"))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Shape {
    Plain = 0,
    Word = 1,
    Pair = 2,
    Triple = 3,
    Pcm = 4,
    Started = 5,
    Stream = 6,
    Text = 7,
    Channel = 8,
}

// Constrain each fixed format to the original number and width of arguments.
#[derive(Clone, Copy)]
enum Arguments<'a> {
    Plain,
    Word(&'a [u32; 1]),
    Pair(&'a [u32; 2]),
    Triple(&'a [u32; 3]),
    Pcm(&'a [u32; 3]),
    Started(&'a [u32; 5]),
    Text(&'a [u32; 1], &'static CStr),
    Stream(&'a [u32; 6]),
    Channel(&'a [u32; 8]),
}

/// Only this module pairs fixed formats with their typed argument lists.
#[derive(Clone, Copy)]
pub struct Message<'a> {
    format: &'static CStr,
    arguments: Arguments<'a>,
}

#[cfg(target_os = "none")]
impl Message<'_> {
    /// Pack the Darwin variadic words as in hdmi_audio_bcm2712.cpp at
    /// 6be6e51c, including the explicit channel and depth byte casts.
    pub fn emit(self, log: impl FnOnce(&CStr, &[u64])) {
        let send = |words: &[u64]| log(self.format, words);
        match self.arguments {
            Arguments::Plain => send(&[]),
            Arguments::Word(values) => send(&values.map(u64::from)),
            Arguments::Pair(values) => send(&values.map(u64::from)),
            Arguments::Triple(values) => send(&values.map(u64::from)),
            Arguments::Pcm(&[hz, channels, depth]) => {
                send(&[hz.into(), (channels as u8).into(), (depth as u8).into()])
            }
            Arguments::Started(&[port, hz, channels, depth, tmds]) => send(&[
                port.into(),
                hz.into(),
                (channels as u8).into(),
                (depth as u8).into(),
                tmds.into(),
            ]),
            Arguments::Text(&[port], text) => send(&[port.into(), text.as_ptr() as u64]),
            // Widen directly on the stack. Mapping either array by value
            // pulls in a freestanding memcpy that clobbers XNU's x18.
            Arguments::Stream(&[port, control, threshold, format, divider, packets]) => send(&[
                port.into(),
                control.into(),
                threshold.into(),
                format.into(),
                divider.into(),
                packets.into(),
            ]),
            Arguments::Channel(&[cs, cb, debug, ti, source, source_info, length, next]) => send(&[
                cs.into(),
                cb.into(),
                debug.into(),
                ti.into(),
                source.into(),
                source_info.into(),
                length.into(),
                next.into(),
            ]),
        }
    }
}

#[cfg(not(target_os = "none"))]
impl<'a> Message<'a> {
    pub fn parts(self) -> (&'static CStr, Shape, &'a [u32]) {
        match self.arguments {
            Arguments::Plain => (self.format, Shape::Plain, &[]),
            Arguments::Word(words) => (self.format, Shape::Word, words),
            Arguments::Pair(words) => (self.format, Shape::Pair, words),
            Arguments::Triple(words) => (self.format, Shape::Triple, words),
            Arguments::Pcm(words) => (self.format, Shape::Pcm, words),
            Arguments::Started(words) => (self.format, Shape::Started, words),
            Arguments::Text(words, _) => (self.format, Shape::Text, words),
            Arguments::Stream(words) => (self.format, Shape::Stream, words),
            Arguments::Channel(words) => (self.format, Shape::Channel, words),
        }
    }

    pub fn text(self) -> Option<&'static CStr> {
        match self.arguments {
            Arguments::Text(_, text) => Some(text),
            _ => None,
        }
    }
}

fn send(io: &impl Registers, format: &'static CStr, arguments: Arguments<'_>) {
    let message = Message { format, arguments };
    io.log(false, message);
    io.log(true, message);
}

pub fn override_request(io: &impl Registers, port: u32, firmware: u32, dreq: u32) {
    // Unlike stream diagnostics, this boot message goes only to IOLog.
    io.log(
        false,
        Message {
            format: c"[pectin:audio] HDMI%u BCM2712 D0 silicon overriding C0 FDT DREQ %u -> %u\n",
            arguments: Arguments::Triple(&[port, firmware, dreq]),
        },
    );
}

pub fn restore_timeout(io: &impl Registers, status: u32) {
    send(
        io,
        c"[pectin:audio] firmware audio InfoFrame restore timed out, status=0x%08x\n",
        Arguments::Word(&[status]),
    );
}

pub fn mai_busy(io: &impl Registers, control: u32) {
    send(
        io,
        c"[pectin:audio] start rejected: HDMI%u MAI already enabled, CTL=0x%08x\n",
        Arguments::Pair(&[io.port(), control]),
    );
}

pub fn fault(io: &impl Registers, active: bool, running: impl Fn() -> u32) {
    let mut channel = [0; 8];
    let stream = dma::diagnostics(io, active, &running, &mut channel);
    let channel_format = c"[pectin:audio] DMA10 fault CS=%08x CB=%08x DEBUG=%08x TI=%08x SRC=%08x SRCI=%08x LEN=%08x NEXT=%08x\n";
    send(io, channel_format, Arguments::Channel(&channel));
    // Logging may take long enough for a hot-plug notification. The stream
    // belongs to this link only if it is still current after both outputs.
    if let Some([control, threshold, format, divider, packets]) = stream
        && io.generation() == running()
    {
        let stream_format = c"[pectin:audio] HDMI%u fault MAI_CTL=%08x THR=%08x FMT=%08x SMP=%08x PACKET_STATUS=%08x\n";
        let words = [io.port(), control, threshold, format, divider, packets];
        send(io, stream_format, Arguments::Stream(&words));
    }
}

pub fn start(
    io: &impl Registers,
    session: &Session,
    request: &Request,
    started: &Start,
    report: &Report,
) {
    let format = request.format;
    let fault = &report.fault;
    match started {
        Start::Blocked => send(
            io,
            c"[pectin:audio] start rejected: owned=%u dma_stuck=%u ring=%u\n",
            Arguments::Triple(&[
                u32::from(session.owned),
                u32::from(session.dma_stuck),
                u32::from(request.ring_valid),
            ]),
        ),
        Start::Sink => send(
            io,
            c"[pectin:audio] start rejected: HDMI%u sink state=0x%x\n",
            Arguments::Pair(&[io.port(), request.state]),
        ),
        Start::Inactive => send(
            io,
            c"[pectin:audio] start rejected: inactive HDMI%u link, HPD=0x%08x SCHED=0x%08x\n",
            Arguments::Triple(&[io.port(), report.hotplug, report.scheduler]),
        ),
        Start::Busy => send(
            io,
            c"[pectin:audio] start rejected: DMA10 busy or faulted, CS=0x%08x CB=0x%08x DEBUG=0x%08x\n",
            Arguments::Triple(&[fault.cs, fault.cb, fault.debug]),
        ),
        Start::PacketsDisabled => send(
            io,
            c"[pectin:audio] start rejected: HDMI%u packet RAM disabled\n",
            Arguments::Word(&[io.port()]),
        ),
        Start::Unavailable => send(
            io,
            c"[pectin:audio] start rejected: PCM %u Hz %u ch %u bit unavailable\n",
            Arguments::Pcm(&[format.hz, u32::from(format.channels), u32::from(format.bits)]),
        ),
        Start::Clock => send(
            io,
            c"[pectin:audio] start rejected: invalid HDMI%u clock for audio\n",
            Arguments::Word(&[io.port()]),
        ),
        Start::LinkChanged => send(
            io,
            c"[pectin:audio] start rejected: HDMI%u link or clock changed during probe\n",
            Arguments::Word(&[io.port()]),
        ),
        Start::Active => send(
            io,
            c"[pectin:audio] HDMI%u DMA channel 10 started, PCM=%u Hz %u ch %u bit TMDS=%u Hz\n",
            Arguments::Started(&[
                io.port(),
                format.hz,
                u32::from(format.channels),
                u32::from(format.bits),
                report.tmds,
            ]),
        ),
        Start::BeforeMai | Start::BeforeDma => {
            let stage = if matches!(started, Start::BeforeDma) { c"DMA" } else { c"MAI setup" };
            send(
                io,
                c"[pectin:audio] start rejected: HDMI%u link or clock changed before %s\n",
                Arguments::Text(&[io.port()], stage),
            );
        }
        Start::Timeout => send(
            io,
            c"[pectin:audio] start rejected: DMA10 did not start, CS=0x%08x CB=0x%08x DEBUG=0x%08x\n",
            Arguments::Triple(&[fault.cs, fault.cb, fault.debug]),
        ),
        Start::Cancelled => (),
    }
}

pub fn finish(io: &impl Registers, result: &Finish) {
    match result {
        Finish::Pinned => send(
            io,
            c"[pectin:audio] DMA stop failed, keeping ring pinned\n",
            Arguments::Plain,
        ),
        Finish::Pending => send(
            io,
            c"[pectin:audio] transport stopped, packet return pending\n",
            Arguments::Plain,
        ),
        Finish::Complete | Finish::Failed => (),
    }
}

pub fn invalidate(io: &impl Registers, state: &core::sync::atomic::AtomicU32) {
    crate::generation::invalidate(
        state,
        || io.port(),
        |uart, format, port| {
            io.log(
                uart,
                Message {
                    format,
                    arguments: Arguments::Word(&[port]),
                },
            );
        },
    );
}

pub fn reconnected(io: &impl Registers, same: bool) {
    let reason = if same {
        c"reconnected with the same EDID"
    } else {
        c"hot-plugged with new EDID"
    };
    send(
        io,
        c"[pectin:audio] HDMI%u %s\n",
        Arguments::Text(&[io.port()], reason),
    );
}
