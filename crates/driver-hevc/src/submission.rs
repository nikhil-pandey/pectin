//! Admission of kernel-owned copies of hevc_uapi.h requests.
#![forbid(unsafe_code)]

use core::mem::MaybeUninit;
use pectin_hevc_layout::{Buffers, Sizes, Window, sizes};
use pectin_hevc_registers::{
    MAX_REFS, PHASE1_WRITES, PHASE2_WRITES, Picture, Write, check_fifo, registers,
};

const VERSION: u32 = 1;
pub const MAX_FRAMES: u32 = 20;
pub const MAX_STREAMS: u32 = 4;
const BITSTREAM_BASE: u64 = 0x10000;
pub const MAX_FIFO: u32 = 8192;

#[repr(C)]
pub struct Job {
    pub version: u32,
    pub session: u32,
    pub bitstream: u32,
    pub bitstream_bytes: u32,
    pub fifo_entries: u32,
    pub poc: i32,
    pub config2: u32,
    pub segments: u32,
    pub ref_long: u32,
    pub frame: u8,
    pub write_motion: u8,
    pub has_collocated: u8,
    pub collocated: u8,
    pub ref_count: u8,
    pub log2_ctb: u8,
    pub reserved: [u8; 2],
    pub ref_frame: [u8; MAX_REFS],
    pub ref_poc: [i32; MAX_REFS],
}

#[repr(C)]
pub struct Decode {
    pub width: u32,
    pub height: u32,
    pub depth: u32,
    pub frames: u32,
    pub source: u64,
    pub fifo: Window,
}

struct Preparation {
    config2: u32,
    ctb_rows: u16,
    repeat: u8,
    collocated_frame: u8,
}

// Keep the 44-byte Sizes result in the caller, as in hevc-layout. A
// freestanding memcpy from an intermediate record can clobber XNU’s x18.
#[cfg_attr(target_os = "none", inline(always))]
pub fn open(
    version: u32,
    frames: u32,
    streams: u32,
    width: u32,
    height: u32,
    depth: u32,
) -> Option<Sizes> {
    if version != VERSION
        || !(1..=MAX_FRAMES).contains(&frames)
        || !(1..=MAX_STREAMS).contains(&streams)
    {
        return None;
    }
    sizes(width, height, depth).ok()
}

pub fn submission(job: &Job, size: usize) -> bool {
    job.version == VERSION
        && (1..=MAX_FIFO).contains(&job.fifo_entries)
        && size == size_of::<Job>() + job.fifo_entries as usize * size_of::<u64>()
        && job.bitstream_bytes != 0
}

fn prepare(
    job: &Job,
    frames: u32,
    depth: u32,
    height: u32,
    source: u64,
    fifo: &mut [u64],
) -> Option<Preparation> {
    if u32::from(job.frame) >= frames
        || job.write_motion > 1
        || job.has_collocated > 1
        || !(4..=6).contains(&job.log2_ctb)
    {
        return None;
    }
    let refs = job.ref_frame.get(..usize::from(job.ref_count))?;
    let collocated = job.has_collocated != 0;
    let collocated_frame = if collocated {
        *refs.get(usize::from(job.collocated))?
    } else {
        0xff
    };
    let config = job.config2;
    let merge = (config >> 16) & 7;
    let block = u32::from(job.log2_ctb);
    let depths = depth | (depth << 4) | if depth > 8 { 0x300 } else { 0 };
    if config & 0x3ff != depths
        || (config >> 10) & 7 != block
        || (config >> 15) & 1 != u32::from(job.write_motion)
        || !(2..=block).contains(&merge)
        || config >> 31 != 0
        || refs
            .iter()
            .any(|&slot| u32::from(slot) >= frames || slot == job.frame)
    {
        return None;
    }

    // A P or B slice with temporal prediction requires collocated motion.
    // Even an intra slice would fetch address zero if bit 19 remained set.
    const TEMPORAL: u32 = 1 << 19;
    let shift = source.wrapping_sub(BITSTREAM_BASE) >> 6;
    for entry in fifo {
        match *entry as u32 {
            0x40 => *entry = entry.wrapping_add(shift << 32),
            0x4000 if config & TEMPORAL != 0 && !collocated && (*entry >> 32) & 3 != 1 => {
                return None;
            }
            _ => {}
        }
    }
    Some(Preparation {
        config2: if collocated {
            config
        } else {
            config & !TEMPORAL
        },
        ctb_rows: height.div_ceil(1 << block) as u16,
        repeat: refs.last().copied().unwrap_or(job.frame),
        collocated_frame,
    })
}

impl Decode {
    // The shared map is immutable while other streams may be submitting.
    // Only this reserved stream's windows, references and writes can change.
    pub fn accept(
        &self,
        job: &Job,
        map: &Buffers,
        fifo: &mut [u64],
        refs: &mut [u8; MAX_REFS],
        one: &mut [MaybeUninit<Write>; PHASE1_WRITES],
        two: &mut [MaybeUninit<Write>; PHASE2_WRITES],
    ) -> Option<u8> {
        let plan = prepare(job, self.frames, self.depth, self.height, self.source, fifo)?;
        let mut picture = Picture {
            serial: 0,
            poc: job.poc,
            slot: job.frame,
            shown: 0,
            irap: 0,
            write_motion: job.write_motion,
            has_collocated: job.has_collocated,
            collocated: if job.has_collocated != 0 {
                job.collocated
            } else {
                0
            },
            ref_count: job.ref_count,
            ref_slot: [plan.repeat; MAX_REFS],
            ref_poc: [0; MAX_REFS],
            ref_long: 0,
            segments: job.segments,
            commands: job.fifo_entries,
            config2: plan.config2,
            width: self.width as u16,
            height: self.height as u16,
            ctb_rows: plan.ctb_rows,
            depth: self.depth as u8,
            log2_ctb: job.log2_ctb,
        };
        for (index, slot) in refs.iter_mut().take(usize::from(job.ref_count)).enumerate() {
            *slot = job.ref_frame[index];
            picture.ref_slot[index] = *slot;
            picture.ref_poc[index] = job.ref_poc[index];
        }
        let bitstream = Window {
            iova: self.source,
            size: u64::from(job.bitstream_bytes),
        };
        if u64::from(job.fifo_entries) > self.fifo.size / 8
            || !check_fifo(&picture, &bitstream, fifo)
        {
            return None;
        }
        registers(&picture, map, &self.fifo, &bitstream, one, two).ok()?;
        Some(plan.collocated_frame)
    }
}
