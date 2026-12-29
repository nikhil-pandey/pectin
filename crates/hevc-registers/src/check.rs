//! Validate a private command FIFO independently of the decoder that emitted it.
//! Each read consumes one expected register. A mismatch or truncation rejects the job.

#![forbid(unsafe_code)]

use crate::abi::{MAX_SIDE, Picture, Window};

const MAX_SEGMENTS: u32 = 600;
const MAX_ACTIVE: u32 = 15;
const CONTEXT_COPY: u32 = 0x68;
const CONTEXT_SAVE: u32 = 0x14500;
const CONTEXT_LOAD: u32 = 0x14014;

struct Cursor<'a>(&'a [u64]);

impl Cursor<'_> {
    fn at(&self, reg: u32) -> bool {
        self.0.first().is_some_and(|&word| word as u32 == reg)
    }

    fn read(&mut self, reg: u32) -> Option<u32> {
        let (&word, rest) = self.0.split_first()?;
        if word as u32 != reg {
            return None;
        }
        self.0 = rest;
        Some((word >> 32) as u32)
    }

    fn bitstream(&mut self, window: &Window) -> Option<()> {
        let base = u64::from(self.read(0x40)?) << 6;
        let count = u64::from(self.read(0x44)?);
        let stop = self.read(0x48)?;
        let start = self.read(0x48)?;
        if stop & !63 != 128 || start & !63 != 64 || stop & 63 != start & 63 || count == 0 {
            return None;
        }
        let from = base + u64::from(start & 63);
        (from >= window.iova && count <= window.size && from - window.iova <= window.size - count)
            .then_some(())
    }

    fn contexts(&mut self, first: bool) -> Option<()> {
        if self.at(0x1000) {
            for i in (0..156).step_by(4) {
                let value = self.read(0x1000 + i)?;
                // The last two bytes pad the 154 CABAC context states.
                if value.to_le_bytes().iter().any(|&v| v > 125) || (i == 152 && value >> 16 != 0) {
                    return None;
                }
            }
            if self.read(CONTEXT_COPY)? != CONTEXT_SAVE {
                return None;
            }
        } else if first || (self.at(CONTEXT_COPY) && self.read(CONTEXT_COPY)? != CONTEXT_LOAD) {
            return None;
        }
        Some(())
    }

    // Return the expected low 14 bits of every SLICE register in this segment.
    fn messages(&mut self, segment: u32, has_refs: bool) -> Option<u32> {
        let header = self.read(0x60)?;
        let messages = header & 255;
        if header >> 8 != segment || !(3..=2 * MAX_ACTIVE * 8 + 3).contains(&messages) {
            return None;
        }
        let kind = self.read(0x4000)?;
        if kind >= 65536 {
            return None;
        }
        for i in 1..messages {
            if self.read(0x4000 + 4 * i)? >= 65536 {
                return None;
            }
        }
        let refs0 = kind >> 2 & 15;
        let refs1 = kind >> 6 & 15;
        let merge = kind >> 11 & 7;
        let refs = refs0 + refs1;
        let valid = match kind & 3 {
            1 => refs == 0 && merge == 0 && messages == 3,
            slice @ (2 | 3) => {
                has_refs
                    && refs0 != 0
                    && (1..=5).contains(&merge)
                    && (slice == 3) == (refs1 != 0)
                    && (messages == 3 + 2 * refs || messages == 3 + 8 * refs)
            }
            _ => false,
        };
        valid.then_some(merge | refs0 << 4 | refs1 << 8 | (3 - (kind & 3)) << 12)
    }

    fn parameters(&mut self, grid: &Grid, previous: &mut Option<(u32, u32, u32)>) -> Option<()> {
        let sps0 = self.read(0x00)?;
        let sps1 = self.read(0x04)?;
        let pps = self.read(0x08)?;
        // Only the chroma offsets may change after the first segment.
        let fixed = (sps0, sps1, pps & 0x0100_00ff);
        if pps >> 25 != 0 || !(sps0 & 15..=grid.log2_ctb).contains(&(pps & 15)) {
            return None;
        }
        if let Some(expected) = previous {
            return (*expected == fixed).then_some(());
        }
        if !grid.valid_sps(sps0, sps1) {
            return None;
        }
        *previous = Some(fixed);
        if sps1 & (1 << 20) != 0 {
            for i in (0..4064).step_by(4) {
                if self.read(0x2000 + i)?.to_le_bytes().contains(&0) {
                    return None;
                }
            }
        }
        Some(())
    }
}

struct Grid {
    width: u32,
    height: u32,
    depth: u32,
    log2_ctb: u32,
    size: u32,
    cols: u32,
    rows: u32,
}

impl Grid {
    fn new(picture: &Picture) -> Option<Self> {
        let width = u32::from(picture.width);
        let height = u32::from(picture.height);
        let depth = u32::from(picture.depth);
        let log2_ctb = u32::from(picture.log2_ctb);
        if !(4..=6).contains(&log2_ctb)
            || !(16..=MAX_SIDE).contains(&width)
            || !(16..=MAX_SIDE).contains(&height)
            || !matches!(depth, 8 | 10)
            || picture.config2 >> 10 & 7 != log2_ctb
            || picture.config2 & 15 != depth
        {
            return None;
        }
        let size = 1 << log2_ctb;
        let cols = width.div_ceil(size);
        let rows = height.div_ceil(size);
        (rows == u32::from(picture.ctb_rows)).then_some(Self {
            width,
            height,
            depth,
            log2_ctb,
            size,
            cols,
            rows,
        })
    }

    fn valid_sps(&self, sps0: u32, sps1: u32) -> bool {
        let min_cb = sps0 & 15;
        let min_tb = sps0 >> 8 & 15;
        let max_tb = sps0 >> 12 & 15;
        let min_pcm = sps1 >> 8 & 15;
        let max_pcm = sps1 >> 12 & 15;
        sps0 >> 4 & 15 == self.log2_ctb
            && (3..=self.log2_ctb).contains(&min_cb)
            && (2..min_cb).contains(&min_tb)
            && (min_tb..=self.log2_ctb.min(5)).contains(&max_tb)
            && sps0 >> 16 & 15 == self.depth
            && sps0 >> 20 & 15 == self.depth
            && sps0 >> 24 & 15 <= self.log2_ctb - min_tb
            && sps0 >> 28 <= self.log2_ctb - min_tb
            && self.width.is_multiple_of(1 << min_cb)
            && self.height.is_multiple_of(1 << min_cb)
            && sps1 >> 22 == 0
            && sps1 >> 16 & 3 == 1
            && (1..=self.depth).contains(&(sps1 & 15))
            && (1..=self.depth).contains(&(sps1 >> 4 & 15))
            && min_pcm >= 3
            && min_pcm <= max_pcm
            && max_pcm <= 5
    }

    fn regions(
        &self,
        cursor: &mut Cursor<'_>,
        segment: u32,
        slice: u32,
        wavefront: &mut Option<bool>,
    ) -> Option<(u32, u32)> {
        let start = cursor.read(0x18)?;
        if start & 0xffff >= self.cols || start >> 16 >= self.rows {
            return None;
        }
        let mut first = true;
        let mut previous_y = 0;
        loop {
            let start = cursor.read(0x10)?;
            let end = cursor.read(0x14)?;
            let (x0, y0) = (start & 0xffff, start >> 16);
            let (x1, y1) = (end & 0xffff, end >> 16);
            if x0 > x1 || x1 >= self.cols || y0 > y1 || y1 >= self.rows {
                return None;
            }
            if first && cursor.at(0x64) && cursor.read(0x64)? != end {
                return None;
            }
            let shape = cursor.read(0x0c)?;
            let right = self.width - x1 * self.size;
            let bottom = self.height - y1 * self.size;
            if shape >> 17 & 127 != right.min(self.size)
                || shape >> 24 != bottom.min(self.size)
                || shape & 0x3fff != slice
            {
                return None;
            }
            if cursor.at(0x30) {
                if cursor.read(0x30)? > 51 + 6 * (self.depth - 8) {
                    return None;
                }
            } else if !first || segment == 0 {
                return None;
            }
            let mode = cursor.read(0x1c)?;
            let position = cursor.read(0x34)?;
            let edge = u32::from(x1 + 1 == self.cols) << 17 | u32::from(y1 + 1 == self.rows) << 18;
            let rowwise = mode == edge | 1;
            if (!rowwise && mode != edge | 0xffff) || *wavefront.get_or_insert(rowwise) != rowwise {
                return None;
            }
            let (mut px, py) = (position & 0xffff, position >> 16);
            if !(x0..=x1).contains(&px)
                || !(y0..=y1).contains(&py)
                || (rowwise && (py != y1 || x0 != 0 || x1 + 1 != self.cols))
                || (!first && (px != x0 || py != if rowwise { previous_y + 1 } else { y0 }))
                || (first && segment == 0 && position != 0)
            {
                return None;
            }
            first = false;
            loop {
                let wait = cursor.read(0x38)?;
                let (x, y) = (wait >> 5 & 0x1fff, wait >> 18);
                if !(x0..=x1).contains(&x) || !(y0..=y1).contains(&y) || (y, x) < (py, px) {
                    return None;
                }
                match wait & 31 {
                    1 => return Some((x, y)), // End of slice segment.
                    2 if x == x1 && y == y1 && (x + 1 != self.cols || y + 1 != self.rows) => {
                        let copy = cursor.read(CONTEXT_COPY)?;
                        if copy != CONTEXT_LOAD
                            && !(copy == CONTEXT_SAVE && rowwise && self.cols == 2)
                        {
                            return None;
                        }
                        previous_y = y;
                        break;
                    }
                    // Save after the second CTB. Advancing px prevents a second sync.
                    5 if rowwise && x == 1 && self.cols > 2 => {
                        if cursor.read(CONTEXT_COPY)? != CONTEXT_SAVE
                            || cursor.read(0x1c)? != (3 << 16 | (edge & (1 << 18)))
                            || cursor.read(0x34)? != (2 | y << 16)
                        {
                            return None;
                        }
                        px = 2;
                    }
                    _ => return None,
                }
            }
        }
    }
}

fn validate(picture: &Picture, bitstream: &Window, entries: &[u64]) -> Option<()> {
    let grid = Grid::new(picture)?;
    let mut cursor = Cursor(entries);
    let mut parameters = None;
    let mut wavefront = None;
    for segment in 0..MAX_SEGMENTS {
        cursor.bitstream(bitstream)?;
        cursor.contexts(segment == 0)?;
        let slice = cursor.messages(segment, picture.ref_count != 0)?;
        cursor.parameters(&grid, &mut parameters)?;
        let (x, y) = grid.regions(&mut cursor, segment, slice, &mut wavefront)?;
        if cursor.0.is_empty() {
            return (x + 1 == grid.cols && y + 1 == grid.rows).then_some(());
        }
        if cursor.at(CONTEXT_COPY)
            && (cursor.read(CONTEXT_COPY)? != CONTEXT_SAVE || wavefront != Some(true) || x != 1)
        {
            return None;
        }
    }
    None
}

pub fn check_fifo(picture: &Picture, bitstream: &Window, entries: &[u64]) -> bool {
    entries.len() == picture.commands as usize && validate(picture, bitstream, entries).is_some()
}
