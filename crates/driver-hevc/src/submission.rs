//! Admission of kernel-owned copies of hevc_uapi.h requests, before the
//! independent hevc-commands FIFO and register checks.
#![forbid(unsafe_code)]

const VERSION: u32 = 1;
const MAX_FRAMES: u32 = 20;
pub const MAX_STREAMS: u32 = 4;
const MAX_REFS: usize = 16;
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
pub struct Preparation {
    pub config2: u32,
    pub ctb_rows: u16,
    pub repeat: u8,
    pub collocated_frame: u8,
}

pub fn open(version: u32, frames: u32, streams: u32) -> bool {
    version == VERSION && (1..=MAX_FRAMES).contains(&frames) && (1..=MAX_STREAMS).contains(&streams)
}

pub fn submission(job: &Job, size: usize) -> bool {
    job.version == VERSION
        && (1..=MAX_FIFO).contains(&job.fifo_entries)
        && size == size_of::<Job>() + job.fifo_entries as usize * size_of::<u64>()
        && job.bitstream_bytes != 0
}

pub fn prepare(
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
