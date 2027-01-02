//! Decoder sequences from tests/hevc/decoder_parity.c at 88080788.
//! Check the same fields and FIFO prefix after every operation, including
//! refusals, output pops, releases and explicit resynchronization.

mod contexts;
mod fifo;
mod samples;

use crate::types::{Config, Decoder, Frame, MAX_SLOTS, Output, Picture, Status, Vui};
use crate::{Fifo, starts_picture};
use core::ffi::CStr;
use core::mem::MaybeUninit;
use fifo::Kind::{self, Bidirectional, Intra, Predicted, Tiles, Wavefront};
use samples::sample;
use std::boxed::Box;
use std::vec::Vec;

// Preserve the old Rust status table independently of the former header entries.
fn status_text(status: u32) -> &'static CStr {
    const TEXT: &[&CStr] = &[
        c"OK: accepted",
        c"SKIPPED: not decoded by rule: RASL after a random access point, other layer, or NAL without effect",
        c"E_ARGUMENT: caller error",
        c"E_STATE: call or NAL out of sequence",
        c"E_SYNTAX: truncated or malformed header, or value outside the standard",
        c"E_NEED_IRAP: waiting for a random access picture",
        c"E_NO_PARAMETER_SET: SPS or PPS not received",
        c"E_PARAMETER_CHANGE: SPS changed inside a coded video sequence",
        c"E_PROFILE: not Main, Main 10 or Main Still Picture",
        c"E_LEVEL: level above the configured limit",
        c"E_CHROMA: not 4:2:0",
        c"E_BIT_DEPTH: not 8/8 or 10/10 bit",
        c"E_SIZE: picture size outside the decoder range",
        c"E_CTB_SIZE: coding tree block smaller than 16",
        c"E_EXTENSION: range, 3D or screen content extension",
        c"E_TILES_AND_WPP: tiles together with wavefront",
        c"E_TILE_COUNT: more than 20x22 tiles",
        c"E_PARTITION: slice, tile or wavefront partition breaks the standard",
        c"E_SEGMENT_COUNT: more than 600 slice segments",
        c"E_SLICE_MISMATCH: slices of one picture disagree",
        c"E_MISSING_REFERENCE: a picture needed for prediction is absent",
        c"E_NO_MOTION: collocated picture has no stored motion vectors",
        c"E_NO_SLOT: no free frame slot: release one and send the NAL again",
        c"E_FIFO_FULL: command buffer too small",
        c"E_ADDRESS: buffer misaligned, out of range, too small or overlapping",
    ];
    TEXT.get(status as usize)
        .copied()
        .unwrap_or(c"unknown status")
}

fn check_statuses() {
    use Status::*;
    // The driver-only E_ADDRESS follows the decoder statuses.
    for (code, status) in [
        Ok,
        Skipped,
        Argument,
        State,
        Syntax,
        NeedIrap,
        NoParameterSet,
        ParameterChange,
        Profile,
        Level,
        Chroma,
        BitDepth,
        Size,
        CtbSize,
        Extension,
        TilesAndWpp,
        TileCount,
        Partition,
        SegmentCount,
        SliceMismatch,
        MissingReference,
        NoMotion,
        NoSlot,
        FifoFull,
    ]
    .into_iter()
    .enumerate()
    {
        assert_eq!(status as usize, code);
    }
    // Name and description pairs from HFE_STATUS_LIST at 9d60886b.
    let expected = [
        ("OK", "accepted"),
        (
            "SKIPPED",
            "not decoded by rule: RASL after a random access point, other layer, or NAL without effect",
        ),
        ("E_ARGUMENT", "caller error"),
        ("E_STATE", "call or NAL out of sequence"),
        (
            "E_SYNTAX",
            "truncated or malformed header, or value outside the standard",
        ),
        ("E_NEED_IRAP", "waiting for a random access picture"),
        ("E_NO_PARAMETER_SET", "SPS or PPS not received"),
        (
            "E_PARAMETER_CHANGE",
            "SPS changed inside a coded video sequence",
        ),
        ("E_PROFILE", "not Main, Main 10 or Main Still Picture"),
        ("E_LEVEL", "level above the configured limit"),
        ("E_CHROMA", "not 4:2:0"),
        ("E_BIT_DEPTH", "not 8/8 or 10/10 bit"),
        ("E_SIZE", "picture size outside the decoder range"),
        ("E_CTB_SIZE", "coding tree block smaller than 16"),
        ("E_EXTENSION", "range, 3D or screen content extension"),
        ("E_TILES_AND_WPP", "tiles together with wavefront"),
        ("E_TILE_COUNT", "more than 20x22 tiles"),
        (
            "E_PARTITION",
            "slice, tile or wavefront partition breaks the standard",
        ),
        ("E_SEGMENT_COUNT", "more than 600 slice segments"),
        ("E_SLICE_MISMATCH", "slices of one picture disagree"),
        (
            "E_MISSING_REFERENCE",
            "a picture needed for prediction is absent",
        ),
        (
            "E_NO_MOTION",
            "collocated picture has no stored motion vectors",
        ),
        (
            "E_NO_SLOT",
            "no free frame slot: release one and send the NAL again",
        ),
        ("E_FIFO_FULL", "command buffer too small"),
        (
            "E_ADDRESS",
            "buffer misaligned, out of range, too small or overlapping",
        ),
    ];
    assert_eq!(expected.len(), 25);
    for (code, (name, words)) in expected.into_iter().enumerate() {
        assert_eq!(
            status_text(code as u32).to_str().unwrap(),
            std::format!("{name}: {words}")
        );
    }
    assert_eq!(status_text(25), c"unknown status");
}

// Both SPSs carry the same video signal and 1001/30000 timing.
fn vui() -> Vui {
    Vui {
        video_format: 5,
        full_range: 1,
        primaries: 1,
        transfer: 1,
        matrix: 1,
        has_timing: 1,
        tick: 1001,
        time_scale: 30000,
        ..Vui::default()
    }
}

fn picture(kind: Kind, serial: u64, slot: u8) -> Picture {
    let mut p = Picture {
        serial,
        slot,
        shown: 1,
        irap: 1,
        write_motion: 1,
        ref_slot: [slot; 16],
        segments: 1,
        config2: 0x2d488,
        width: 256,
        height: 128,
        ctb_rows: 4,
        depth: 8,
        log2_ctb: 5,
        ..Picture::default()
    };
    match kind {
        Intra => {}
        Predicted | Bidirectional => {
            p.irap = 0;
            p.has_collocated = 1;
            p.config2 = 0xad488;
            if kind == Predicted {
                p.poc = 2;
                p.ref_count = 1;
                p.ref_slot = [0; 16];
            } else {
                p.poc = 1;
                p.collocated = 1;
                p.ref_count = 2;
                p.ref_slot = [1; 16];
                p.ref_slot[0] = 0;
                p.ref_poc[1] = 2;
            }
        }
        Tiles | Wavefront => {
            p.depth = 10;
            p.config2 = 0x2d7aa;
        }
    }
    p
}

fn pending(serial: u64, poc: i32) -> Frame {
    Frame {
        used: 1,
        reference: 1,
        wanted: 1,
        motion: 1,
        serial,
        poc,
        ..Frame::default()
    }
}

#[derive(Default)]
struct Expected {
    slots: u32,
    vps: u8,
    depth: u8,
    pps: u8,
    tiles: u8,
    wavefront: u8,
    active: u32,
    need_irap: u8,
    busy: u8,
    tiled_picture: bool,
    picture: Picture,
    dpb: [Frame; MAX_SLOTS],
    output_head: u32,
    queued: u32,
    fifo_count: u32,
    words: Vec<u64>,
}

impl Expected {
    fn generation(&self) -> u32 {
        match self.depth {
            0 => 0,
            8 => 1,
            10 => 2,
            _ => unreachable!(),
        }
    }

    fn start(&mut self, kind: Kind, serial: u64, slot: u8, payload: u32) {
        self.picture = picture(kind, serial, slot);
        self.tiled_picture = kind == Tiles;
        self.active = self.generation();
        self.busy = 1;
        self.need_irap = 0;
        fifo::segment(&mut self.words, kind, false, payload);
        self.fifo_count = self.words.len() as u32;
    }

    fn second(&mut self, kind: Kind) {
        self.picture.segments = 2;
        fifo::segment(&mut self.words, kind, true, 3);
        self.fifo_count = self.words.len() as u32;
    }

    fn ready(&mut self, slot: usize) {
        self.dpb[slot].wanted = 0;
        self.dpb[slot].held = 1;
        self.queued += 1;
    }

    #[track_caller]
    fn check(&self, d: &Decoder) {
        assert_eq!(d.config.slots, self.slots);
        assert_eq!(d.config.max_level_idc, 153);
        assert_eq!(d.generation, self.generation());
        assert_eq!(d.need_irap, self.need_irap);
        assert_eq!(d.sequence_start, self.need_irap);
        assert_eq!(d.skip_rasl, u8::from(self.active != 0));
        assert_eq!(d.active_sps, 0);
        assert_eq!(d.active_generation, self.active);
        let active = (d.active_generation != 0).then(|| &d.sps[d.active_sps as usize]);
        assert_eq!(
            active.map(core::ptr::from_ref),
            (self.active != 0).then(|| core::ptr::from_ref(&d.sps[0]))
        );
        assert_eq!(d.prev_tid0_poc, self.picture.poc);
        assert_eq!(d.serial, self.picture.serial);
        assert_eq!(d.queue.output_head, self.output_head);
        assert_eq!(d.queue.output_count, self.queued);
        assert_eq!(d.queue.dpb, self.dpb);
        assert_eq!(d.vps[0].valid, self.vps);
        let s = &d.sps[0];
        assert_eq!(s.valid, u8::from(self.depth != 0));
        assert_eq!(s.generation, self.generation());
        assert_eq!(s.depth_luma, self.depth);
        if self.depth == 0 {
            assert_eq!((s.width, s.height, s.max_dpb), (0, 0, 0));
            assert_eq!(s.vui, Vui::default());
        } else {
            assert_eq!((s.width, s.height, s.max_dpb), (256, 128, 4));
            assert_eq!(s.vui, vui());
        }
        let p = &d.pps[0];
        assert_eq!(
            (p.valid, p.sps_id, p.tiles, p.wavefront),
            (self.pps, 0, self.tiles, self.wavefront)
        );
        let a = &d.assembly;
        assert_eq!(a.busy, self.busy);
        assert_eq!(a.fifo_count, self.fifo_count);
        assert_eq!(a.picture, self.picture);
        let mut columns = [0; 21];
        let mut rows = [0; 23];
        if self.tiled_picture {
            columns[..3].copy_from_slice(&[0, 4, 8]);
            rows[..3].copy_from_slice(&[0, 2, 4]);
        } else if self.active != 0 {
            columns[1] = 8;
            rows[1] = 4;
        }
        assert_eq!(a.col_bd, columns);
        assert_eq!(a.row_bd, rows);
    }
}

struct Workload {
    decoder: Box<Decoder>,
    entries: [MaybeUninit<u64>; 2048],
    capacity: usize,
    count: u32,
    expected: Expected,
    pictures: u32,
    commands: u32,
    outputs: u32,
}

impl Workload {
    #[allow(
        unsafe_code,
        reason = "Initialize the 170 KiB decoder in place off the test stack"
    )]
    fn new(slots: u32) -> Self {
        let config = Config {
            slots,
            ..Config::default()
        };
        // SAFETY: As in hfe_init, all fields are integer arrays or bool and admit zero.
        let mut decoder = unsafe { Box::<Decoder>::new_zeroed().assume_init() };
        decoder.config = config;
        if decoder.config.max_level_idc == 0 {
            decoder.config.max_level_idc = 153;
        }
        decoder.need_irap = 1;
        decoder.sequence_start = 1;
        let workload = Self {
            decoder,
            entries: [MaybeUninit::new(0); 2048],
            count: 0,
            capacity: 2048,
            expected: Expected {
                slots,
                need_irap: 1,
                ..Expected::default()
            },
            pictures: 0,
            commands: 0,
            outputs: 0,
        };
        workload.check();
        workload
    }

    #[track_caller]
    #[allow(
        unsafe_code,
        reason = "Read the initialized prefix of the command FIFO"
    )]
    fn check(&self) {
        self.expected.check(&self.decoder);
        assert_eq!(self.count as usize, self.expected.words.len());
        let written = self.capacity.min(self.count as usize);
        for (i, &word) in self.expected.words[..written].iter().enumerate() {
            // SAFETY: Each entry starts initialized and the FIFO writes complete u64s.
            let actual = unsafe { self.entries[i].assume_init() };
            assert_eq!(actual, word, "FIFO command {i}");
        }
    }

    fn reset_fifo(&mut self) {
        self.count = 0;
        self.expected.words.clear();
    }

    #[track_caller]
    fn feed(&mut self, name: &str, status: Status) {
        self.prefix(name, sample(name).len(), status);
    }

    #[track_caller]
    fn prefix(&mut self, name: &str, length: usize, status: Status) {
        let bytes = &sample(name)[..length];
        let first = matches!(name, "idr" | "start" | "pframe" | "bframe") && length >= 3;
        assert_eq!(bytes.first_chunk().is_some_and(starts_picture), first);
        let slice = bytes.first().is_some_and(|&byte| byte < 64);
        let mut fifo = Fifo {
            entries: &mut self.entries[..self.capacity],
            count: &mut self.count,
        };
        let result = self.decoder.nal(
            bytes,
            if slice { 0x1003f } else { 0 },
            slice.then_some(&mut fifo),
        );
        assert_eq!(
            result.err().unwrap_or(Status::Ok) as u32,
            status as u32,
            "{name} prefix {length}"
        );
        self.check();
    }

    #[track_caller]
    fn finish(&mut self, kind: Kind, status: Status) {
        fifo::finish(&mut self.expected.words, kind);
        self.expected.busy = 0;
        let mut fifo = Fifo {
            entries: &mut self.entries[..self.capacity],
            count: &mut self.count,
        };
        match self.decoder.finish(&mut fifo) {
            Ok(picture) => {
                assert!(status == Status::Ok);
                self.expected.picture.commands = self.expected.words.len() as u32;
                assert_eq!(picture, self.expected.picture);
                self.pictures += 1;
                self.commands += picture.commands;
            }
            Err(error) => {
                assert!(status != Status::Ok);
                assert_eq!(error as u32, status as u32);
            }
        }
        self.check();
        self.reset_fifo();
    }

    #[track_caller]
    fn drain(&mut self, slots: &[usize], depth: u8) {
        for &slot in slots {
            let frame = self.expected.dpb[slot];
            let output = Output {
                serial: frame.serial,
                poc: frame.poc,
                slot: slot as u8,
                crop: [0; 4],
                width: 256,
                height: 128,
                depth,
                vui: vui(),
            };
            assert_eq!(self.decoder.queue.pop(), Some(output));
            self.expected.output_head += 1;
            self.expected.queued -= 1;
            self.check();
            assert!(self.decoder.queue.release(slot as u32).is_ok());
            if frame.reference == 0 {
                self.expected.dpb[slot] = Frame::default();
            } else {
                self.expected.dpb[slot].held = 0;
            }
            self.check();
            self.outputs += 1;
        }
        assert_eq!(self.decoder.queue.pop(), None);
        self.check();
    }

    fn flush(&mut self, last: usize) {
        self.expected.ready(last);
        for frame in &mut self.expected.dpb {
            frame.reference = 0;
        }
        self.expected.need_irap = 1;
        self.decoder.flush();
        self.check();
    }
}

#[test]
fn decoder_sequence() {
    use Status::*;
    check_statuses();
    let mut w = Workload::new(4);
    w.feed("idr", NoParameterSet);
    w.expected.vps = 1;
    w.feed("vps", Ok);
    w.expected.depth = 8;
    w.feed("sps8", Ok);
    w.expected.pps = 1;
    w.feed("pps", Ok);
    w.feed("pframe", NeedIrap);
    w.expected.start(Intra, 1, 0, 3);
    w.feed("idr", Ok);
    w.feed("sps8", State);
    w.expected.dpb[0] = pending(1, 0);
    w.finish(Intra, Ok);
    w.feed("sps8", Ok);
    w.expected.start(Predicted, 2, 1, 3);
    w.feed("pframe", Ok);
    w.expected.dpb[0].latency = 1;
    w.expected.ready(0);
    w.expected.dpb[1] = pending(2, 2);
    w.finish(Predicted, Ok);
    w.drain(&[0], 8);
    w.expected.start(Bidirectional, 3, 2, 3);
    w.feed("bframe", Ok);
    w.expected.dpb[1].latency = 1;
    w.expected.dpb[2] = pending(3, 1);
    w.expected.ready(2);
    w.finish(Bidirectional, Ok);

    // Replacing the SPS queues the last Main picture with its original VUI
    // and depth. The active generation changes only at the following IDR.
    w.expected.depth = 10;
    w.expected.ready(1);
    w.feed("sps10", Ok);
    w.drain(&[2, 1], 8);
    w.expected.need_irap = 1;
    w.expected.dpb.fill(Frame::default());
    w.feed("pframe", ParameterChange);
    w.expected.tiles = 1;
    w.feed("tiles", Ok);
    w.expected.start(Tiles, 4, 0, 3);
    w.feed("start", Ok);
    w.expected.second(Tiles);
    w.feed("tile", Ok);
    w.expected.dpb[0] = pending(4, 0);
    w.finish(Tiles, Ok);
    w.expected.tiles = 0;
    w.expected.wavefront = 1;
    w.feed("wpp", Ok);
    w.expected.ready(0);
    w.expected.dpb[0].reference = 0;
    w.expected.start(Wavefront, 5, 1, 3);
    w.feed("start", Ok);
    w.expected.second(Wavefront);
    w.feed("wave", Ok);
    w.expected.dpb[1] = pending(5, 0);
    w.finish(Wavefront, Ok);
    w.flush(1);
    w.drain(&[0, 1], 10);
    assert_eq!((w.pictures, w.commands, w.outputs), (5, 2483, 5));

    // NoSlot makes prior output available. Release it and retry the same NAL.
    let mut w = Workload::new(1);
    w.expected.depth = 8;
    w.feed("sps8", Ok);
    w.expected.pps = 1;
    w.feed("pps", Ok);
    w.expected.start(Intra, 1, 0, 3);
    w.feed("idr", Ok);
    w.expected.dpb[0] = pending(1, 0);
    w.finish(Intra, Ok);
    w.expected.ready(0);
    w.feed("idr", NoSlot);
    w.drain(&[0], 8);
    w.expected.dpb[0] = Frame::default();
    w.expected.start(Intra, 2, 0, 3);
    w.feed("idr", Ok);
    w.expected.dpb[0] = pending(2, 0);
    w.finish(Intra, Ok);
    w.flush(0);
    w.drain(&[0], 8);

    for n in 0..sample("sps8").len() {
        w.prefix("sps8", n, Syntax);
    }
    w.feed("sps8", Ok);
    for n in 0..sample("idr").len() {
        let status = match n {
            2 => NeedIrap,
            0..=4 => Syntax,
            _ => {
                // The four-byte header is followed by three data bytes and
                // escaped cabac_zero_words, which the FIFO writer trims.
                w.expected
                    .start(Intra, n as u64 - 2, 0, (n as u32 - 4).min(3));
                Ok
            }
        };
        w.prefix("idr", n, status);
        w.decoder.resync();
        w.expected.busy = 0;
        w.expected.need_irap = 1;
        w.reset_fifo();
        w.check();
    }

    w.capacity = 1;
    w.expected.start(Intra, 10, 0, 3);
    w.expected.busy = 0;
    w.expected.need_irap = 1;
    w.expected.fifo_count = 0;
    w.feed("idr", FifoFull);
    w.reset_fifo();
    w.capacity = 2048;
    w.expected.start(Intra, 11, 0, 3);
    w.feed("idr", Ok);
    w.capacity = w.count as usize;
    w.expected.need_irap = 1;
    w.finish(Intra, FifoFull);
    assert_eq!((w.pictures, w.commands, w.outputs), (2, 120, 2));
}
