//! Exercise the decoder's command writer and the kernel's independent reader
//! with the four pictures from tests/hevc/commands_parity.c at 3ed2fff8.

use crate::emit::{Fifo, config2};
use crate::types::{Assembly, Picture, Pps, SLICE_B, SLICE_I, SLICE_P, Scaling, Slice, Sps};
use core::mem::MaybeUninit;
use pectin_hevc_layout::{Buffers, Slot, Status, Window, sizes};
use pectin_hevc_registers::{
    PHASE1_WRITES, PHASE2_WRITES, Picture as Job, Write, check_fifo, registers,
};

fn buffers(sps: &Sps) -> Buffers {
    let Ok(size) = sizes(sps.width.into(), sps.height.into(), sps.depth_luma.into()) else {
        panic!("rejected original picture dimensions");
    };
    let window = |iova, bytes: u32| Window {
        iova,
        size: bytes.into(),
    };
    let empty = window(0, 0);
    Buffers {
        fifo: window(0x10000, size.fifo),
        bitstream: window(0x20000, size.bitstream),
        prediction: window(0x30000, size.prediction),
        coefficients: window(0x40000, size.coefficients),
        luma_pitch: size.luma_pitch,
        chroma_pitch: size.luma_pitch,
        motion_pitch: size.motion_pitch,
        slot: core::array::from_fn(|index| {
            if index >= 2 {
                return Slot {
                    luma: empty,
                    chroma: empty,
                    motion: empty,
                };
            }
            let base = 0x50000 + index as u64 * 0x20000;
            Slot {
                luma: window(base, size.output),
                chroma: window(
                    base + u64::from(size.chroma_offset),
                    size.output - size.chroma_offset,
                ),
                motion: window(base + 0x10000, size.motion),
            }
        }),
    }
}

// Copy the emitted fields across the user/kernel boundary without aliasing
// the two independently defined repr(C) records.
fn job(p: Picture) -> Job {
    Job {
        serial: p.serial,
        poc: p.poc,
        slot: p.slot,
        shown: p.shown,
        irap: p.irap,
        write_motion: p.write_motion,
        has_collocated: p.has_collocated,
        collocated: p.collocated,
        ref_count: p.ref_count,
        ref_slot: p.ref_slot,
        ref_poc: p.ref_poc,
        ref_long: p.ref_long,
        segments: p.segments,
        commands: p.commands,
        config2: p.config2,
        width: p.width,
        height: p.height,
        ctb_rows: p.ctb_rows,
        depth: p.depth,
        log2_ctb: p.log2_ctb,
    }
}

fn plan(
    job: Option<&Job>,
    buffers: Option<&Buffers>,
    one: Option<&mut [MaybeUninit<Write>; PHASE1_WRITES]>,
    two: Option<&mut [MaybeUninit<Write>; PHASE2_WRITES]>,
) -> Status {
    let (Some(job), Some(buffers), Some(one), Some(two)) = (job, buffers, one, two) else {
        return Status::Argument;
    };
    match registers(job, buffers, &buffers.fifo, &buffers.bitstream, one, two) {
        Ok(()) => Status::Ok,
        Err(status) => status,
    }
}

const SENTINEL: u32 = 0xa5a5_a5a5;
const INITIAL: MaybeUninit<Write> = MaybeUninit::new(Write {
    reg: SENTINEL,
    value: SENTINEL,
});

#[track_caller]
fn check_plan(picture: Option<&Job>, buffers: Option<&Buffers>, expected: Status) {
    let mut one = [INITIAL; PHASE1_WRITES];
    let mut two = [INITIAL; PHASE2_WRITES];
    let status = plan(picture, buffers, Some(&mut one), Some(&mut two));
    let success = matches!(expected, Status::Ok);
    assert_eq!(status as u32, expected as u32);
    #[allow(unsafe_code, reason = "Read a preinitialized register write")]
    let pair = |entry: MaybeUninit<Write>| {
        // SAFETY: Both arrays start with INITIAL in every slot. The planner
        // either leaves the slot intact or supplies a complete Write.
        let write = unsafe { entry.assume_init() };
        (write.reg, write.value)
    };
    let one = one.map(pair);
    let two = two.map(pair);
    if !success {
        assert_eq!(one, [(SENTINEL, SENTINEL); 6]);
        assert_eq!(two, [(SENTINEL, SENTINEL); 80]);
        return;
    }

    // Each test uses one SAND column of 48 padded luma rows. Both scratch
    // buffers have 256 units of 64 bytes, shared between three block rows.
    let p = picture.unwrap();
    assert_eq!(
        one,
        [
            (0x50, 0xc00),
            (0x54, 85),
            (0x58, 0x1000),
            (0x5c, 85),
            (0x70, p.commands),
            (0x6c, 0x400),
        ]
    );
    assert_eq!(
        two[..8],
        [
            (0x8000, 0xc00),
            (0x8004, 85),
            (0x8008, 0x1000),
            (0x800c, 85),
            (0x8018, 0x1400),
            (0x801c, 144),
            (0x8020, 0x1460),
            (0x8024, 144),
        ]
    );
    let reference = if p.ref_count == 0 { 0x1400 } else { 0x1c00 };
    for (index, &group) in two[8..72].as_chunks::<4>().0.iter().enumerate() {
        let reg = 0x9000 + 16 * index as u32;
        assert_eq!(
            group,
            [
                (reg, reference),
                (reg + 4, 144),
                (reg + 8, reference + 96),
                (reg + 12, 144),
            ]
        );
    }
    assert_eq!(
        two[72..],
        [
            (0x8014, if p.depth == 8 { 0x21088 } else { 0x213aa }),
            (0x802c, 0x280000 | u32::from(p.width)),
            (0x8040, (-37_i32) as u32),
            (0x803c, 2),
            (0x8038, if p.has_collocated == 0 { 0 } else { 0x2000 }),
            (0x8034, 2),
            (0x8030, if p.write_motion == 0 { 0 } else { 0x1800 }),
            (0x8010, 3),
        ]
    );
}

fn check_buffers(mut p: Job, mut b: Buffers) {
    check_plan(Some(&p), Some(&b), Status::Ok);
    check_plan(None, Some(&b), Status::Argument);
    check_plan(Some(&p), None, Status::Argument);
    let mut one = [INITIAL; PHASE1_WRITES];
    let mut two = [INITIAL; PHASE2_WRITES];
    assert!(matches!(
        plan(Some(&p), Some(&b), None, Some(&mut two)),
        Status::Argument
    ));
    assert!(matches!(
        plan(Some(&p), Some(&b), Some(&mut one), None),
        Status::Argument
    ));

    let prediction = b.prediction;
    b.prediction = b.coefficients;
    check_plan(Some(&p), Some(&b), Status::Address);
    b.prediction = prediction;
    let output = b.slot[0].luma;
    b.slot[0].luma = b.bitstream;
    check_plan(Some(&p), Some(&b), Status::Address);
    b.slot[0].luma = output;
    b.motion_pitch += 1;
    check_plan(Some(&p), Some(&b), Status::Address);
    b.motion_pitch -= 1;
    let capacity = b.fifo.size;
    b.fifo.size = u64::from(p.commands) * 8 - 1;
    check_plan(Some(&p), Some(&b), Status::Address);
    b.fifo.size = capacity;
    let bitstream = b.bitstream;
    b.bitstream.iova = (1 << 32) - b.bitstream.size;
    check_plan(Some(&p), Some(&b), Status::Ok);
    b.bitstream.size += 1;
    check_plan(Some(&p), Some(&b), Status::Address);
    b.bitstream = bitstream;

    p.write_motion = 1;
    p.has_collocated = 1;
    p.ref_count = 1;
    p.ref_slot.fill(1);
    check_plan(Some(&p), Some(&b), Status::Ok);
    let motion = b.slot[1].motion;
    b.slot[1].motion = b.slot[0].motion;
    check_plan(Some(&p), Some(&b), Status::Address);
    b.slot[1].motion = motion;
    let chroma = b.slot[1].chroma;
    b.slot[1].chroma = b.slot[0].chroma;
    check_plan(Some(&p), Some(&b), Status::Address);
    b.slot[1].chroma = chroma;
    p.ref_slot[15] = 32;
    check_plan(Some(&p), Some(&b), Status::Argument);
    p.ref_slot[15] = 1;
    p.collocated = 1;
    check_plan(Some(&p), Some(&b), Status::Argument);
    p.collocated = 0;
    p.ref_slot[0] = p.slot;
    check_plan(Some(&p), Some(&b), Status::Argument);
}

// A set bit means flipping that payload bit alone should still be accepted.
// These are the allowed changes for the four original streams, derived from
// the command fields and coordinates in the driver and media C checks.
fn allowed_changes(p: &Job, kind: u8, region: usize, word: u64) -> u32 {
    let reg = word as u32;
    match reg {
        // Either starting offset (17 or 1041) leaves room for all low eight
        // base bits. A count of 512 may change within 16 KiB but cannot be zero.
        0x40 => 0xff,
        0x44 => 0x3dff,
        0x48 | 0x60 | 0x68 => 0,
        0x1000..=0x1098 => {
            // The first 154 bytes are CABAC states 0..=125. Both padding
            // bytes after the final two states must stay zero.
            let mut mask = 0;
            let states = if reg == 0x1098 { 2 } else { 4 };
            for byte in 0..states {
                let state = (word >> (32 + 8 * byte)) as u8;
                for bit in 0..7 {
                    if state ^ (1 << bit) <= 125 {
                        mask |= 1 << (8 * byte + bit);
                    }
                }
            }
            mask
        }
        0x2000..=0x2fdc => 0xefef_efef, // Each scaling byte is 16 and must stay nonzero.
        0x4000 => 0xc400, // Flags outside the kind, reference counts and merge fields.
        0x4004..=0x4048 => 0xffff,
        // A second segment fixes both SPS words and all PPS fields except
        // the chroma offsets. The single segment allows transform depths
        // through two, a larger PCM block and independent coding flags.
        0x00 if p.segments == 1 => 0x3300_0000,
        0x04 if p.segments == 1 => 0x002c_1000,
        0x08 if p.segments == 1 => 0x01ff_fff0,
        0x00 | 0x04 => 0,
        0x08 => 0x00ff_ff00,
        // Slice starts at (0, 0) on a grid of two or four columns and three rows.
        0x18 if p.width == 24 => 0x30001,
        0x18 => 0x30003,
        0x0c => 0x1c000, // SAO and MVD flags.
        0x30 if p.depth == 8 => 0x1f,
        0x30 => 0x3f,
        0x14 | 0x64 | 0x1c => 0,
        // The second tile of P can start to the left of its dependent
        // segment. Wavefront regions can start at any row up to their end.
        0x10 => match (kind, region) {
            (SLICE_P, 2) => 2,
            (SLICE_B, 3) => 1 << 16,
            (SLICE_B, 4) => 3 << 16,
            (SLICE_I, 2) if p.segments == 2 => 1 << 16,
            (SLICE_I, 3) => 3 << 16,
            _ => 0,
        },
        // The position may move within the first region of a dependent
        // segment, up to the next wait. Later row and sync starts are fixed.
        0x34 if region == 2 && p.segments == 2 => match kind {
            SLICE_P => 0x30001,
            SLICE_B => 3,
            SLICE_I => 1,
            _ => unreachable!(),
        },
        0x34 => 0,
        // Only the first P segment ends inside a tile without a sync save.
        0x38 if kind == SLICE_P && region == 1 => 0xc0020,
        0x38 => 0,
        _ => panic!("unexpected register {reg:#x}"),
    }
}

#[derive(Default)]
struct Counts {
    accepted: usize,
    rejected: usize,
}

impl Counts {
    fn accepts(&mut self, p: Option<&Job>, b: Option<&Buffers>, words: Option<&[u64]>) -> bool {
        let valid = match (p, b, words) {
            (Some(p), Some(b), Some(words)) => {
                u64::from(p.commands) * 8 <= b.fifo.size
                    && check_fifo(p, &b.bitstream, &words[..p.commands as usize])
            }
            _ => false,
        };
        if valid {
            self.accepted += 1;
        } else {
            self.rejected += 1;
        }
        valid
    }

    fn stream(&mut self, kind: u8, p: &mut Job, b: &mut Buffers, words: &mut [u64]) {
        assert!(self.accepts(Some(p), Some(b), Some(words)));
        assert!(!self.accepts(Some(p), Some(b), None));
        assert!(!self.accepts(None, Some(b), Some(words)));
        assert!(!self.accepts(Some(p), None, Some(words)));
        let capacity = b.fifo.size;
        b.fifo.size = u64::from(p.commands) * 8 - 1;
        assert!(!self.accepts(Some(p), Some(b), Some(words)));
        b.fifo.size = capacity;
        let size = b.bitstream.size;
        b.bitstream.size = 512;
        assert!(!self.accepts(Some(p), Some(b), Some(words)));
        b.bitstream.size = size;

        let mut region = 0;
        for i in 0..words.len() {
            p.commands = i as u32;
            assert!(
                !self.accepts(Some(p), Some(b), Some(words)),
                "prefix of {i} words"
            );
            p.commands = words.len() as u32;
            let original = words[i];
            words[i] ^= 1 << 31;
            assert!(
                !self.accepts(Some(p), Some(b), Some(words)),
                "unknown register at {i}"
            );
            if original as u32 == 0x10 {
                region += 1;
            }
            let allowed = allowed_changes(p, kind, region, original);
            for bit in 0..32 {
                words[i] = original ^ (1 << (32 + bit));
                assert_eq!(
                    self.accepts(Some(p), Some(b), Some(words)),
                    allowed & (1 << bit) != 0,
                    "slice type {kind}, word {i} ({original:#018x}), payload bit {bit}",
                );
            }
            words[i] = original;
        }
    }
}

fn check_picture(
    counts: &mut Counts,
    depth: u8,
    kind: u8,
    cols: u16,
    wavefront: bool,
    split: bool,
    scaling: bool,
) {
    let sps = Sps {
        width: cols * 16 - 8,
        height: 40,
        ctb_cols: cols,
        ctb_rows: 3,
        log2_min_cb: 3,
        log2_ctb: 4,
        log2_min_tb: 2,
        log2_max_tb: 4,
        depth_luma: depth,
        depth_chroma: depth,
        chroma_idc: 1,
        pcm_depth_luma: depth,
        pcm_depth_chroma: depth,
        log2_min_pcm: 3,
        log2_max_pcm: 4,
        scaling_enabled: scaling.into(),
        scaling: Scaling {
            list4: [[16; 16]; 6],
            list8: [[16; 64]; 6],
            list16: [[16; 64]; 6],
            list32: [[16; 64]; 2],
            dc16: [16; 6],
            dc32: [16; 2],
        },
        ..Sps::default()
    };
    let pps = Pps {
        cols: if wavefront { 1 } else { 2 },
        rows: 1,
        wavefront: wavefront.into(),
        tiles: (!wavefront).into(),
        weighted_bi: 1,
        log2_merge: 2,
        ..Pps::default()
    };
    let ref_count = u8::from(kind != SLICE_I);
    let mut assembly = Assembly {
        picture: Picture {
            width: sps.width,
            height: sps.height,
            depth,
            ctb_rows: sps.ctb_rows,
            log2_ctb: sps.log2_ctb,
            config2: config2(&sps, &pps, 0, 0),
            poc: -37,
            ref_count,
            ref_slot: [ref_count; 16],
            ..Picture::default()
        },
        ..Assembly::default()
    };
    assembly.col_bd[1] = if wavefront { cols } else { 2 };
    assembly.col_bd[2] = cols;
    assembly.row_bd[1] = sps.ctb_rows;

    let mut buffers = buffers(&sps);
    let mut slice = Slice {
        kind,
        qp: 26,
        refs: [ref_count, u8::from(kind == SLICE_B)],
        max_merge: if kind == SLICE_I { 0 } else { 5 },
        data_offset: 17,
        data_bytes: 512,
        ..Slice::default()
    };
    let mut entries = [MaybeUninit::new(0); 8192];
    let mut count = 0;
    let mut fifo = Fifo {
        entries: &mut entries,
        count: &mut count,
    };
    let base = buffers.bitstream.iova;
    assembly.emit_segment(&mut fifo, &sps, &pps, &slice, base);
    assembly.picture.segments += 1;
    if split {
        assembly.emit_end(&mut fifo, &sps, &pps, (1, 0), false);
        slice.address = 2;
        slice.dependent = 1;
        assembly.emit_segment(&mut fifo, &sps, &pps, &slice, base + 1024);
        assembly.picture.segments += 1;
    }
    let last = (u32::from(cols - 1), u32::from(sps.ctb_rows - 1));
    assembly.emit_end(&mut fifo, &sps, &pps, last, true);
    assert!(!fifo.full());
    assembly.picture.commands = count;
    let mut picture = job(assembly.picture);
    #[allow(unsafe_code, reason = "Read the preinitialized FIFO after emission")]
    // SAFETY: All entries were initialized to zero. The emitter only writes
    // complete u64 values and the checked prefix fits in the array.
    let words = unsafe { entries[..count as usize].assume_init_mut() };
    counts.stream(kind, &mut picture, &mut buffers, words);
    check_buffers(picture, buffers);
}

#[test]
fn register_plans_and_fifo_mutations() {
    let mut counts = Counts::default();
    check_picture(&mut counts, 8, SLICE_I, 4, false, false, true);
    check_picture(&mut counts, 10, SLICE_P, 4, false, true, false);
    check_picture(&mut counts, 8, SLICE_B, 4, true, true, false);
    check_picture(&mut counts, 10, SLICE_I, 2, true, true, false);
    // Recorded driver and media decisions in docs/rust-migration.md.
    assert_eq!((counts.accepted, counts.rejected), (35_059, 13_619));
}
