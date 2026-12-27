//! BCM2712 HEVC phase-one commands, APB revision 0x202.
#![forbid(unsafe_code)]

use crate::types::{Assembly, Picture, Pps, SLICE_B, SLICE_I, SLICE_P, Scaling, Slice, Sps};
use core::mem::MaybeUninit;

const SPS0: u32 = 0x00;
const SPS1: u32 = 0x04;
const PPS: u32 = 0x08;
const SLICE: u32 = 0x0c;
const REGION_START: u32 = 0x10;
const REGION_END: u32 = 0x14;
const SLICE_START: u32 = 0x18;
const MODE: u32 = 0x1c;
const QP: u32 = 0x30;
const POSITION: u32 = 0x34;
const WAIT: u32 = 0x38;
const BITS_BASE: u32 = 0x40;
const BITS_COUNT: u32 = 0x44;
const BITS_CONTROL: u32 = 0x48;
const MESSAGES: u32 = 0x60;
const SLICE_REGION_END: u32 = 0x64;
const CONTEXT_COPY: u32 = 0x68;
const CONTEXT: u32 = 0x1000;
const SCALING: u32 = 0x2000;
const MESSAGE: u32 = 0x4000;

const CONTEXT_SAVE: u32 = 0x14500;
const CONTEXT_LOAD: u32 = 0x14014;
const WAIT_SLICE_END: u32 = 1;
const WAIT_REGION_END: u32 = 2;
const WAIT_SYNC_POINT: u32 = 5;

// Read the generated B, P, I rows from tools/hevc/contexts.py at compile time.
// HM-16.22 ContextTables.h, copyright (c) 2010-2020, ITU/ISO/IEC.
// See third_party/licenses/hm.txt and media/hevc/lib/cabac.h.
const CABAC_SEED: [[u8; 3]; 154] = {
    let input = include_bytes!("../../../media/hevc/lib/cabac.h");
    let mut rows = [[0_u8; 3]; 154];
    let mut row = 0;
    let mut i = 0;
    while i + 1 < input.len() {
        if input[i] == b'{' && input[i + 1].is_ascii_digit() {
            i += 1;
            let mut j = 0;
            while j < 3 {
                assert!(input[i].is_ascii_digit());
                while input[i].is_ascii_digit() {
                    rows[row][j] = rows[row][j] * 10 + (input[i] - b'0');
                    i += 1;
                }
                j += 1;
                if j < 3 {
                    assert!(input[i] == b',' && input[i + 1] == b' ');
                    i += 2;
                }
            }
            assert!(input[i] == b'}');
            row += 1;
        }
        i += 1;
    }
    assert!(row == rows.len());
    rows
};

pub(crate) struct Fifo<'a> {
    pub entries: &'a mut [MaybeUninit<u64>],
    pub count: &'a mut u32,
}

impl Fifo<'_> {
    pub fn full(&self) -> bool {
        *self.count as usize > self.entries.len()
    }

    fn set(&mut self, index: u32, reg: u32, value: u32) {
        if let Some(entry) = self.entries.get_mut(index as usize) {
            entry.write(u64::from(value) << 32 | u64::from(reg));
        }
    }

    fn put(&mut self, reg: u32, value: u32) {
        // Count past capacity so the caller can see how much space it needs.
        self.set(*self.count, reg, value);
        *self.count += 1;
    }

    pub fn contexts(&mut self, h: &Slice) {
        // cabac_init_flag swaps the B and P models. Intra always uses I.
        let kind = if h.kind == SLICE_I {
            SLICE_I
        } else if (h.kind == SLICE_P) != (h.cabac_init != 0) {
            SLICE_P
        } else {
            SLICE_B
        };
        let qp = i32::from(h.qp.clamp(0, 51));
        for (index, seeds) in CABAC_SEED.chunks(4).enumerate() {
            let mut word = [0; 4];
            for (byte, row) in word.iter_mut().zip(seeds) {
                // 9.3.2.2, state and most probable symbol.
                let seed = i32::from(row[kind as usize]);
                let slope = (seed >> 4) * 5 - 45;
                let offset = ((seed & 15) << 3) - 16;
                let pre = (((slope * qp) >> 4) + offset).clamp(1, 126) as u8;
                *byte = if pre <= 63 {
                    (63 - pre) << 1
                } else {
                    (pre - 64) << 1 | 1
                };
            }
            self.put(CONTEXT + 4 * index as u32, u32::from_le_bytes(word));
        }
        self.put(CONTEXT_COPY, CONTEXT_SAVE);
    }

    fn scaling(&mut self, s: &Scaling) {
        // Raster position to diagonal scan index, 6.5.3.
        fn scan<const N: usize>(side: usize) -> [usize; N] {
            let mut at = [0; N];
            let mut index = 0;
            for diagonal in 0..2 * side - 1 {
                for x in 0..=diagonal {
                    if x < side && diagonal - x < side {
                        at[(diagonal - x) * side + x] = index;
                        index += 1;
                    }
                }
            }
            at
        }
        let at4 = scan::<16>(4);
        let at8 = scan::<64>(8);
        let mut reg = SCALING;
        for list in &s.list4 {
            for i in (0..16).step_by(4) {
                let word = core::array::from_fn(|k| list[at4[i + k]]);
                self.put(reg, u32::from_le_bytes(word));
                reg += 4;
            }
        }
        for (shift, lists) in [s.list8.as_slice(), &s.list16, &s.list32]
            .into_iter()
            .enumerate()
        {
            let side = 8 << shift;
            for (m, list) in lists.iter().enumerate() {
                for y in 0..side {
                    for x in (0..side).step_by(4) {
                        let mut word = core::array::from_fn(|k| {
                            list[at8[(y >> shift) * 8 + ((x + k) >> shift)]]
                        });
                        if x == 0 && y == 0 && shift != 0 {
                            word[0] = if shift == 1 { s.dc16[m] } else { s.dc32[m] };
                        }
                        self.put(reg, u32::from_le_bytes(word));
                        reg += 4;
                    }
                }
            }
        }
    }

    fn messages(&mut self, picture: &Picture, p: &Pps, h: &Slice) {
        let start = *self.count;
        self.put(MESSAGES, 0);
        let mut count = 0;
        let mut say = |value: u32| {
            self.put(MESSAGE + 4 * count, value & 0xffff);
            count += 1;
        };
        let past_only = h.kind != SLICE_I
            && (0..2).all(|l| {
                h.list[l][..h.refs[l] as usize]
                    .iter()
                    .all(|&r| picture.ref_poc[r as usize] <= picture.poc)
            });
        let from_l0 = h.temporal_mvp == 0 || h.kind != SLICE_B || h.from_l0 != 0;
        say([3, 2, 1][h.kind as usize]
            | u32::from(h.refs[0]) << 2
            | u32::from(h.refs[1]) << 6
            | u32::from(past_only) << 10
            | u32::from(h.max_merge) << 11
            | u32::from(from_l0) << 14);
        let weighted =
            (h.kind == SLICE_P && p.weighted != 0) || (h.kind == SLICE_B && p.weighted_bi != 0);
        for l in 0..2 {
            for i in 0..h.refs[l] as usize {
                let r = u32::from(h.list[l][i]);
                say(r | (picture.ref_long >> r & 1) << 4 | if weighted { 3 << 5 } else { 0 });
                say(picture.ref_poc[r as usize] as u32);
                if weighted {
                    for c in 0..3 {
                        let denom = if c == 0 { h.denom_luma } else { h.denom_chroma };
                        let weight = h.w[l][i].weight[c] + (1 << denom);
                        say(u32::from(denom) | (weight as u32 & 0x1ff) << 3);
                        say(h.w[l][i].offset[c] as u32 & 0xff);
                    }
                }
            }
        }
        say((h.beta as u32 & 15)
            | (h.tc as u32 & 15) << 4
            | u32::from(h.deblock_off) << 8
            | u32::from(h.across_slices) << 9
            | u32::from(p.across_tiles) << 10);
        say((h.cr_offset as u32 & 31) << 5 | (h.cb_offset as u32 & 31));
        self.set(start, MESSAGES, count | picture.segments << 8);
    }

    fn parameters(&mut self, s: &Sps, p: &Pps, h: &Slice) {
        self.put(
            SPS0,
            u32::from(s.log2_min_cb)
                | u32::from(s.log2_ctb) << 4
                | u32::from(s.log2_min_tb) << 8
                | u32::from(s.log2_max_tb) << 12
                | u32::from(s.depth_luma) << 16
                | u32::from(s.depth_chroma) << 20
                | u32::from(s.depth_intra) << 24
                | u32::from(s.depth_inter) << 28,
        );
        self.put(
            SPS1,
            u32::from(s.pcm_depth_luma)
                | u32::from(s.pcm_depth_chroma) << 4
                | u32::from(s.log2_min_pcm) << 8
                | u32::from(s.log2_max_pcm) << 12
                | u32::from(s.chroma_idc) << 16
                | u32::from(s.amp) << 18
                | u32::from(s.pcm) << 19
                | u32::from(s.scaling_enabled) << 20
                | u32::from(s.strong_intra) << 21,
        );
        self.put(
            PPS,
            u32::from(s.log2_ctb - p.qp_delta_depth)
                | u32::from(p.cu_qp_delta) << 4
                | u32::from(p.transquant_bypass) << 5
                | u32::from(p.transform_skip) << 6
                | u32::from(p.sign_hiding) << 7
                | u32::from((p.cb_offset + h.cb_offset) as u8) << 8
                | u32::from((p.cr_offset + h.cr_offset) as u8) << 16
                | u32::from(p.constrained_intra) << 24,
        );
    }
}

impl Assembly {
    // A region is a tile or, with wavefront, one CTB row. Announce each one
    // even when no slice starts there.
    fn open_region(
        &mut self,
        f: &mut Fifo,
        s: &Sps,
        wavefront: bool,
        (x, y): (u32, u32),
        new_slice: bool,
        reset_qp: bool,
    ) {
        let col = self.region_col as usize;
        let row = self.region_row as usize;
        let x0 = u32::from(self.col_bd[col]);
        let x1 = u32::from(self.col_bd[col + 1]) - 1;
        let y0 = if wavefront {
            0
        } else {
            u32::from(self.row_bd[row])
        };
        let y1 = if wavefront {
            y
        } else {
            u32::from(self.row_bd[row + 1]) - 1
        };
        let right = x1 + 1 == u32::from(s.ctb_cols);
        let bottom = y1 + 1 == u32::from(s.ctb_rows);
        let size = 1 << s.log2_ctb;
        let w = u32::from(s.width) & (size - 1);
        let h = u32::from(s.height) & (size - 1);
        let width = if right && w != 0 { w } else { size };
        let height = if bottom && h != 0 { h } else { size };
        f.put(REGION_START, x0 | y0 << 16);
        f.put(REGION_END, x1 | y1 << 16);
        if new_slice {
            f.put(SLICE_REGION_END, x1 | y1 << 16);
        }
        f.put(SLICE, self.slice_word | width << 17 | height << 24);
        if reset_qp {
            let offset = 6 * i32::from(s.depth_luma - 8);
            f.put(QP, (offset + self.region_qp).clamp(0, offset + 51) as u32);
        }
        let mode = if wavefront { 1 } else { 0xffff };
        f.put(
            MODE,
            mode | u32::from(right) << 17 | u32::from(bottom) << 18,
        );
        f.put(POSITION, x | y << 16);
        self.region_x = x;
        self.region_y = y;
    }

    // Wavefront saves the state after the second CTB for the row below.
    fn sync_point(&self, f: &mut Fifo, s: &Sps, last_x: u32) {
        if self.region_x >= 2 || last_x < 2 {
            return;
        }
        f.put(WAIT, WAIT_SYNC_POINT | 1 << 5 | self.region_y << 18);
        f.put(CONTEXT_COPY, CONTEXT_SAVE);
        f.put(
            MODE,
            3 << 16 | u32::from(self.region_y + 1 == u32::from(s.ctb_rows)) << 18,
        );
        f.put(POSITION, 2 | self.region_y << 16);
    }

    pub fn emit_end(
        &mut self,
        f: &mut Fifo,
        s: &Sps,
        p: &Pps,
        (x, y): (u32, u32),
        picture_end: bool,
    ) {
        let wavefront = p.wavefront != 0;
        loop {
            let col = self.region_col as usize;
            let row = self.region_row as usize;
            let x1 = u32::from(self.col_bd[col + 1]) - 1;
            let y1 = if wavefront {
                self.region_y
            } else {
                u32::from(self.row_bd[row + 1]) - 1
            };
            let inside = if wavefront {
                y == self.region_y
            } else {
                (u32::from(self.col_bd[col])..=x1).contains(&x)
                    && (u32::from(self.row_bd[row])..=y1).contains(&y)
            };
            if inside {
                break;
            }
            if wavefront {
                self.sync_point(f, s, x1);
            }
            f.put(WAIT, WAIT_REGION_END | x1 << 5 | y1 << 18);
            // A two-CTB row ends at the sync point itself.
            let save = wavefront && s.ctb_cols == 2;
            f.put(CONTEXT_COPY, if save { CONTEXT_SAVE } else { CONTEXT_LOAD });
            let mut next_y = self.region_y + 1;
            if !wavefront {
                self.region_col += 1;
                if self.region_col == p.cols {
                    self.region_col = 0;
                    self.region_row += 1;
                }
                next_y = u32::from(self.row_bd[self.region_row as usize]);
            }
            let next_x = u32::from(self.col_bd[self.region_col as usize]);
            self.open_region(f, s, wavefront, (next_x, next_y), false, true);
        }
        if wavefront {
            self.sync_point(f, s, x);
        }
        f.put(WAIT, WAIT_SLICE_END | x << 5 | y << 18);
        if wavefront && !picture_end && x == 1 {
            f.put(CONTEXT_COPY, CONTEXT_SAVE);
        }
    }

    pub fn emit_segment(&mut self, f: &mut Fifo, s: &Sps, p: &Pps, h: &Slice, iova: u64) {
        let x = h.address % u32::from(s.ctb_cols);
        let y = h.address / u32::from(s.ctb_cols);
        let wavefront = p.wavefront != 0;
        let (col, row) = if wavefront {
            (0, 0)
        } else {
            self.tile_at(x, y)
        };
        let region_start = if wavefront {
            x == 0
        } else {
            self.picture.segments == 0 || col != self.region_col || row != self.region_row
        };
        let load = wavefront && h.dependent != 0 && x == 0 && s.ctb_cols > 1;
        let init = h.dependent == 0 || (region_start && !load);
        let data = (iova + u64::from(h.data_offset)) as u32;
        f.put(BITS_BASE, data >> 6);
        f.put(BITS_COUNT, h.data_bytes);
        f.put(BITS_CONTROL, (data & 63) | 1 << 7); // Stop.
        f.put(BITS_CONTROL, (data & 63) | 1 << 6); // Remove emulation prevention bytes.
        if init {
            f.contexts(h);
        } else if load {
            f.put(CONTEXT_COPY, CONTEXT_LOAD);
        }
        f.messages(&self.picture, p, h);
        f.parameters(s, p, h);
        if self.picture.segments == 0 && s.scaling_enabled != 0 {
            f.scaling(if p.scaling_present != 0 {
                &p.scaling
            } else {
                &s.scaling
            });
        }
        if h.dependent == 0 {
            self.slice_start_word = x | y << 16;
            self.slice_word = u32::from(h.max_merge)
                | u32::from(h.refs[0]) << 4
                | u32::from(h.refs[1]) << 8
                | u32::from(h.kind) << 12
                | u32::from(h.sao_luma) << 14
                | u32::from(h.sao_chroma) << 15
                | u32::from(h.mvd_l1_zero) << 16;
            self.region_qp = i32::from(h.qp);
        }
        f.put(SLICE_START, self.slice_start_word);
        self.region_col = col;
        self.region_row = row;
        self.open_region(f, s, wavefront, (x, y), h.dependent == 0, init || load);
    }
}

pub(crate) fn config2(s: &Sps, p: &Pps, mvp: u8, motion: u8) -> u32 {
    u32::from(s.depth_luma)
        | u32::from(s.depth_chroma) << 4
        | u32::from(s.depth_luma > 8) << 8
        | u32::from(s.depth_chroma > 8) << 9
        | u32::from(s.log2_ctb) << 10
        | u32::from(p.constrained_intra) << 13
        | u32::from(s.strong_intra) << 14
        | u32::from(motion) << 15
        | u32::from(p.log2_merge.min(s.log2_ctb)) << 16
        | u32::from(mvp) << 19
        | u32::from(s.pcm_filter_off) << 20
        | (p.cb_offset as u32 & 31) << 21
        | (p.cr_offset as u32 & 31) << 26
}
