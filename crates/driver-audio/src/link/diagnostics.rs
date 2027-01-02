// SPDX-License-Identifier: MIT
//! Paired log delivery from drivers/audio/hdmi_audio_bcm2712.cpp and
//! platform/bcm2712/uart_log.hpp at e2cc3ae1.
#![forbid(unsafe_code)]

use super::{Registers, dma};
use core::ffi::CStr;

/// Each shape selects the original arguments to the native logger templates.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Shape {
    Word = 1,
    Pair = 2,
    Stream = 6,
    Channel = 8,
}

// The native callback receives a pointer without a length. Constrain the
// number of initialized words for each template at the construction site.
#[derive(Clone, Copy)]
enum Arguments<'a> {
    Word(&'a [u32; 1]),
    Pair(&'a [u32; 2]),
    Stream(&'a [u32; 6]),
    Channel(&'a [u32; 8]),
}

/// Only this module pairs fixed formats with their typed argument lists.
#[derive(Clone, Copy)]
pub struct Message<'a> {
    format: &'static CStr,
    arguments: Arguments<'a>,
}

impl<'a> Message<'a> {
    pub fn parts(self) -> (&'static CStr, Shape, &'a [u32]) {
        match self.arguments {
            Arguments::Word(words) => (self.format, Shape::Word, words),
            Arguments::Pair(words) => (self.format, Shape::Pair, words),
            Arguments::Stream(words) => (self.format, Shape::Stream, words),
            Arguments::Channel(words) => (self.format, Shape::Channel, words),
        }
    }
}

fn send(io: &impl Registers, format: &'static CStr, arguments: Arguments<'_>) {
    let message = Message { format, arguments };
    io.log(false, message);
    io.log(true, message);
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
