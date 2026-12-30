//! Decoder session state. The service lends these records only while holding
//! its lock. References are checked twice because an earlier job can fail
//! between accepting its successor and starting it.
#![forbid(unsafe_code)]

use crate::submission::MAX_FRAMES;
use pectin_hevc_registers::MAX_REFS;

// Selector and record values are checked against hevc_uapi.h in service.hpp.
const QUERY: u32 = 32;
const OPEN: u32 = 33;
const SUBMIT: u32 = 34;
const WAIT: u32 = 35;
const CLOSE: u32 = 36;
const CAPS_BYTES: u32 = 32;
const OPEN_BYTES: u32 = 120;
const PENDING: u32 = 0;
const DONE: u32 = 1;
const WAITING: u8 = 1;
const GOOD: u8 = 2;
const FAILED: u8 = 3;
const HISTORY: usize = 16;

#[repr(C)]
pub struct Request {
    inputs: u32,
    input_bytes: u32,
    outputs: u32,
    output_bytes: u32,
    asynchronous: bool,
    scalar_input: bool,
    structure_input: bool,
    input_descriptor: bool,
    scalar_output: bool,
    structure_output: bool,
    output_descriptor: bool,
}

impl Request {
    pub fn valid(&self, selector: u32) -> bool {
        if self.asynchronous || self.output_descriptor {
            return false;
        }
        let shape = (
            self.inputs,
            self.input_bytes,
            self.outputs,
            self.output_bytes,
        );
        match selector {
            QUERY => {
                shape == (0, 0, 0, CAPS_BYTES) && self.structure_output && !self.input_descriptor
            }
            OPEN => {
                shape == (0, OPEN_BYTES, 1, 0)
                    && self.structure_input
                    && self.scalar_output
                    && !self.input_descriptor
            }
            // A submission can use an inline copy or a mapped descriptor.
            // The native source must establish its actual size before validation.
            SUBMIT => {
                self.inputs == 0
                    && self.outputs == 1
                    && self.scalar_output
                    && self.output_bytes == 0
            }
            WAIT => {
                shape == (3, 0, 2, 0)
                    && self.scalar_input
                    && self.scalar_output
                    && !self.input_descriptor
            }
            CLOSE => shape == (1, 0, 0, 0) && self.scalar_input && !self.input_descriptor,
            _ => false,
        }
    }
}

#[repr(C)]
pub struct Picture {
    pub frame: u8,
    pub count: u8,
    pub collocated: u8,
    pub motion: u8,
    pub references: [u8; MAX_REFS],
}

#[repr(C)]
pub struct Frame {
    writer: u64,
    accepted: u8,
    actual: u8,
    accepted_motion: u8,
    actual_motion: u8,
}

#[derive(Clone, Copy, Default)]
#[repr(C)]
pub struct Completion {
    serial: u64,
    state: u32,
    micros: u32,
}

#[repr(C)]
pub struct Progress {
    count: u32,
    history: [Completion; HISTORY],
    frames: [Frame; MAX_FRAMES as usize],
}

impl Progress {
    fn readable(&self, picture: &Picture, queued: bool) -> bool {
        let Some(indices) = picture.references.get(..usize::from(picture.count)) else {
            return false;
        };
        for &index in indices {
            let Some(frame) = self.frames.get(usize::from(index)) else {
                return false;
            };
            if queued {
                if !matches!(frame.accepted, WAITING | GOOD) {
                    return false;
                }
            } else if frame.actual != GOOD {
                return false;
            }
        }
        if picture.collocated == 0xff {
            return true;
        }
        let Some(frame) = self.frames.get(usize::from(picture.collocated)) else {
            return false;
        };
        if queued {
            frame.accepted_motion != 0
        } else {
            frame.actual_motion != 0
        }
    }

    pub fn enqueue(&mut self, picture: &Picture, serial: u64) -> bool {
        if !self.readable(picture, true) {
            return false;
        }
        let Some(frame) = self.frames.get_mut(usize::from(picture.frame)) else {
            return false;
        };
        frame.writer = serial;
        frame.accepted = WAITING;
        frame.accepted_motion = picture.motion;
        self.history[self.count as usize % HISTORY] = Completion {
            serial,
            state: PENDING,
            micros: 0,
        };
        self.count = self.count.wrapping_add(1);
        true
    }

    pub fn begin(&mut self, picture: &Picture) -> bool {
        if !self.readable(picture, false) {
            return false;
        }
        let Some(frame) = self.frames.get_mut(usize::from(picture.frame)) else {
            return false;
        };
        frame.actual = WAITING;
        frame.actual_motion = 0;
        true
    }

    pub fn finish(&mut self, picture: &Picture, result: Completion) {
        for entry in &mut self.history {
            if entry.serial == result.serial {
                *entry = result;
            }
        }
        if let Some(frame) = self.frames.get_mut(usize::from(picture.frame)) {
            frame.actual = if result.state == DONE { GOOD } else { FAILED };
            frame.actual_motion = if result.state == DONE {
                picture.motion
            } else {
                0
            };
            // A newer queued writer may already own this frame's accepted state.
            if frame.writer == result.serial {
                frame.accepted = frame.actual;
            }
        }
    }

    pub fn completion(&self, serial: u64) -> Completion {
        // Zero is the caller's missing-record sentinel, including after wrap.
        if serial == 0 {
            return Completion::default();
        }
        self.history
            .iter()
            .rfind(|entry| entry.serial == serial)
            .copied()
            .unwrap_or_default()
    }
}

const _: () = {
    use core::mem::{align_of, offset_of, size_of};
    assert!(size_of::<Request>() == 24 && align_of::<Request>() == 4);
    assert!(offset_of!(Request, inputs) == 0 && offset_of!(Request, input_bytes) == 4);
    assert!(offset_of!(Request, outputs) == 8 && offset_of!(Request, output_bytes) == 12);
    assert!(offset_of!(Request, asynchronous) == 16 && offset_of!(Request, scalar_input) == 17);
    assert!(
        offset_of!(Request, structure_input) == 18 && offset_of!(Request, input_descriptor) == 19
    );
    assert!(
        offset_of!(Request, scalar_output) == 20 && offset_of!(Request, structure_output) == 21
    );
    assert!(offset_of!(Request, output_descriptor) == 22);
    assert!(size_of::<Picture>() == 20 && align_of::<Picture>() == 1);
    assert!(offset_of!(Picture, frame) == 0 && offset_of!(Picture, count) == 1);
    assert!(offset_of!(Picture, collocated) == 2 && offset_of!(Picture, motion) == 3);
    assert!(offset_of!(Picture, references) == 4);
    assert!(size_of::<Frame>() == 16 && align_of::<Frame>() == 8);
    assert!(offset_of!(Frame, writer) == 0 && offset_of!(Frame, accepted) == 8);
    assert!(offset_of!(Frame, actual) == 9 && offset_of!(Frame, accepted_motion) == 10);
    assert!(offset_of!(Frame, actual_motion) == 11);
    assert!(size_of::<Completion>() == 16 && align_of::<Completion>() == 8);
    assert!(offset_of!(Completion, serial) == 0 && offset_of!(Completion, state) == 8);
    assert!(offset_of!(Completion, micros) == 12);
    assert!(size_of::<Progress>() == 584 && align_of::<Progress>() == 8);
    assert!(offset_of!(Progress, count) == 0 && offset_of!(Progress, history) == 8);
    assert!(offset_of!(Progress, frames) == 264);
};
