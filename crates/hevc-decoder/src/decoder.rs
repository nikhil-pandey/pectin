//! Picture order, references, output and slice partitions. H.265 clauses
//! 6.5.1, 8.1.3, 8.3 and C.5.2.
#![forbid(unsafe_code)]

use crate::emit::{Fifo, config2};
use crate::params::Bits;
use crate::types::{
    Assembly, DecodeResult, Decoder, Frame, MAX_COLS, MAX_REFS, MAX_ROWS, MAX_SEGMENTS, MAX_SLOTS,
    Output, OutputQueue, Picture, Pps, Rps, SLICE_I, Slice, Sps, Status,
};

const RASL_N: u8 = 8;
const RASL_R: u8 = 9;
const BLA_W_LP: u8 = 16;
const CRA: u8 = 21;
const VPS: u8 = 32;
const SPS: u8 = 33;
const PPS: u8 = 34;
const EOS: u8 = 36;
const EOB: u8 = 37;

pub(crate) fn starts_picture(nal: &[u8; 3]) -> bool {
    nal[0] >> 1 < 32 && nal[0] & 1 == 0 && nal[1] >> 3 == 0 && nal[2] >> 7 != 0
}

impl Frame {
    fn recycle(&mut self) {
        if self.reference == 0 && self.wanted == 0 && self.held == 0 {
            *self = Self::default();
        }
    }
}

// A frame can only be queued once. Its slot stays held after dequeue until
// the engine releases it, even if it is no longer needed for prediction.
impl OutputQueue {
    fn output_one(&mut self, slot: usize, s: &Sps) {
        let frame = &mut self.dpb[slot];
        let tail = (self.output_head + self.output_count) as usize % MAX_SLOTS;
        self.output_count += 1;
        self.output[tail] = Output {
            serial: frame.serial,
            poc: frame.poc,
            slot: slot as u8,
            crop: s.crop,
            width: s.width,
            height: s.height,
            depth: s.depth_luma,
            vui: s.vui,
        };
        frame.wanted = 0;
        frame.held = 1;
    }

    fn output_all(&mut self, s: &Sps) {
        while let Some(slot) = next_output_slot(&self.dpb, s, true) {
            self.output_one(slot, s);
        }
    }

    pub fn pop(&mut self) -> Option<Output> {
        if self.output_count == 0 {
            return None;
        }
        let output = self.output[self.output_head as usize];
        self.output_head = (self.output_head + 1) % MAX_SLOTS as u32;
        self.output_count -= 1;
        Some(output)
    }

    pub fn release(&mut self, slot: u32) -> DecodeResult {
        let frame = self.dpb.get_mut(slot as usize).ok_or(Status::Argument)?;
        if frame.held == 0
            || (0..self.output_count).any(|i| {
                u32::from(self.output[(self.output_head + i) as usize % MAX_SLOTS].slot) == slot
            })
        {
            return Err(Status::Argument);
        }
        frame.held = 0;
        frame.recycle();
        Ok(())
    }
}

fn next_output_slot(dpb: &[Frame; MAX_SLOTS], s: &Sps, force: bool) -> Option<usize> {
    let mut best = None;
    let mut waiting = 0;
    let mut late = false;
    let latency_plus1 = u64::from(s.max_reorder) + u64::from(s.max_latency_plus1);
    for (i, frame) in dpb.iter().enumerate() {
        if frame.wanted != 0 {
            waiting += 1;
            if best.is_none_or(|slot: usize| frame.poc < dpb[slot].poc) {
                best = Some(i);
            }
            late |= s.max_latency_plus1 != 0 && u64::from(frame.latency) + 1 >= latency_plus1;
        }
    }
    if force || waiting > s.max_reorder || late {
        best
    } else {
        None
    }
}

impl Assembly {
    // 8.3.2. Hardware references are StCurrBefore, StCurrAfter, LtCurr,
    // then unused short- and long-term references retained for later.
    fn references(
        &mut self,
        s: &Sps,
        h: &Slice,
        rps: &Rps,
        dpb: &mut [Frame; MAX_SLOTS],
        pic: &mut Picture,
    ) -> DecodeResult {
        let mut sets = [[None; MAX_REFS]; 5];
        let mut count = [0; 5];
        let lsb = (1_i64 << s.log2_poc_lsb) - 1;
        for i in 0..h.lt_count as usize {
            let msb = h.lt_msb_present >> i & 1 != 0;
            let mut poc = i64::from(h.lt_lsb[i]);
            if msb {
                poc += (i64::from(pic.poc) & !lsb) - h.lt_cycle[i] * (lsb + 1);
            }
            let set = if h.lt_used >> i & 1 != 0 { 2 } else { 4 };
            sets[set][count[set]] = dpb.iter().position(|frame| {
                let value = i64::from(frame.poc);
                frame.reference != 0 && (if msb { value } else { value & lsb }) == poc
            });
            count[set] += 1;
        }
        // Mark long-term frames before searching for short-term ones.
        for &slot in sets[2].iter().chain(&sets[4]).flatten() {
            dpb[slot].reference = 2;
        }
        for i in 0..rps.negative + rps.positive {
            let set = if rps.used >> i & 1 == 0 {
                3
            } else {
                usize::from(i >= rps.negative)
            };
            let poc = i64::from(pic.poc) + i64::from(rps.delta[i as usize]);
            sets[set][count[set]] = dpb
                .iter()
                .rposition(|frame| frame.reference == 1 && i64::from(frame.poc) == poc);
            count[set] += 1;
        }
        let mut seen = 0_u32;
        for (index, set) in sets.iter().enumerate() {
            for &entry in &set[..count[index]] {
                let Some(slot) = entry else {
                    if index < 3 {
                        return Err(Status::MissingReference);
                    }
                    continue;
                };
                if seen >> slot & 1 != 0 {
                    return Err(Status::Syntax);
                }
                seen |= 1 << slot;
                let n = pic.ref_count as usize;
                pic.ref_slot[n] = slot as u8;
                pic.ref_poc[n] = dpb[slot].poc;
                pic.ref_count += 1;
                if index == 2 || index == 4 {
                    pic.ref_long |= 1 << n;
                }
            }
        }
        for (i, frame) in dpb.iter_mut().enumerate() {
            if seen >> i & 1 == 0 {
                frame.reference = 0;
            }
        }
        self.saved_before = count[0] as u8;
        self.saved_after = count[1] as u8;
        self.saved_lt = count[2] as u8;
        Ok(())
    }

    // 8.3.4 using the hardware entry numbers assigned above.
    fn reference_lists(&self, h: &mut Slice) {
        let before = self.saved_before;
        let after = self.saved_after;
        let total = before + after + self.saved_lt;
        for l in 0..2 {
            for i in 0..h.refs[l] as usize {
                let mut entry = if h.modified[l] != 0 {
                    h.entry[l][i]
                } else {
                    i as u8 % total
                };
                if l == 1 && entry < after {
                    entry += before;
                } else if l == 1 && entry < before + after {
                    entry -= after;
                }
                h.list[l][i] = entry;
            }
        }
    }
}

fn boundaries<const N: usize>(
    count: u8,
    extent: u16,
    uniform: u8,
    sizes: &[u16],
) -> DecodeResult<[u16; N]> {
    let mut edges = [0; N];
    for i in 0..count as usize {
        edges[i + 1] = if uniform != 0 {
            (i as u16 + 1) * extent / u16::from(count)
        } else if i + 1 < count as usize {
            edges[i] + sizes[i]
        } else {
            extent
        };
        if edges[i] >= edges[i + 1] {
            return Err(Status::Syntax);
        }
    }
    Ok(edges)
}

impl Decoder {
    fn start_picture(&mut self, h: &Slice, rps: &Rps) -> DecodeResult {
        let p = &self.pps[h.pps_id as usize];
        let s = &self.sps[p.sps_id as usize];
        let irap = (BLA_W_LP..=23).contains(&h.nal_type);
        let fresh = irap && (self.sequence_start != 0 || h.nal_type < CRA);
        if !fresh && self.need_irap != 0 {
            return Err(Status::NeedIrap);
        }
        if !fresh && (self.active_sps != p.sps_id || self.active_generation != s.generation) {
            return Err(Status::ParameterChange);
        }
        if p.qp_delta_depth > s.log2_ctb - s.log2_min_cb || p.log2_merge > s.log2_ctb {
            return Err(Status::Syntax);
        }

        // 8.3.1, recover the high bits of the picture order count.
        let mut poc = i64::from(h.poc_lsb);
        if !fresh {
            let range = 1_i64 << s.log2_poc_lsb;
            let previous = i64::from(self.prev_tid0_poc);
            let low = previous & (range - 1);
            let mut high = previous - low;
            if low - poc >= range / 2 {
                high += range;
            } else if poc - low > range / 2 {
                high -= range;
            }
            poc += high;
        }
        let poc = i32::try_from(poc).map_err(|_| Status::Syntax)?;
        let columns = boundaries::<{ MAX_COLS + 1 }>(p.cols, s.ctb_cols, p.uniform, &p.col_width)?;
        let rows = boundaries::<{ MAX_ROWS + 1 }>(p.rows, s.ctb_rows, p.uniform, &p.row_height)?;

        // Prepare on a copy until a slot is available.
        let mut dpb = self.queue.dpb;
        let mut pic = Picture {
            serial: self.serial.wrapping_add(1),
            poc,
            irap: irap as u8,
            width: s.width,
            height: s.height,
            ctb_rows: s.ctb_rows,
            depth: s.depth_luma,
            log2_ctb: s.log2_ctb,
            shown: h.output,
            ..Picture::default()
        };
        if fresh {
            for frame in &mut dpb {
                frame.reference = 0;
            }
        }
        self.assembly.references(s, h, rps, &mut dpb, &mut pic)?;

        // C.5.2.2. Ready pictures must be handed out even on E_NO_SLOT so
        // the caller can release them and retry the same NAL.
        let drop_prior = fresh
            && self.serial != 0
            && if h.nal_type == CRA {
                self.config.drop_prior_on_cra
            } else {
                h.no_prior_output != 0
            };
        let mut full = 0;
        for frame in &mut dpb {
            if drop_prior {
                frame.wanted = 0;
            }
            full += u8::from(frame.reference != 0 || frame.wanted != 0);
        }
        while let Some(slot) = next_output_slot(&dpb, s, fresh || full >= s.max_dpb) {
            dpb[slot].wanted = 0;
            dpb[slot].held = 1;
            self.queue
                .output_one(slot, &self.sps[self.active_sps as usize]);
            if dpb[slot].reference == 0 {
                full -= 1;
            }
        }
        let slot = dpb[..self.config.slots as usize]
            .iter()
            .position(|frame| frame.reference == 0 && frame.wanted == 0 && frame.held == 0)
            .ok_or(Status::NoSlot)? as u8;

        self.queue.dpb = dpb;
        for frame in &mut self.queue.dpb {
            frame.recycle();
        }
        pic.slot = slot;
        pic.write_motion = u8::from(
            s.temporal_mvp != 0
                && (h.nal_type & 1 != 0
                    || h.nal_type >= BLA_W_LP
                    || h.temporal_id + 1 < s.max_sub_layers),
        );
        // Hardware expects every unused entry to repeat the last reference
        // or, with no references, the output frame itself.
        let count = pic.ref_count as usize;
        let last = if count == 0 {
            slot
        } else {
            pic.ref_slot[count - 1]
        };
        pic.ref_slot[count..].fill(last);
        pic.config2 = config2(s, p, h.temporal_mvp, pic.write_motion);
        self.assembly.picture = pic;
        self.assembly.col_bd = columns;
        self.assembly.row_bd = rows;
        self.serial = pic.serial;
        self.assembly.busy = 1;
        self.assembly.has_col = 0;
        self.assembly.fifo_count = 0;
        if fresh {
            self.active_sps = p.sps_id;
            self.active_generation = s.generation;
        }
        if irap {
            self.skip_rasl = fresh as u8;
        }
        self.need_irap = 0;
        self.sequence_start = 0;
        let unused = h.nal_type < BLA_W_LP && h.nal_type & 1 == 0;
        if h.temporal_id == 0 && !unused && !(6..=RASL_R).contains(&h.nal_type) {
            self.prev_tid0_poc = poc;
        }
        Ok(())
    }
}

// A tile occupies a contiguous half-open interval in tile scan order.
struct Tile {
    x: u32,
    y: u32,
    width: u32,
    start: u32,
    end: u32,
}

impl Tile {
    fn position(&self, ts: u32) -> (u32, u32) {
        let offset = ts - self.start;
        (self.x + offset % self.width, self.y + offset / self.width)
    }
}

impl Assembly {
    pub fn tile_at(&self, x: u32, y: u32) -> (u8, u8) {
        let mut col = 0;
        let mut row = 0;
        while x >= u32::from(self.col_bd[col + 1]) {
            col += 1;
        }
        while y >= u32::from(self.row_bd[row + 1]) {
            row += 1;
        }
        (col as u8, row as u8)
    }

    fn tile(&self, s: &Sps, col: usize, row: usize) -> Tile {
        let x = u32::from(self.col_bd[col]);
        let y = u32::from(self.row_bd[row]);
        let width = u32::from(self.col_bd[col + 1]) - x;
        let height = u32::from(self.row_bd[row + 1]) - y;
        let start = y * u32::from(s.ctb_cols) + x * height;
        Tile {
            x,
            y,
            width,
            start,
            end: start + width * height,
        }
    }

    fn to_tile_scan(&self, s: &Sps, address: u32) -> u32 {
        let x = address % u32::from(s.ctb_cols);
        let y = address / u32::from(s.ctb_cols);
        let (col, row) = self.tile_at(x, y);
        let tile = self.tile(s, col as usize, row as usize);
        tile.start + (y - tile.y) * tile.width + (x - tile.x)
    }

    fn scan_tile(&self, s: &Sps, ts: u32) -> Tile {
        let mut row = 0;
        while ts >= u32::from(self.row_bd[row + 1]) * u32::from(s.ctb_cols) {
            row += 1;
        }
        let mut col = 0;
        loop {
            let tile = self.tile(s, col, row);
            if ts < tile.end {
                return tile;
            }
            col += 1;
        }
    }

    // 6.3.1 and 7.4.7.1, CTBs [from, to) in tile scan form one segment or slice.
    fn legal_run(&self, s: &Sps, p: &Pps, from: u32, to: u32) -> bool {
        let first = self.scan_tile(s, from);
        let last = self.scan_tile(s, to - 1);
        if p.wavefront != 0 {
            let (x, y) = first.position(from);
            x == 0 || y == last.position(to - 1).1
        } else {
            first.start == last.start || (from == first.start && to == last.end)
        }
    }

    fn end_segment(
        &mut self,
        f: &mut Fifo,
        s: &Sps,
        p: &Pps,
        next_ts: u32,
        slice_ends: bool,
        picture_ends: bool,
    ) -> DecodeResult {
        if next_ts <= self.start_ts
            || !self.legal_run(s, p, self.start_ts, next_ts)
            || (slice_ends && !self.legal_run(s, p, self.slice_start_ts, next_ts))
        {
            return Err(Status::Partition);
        }
        let last = self.scan_tile(s, next_ts - 1).position(next_ts - 1);
        self.emit_end(f, s, p, last, picture_ends);
        Ok(())
    }

    fn agrees(&self, h: &Slice) -> bool {
        let first = &self.first_slice;
        h.nal_type == first.nal_type
            && h.temporal_id == first.temporal_id
            && h.pps_id == first.pps_id
            && h.no_prior_output == first.no_prior_output
            && (h.dependent != 0
                || (h.poc_lsb == first.poc_lsb
                    && self.next_rps == self.first_rps
                    && h.output == first.output
                    && h.temporal_mvp == first.temporal_mvp
                    && h.lt_count == first.lt_count
                    && h.lt_used == first.lt_used
                    && h.lt_msb_present == first.lt_msb_present
                    && h.lt_lsb == first.lt_lsb
                    && h.lt_cycle == first.lt_cycle))
    }
}

impl Decoder {
    fn slice(&mut self, nal: &[u8], iova: u64, fifo: Option<&mut Fifo>) -> DecodeResult {
        let kind = nal[0] >> 1;
        let first = nal.get(2).is_some_and(|byte| byte >> 7 != 0);
        let busy = self.assembly.busy != 0;
        if matches!(kind, RASL_N | RASL_R) && self.skip_rasl != 0 && self.sequence_start == 0 {
            if busy {
                return Err(if first {
                    Status::State
                } else {
                    Status::SliceMismatch
                });
            }
            return Err(Status::Skipped);
        }
        if first && busy || !first && !busy && self.need_irap == 0 {
            return Err(Status::State);
        }
        if !first && !busy {
            return Err(Status::NeedIrap);
        }
        let fifo = fifo.ok_or(Status::Argument)?;
        if !(0x10000..1_u64 << 32).contains(&iova) || nal.len() as u64 > (1_u64 << 32) - iova {
            return Err(Status::Argument);
        }
        let a = &mut self.assembly;
        a.next_rps = a.first_rps;
        a.next.parse(
            nal,
            (!first).then_some(&a.slice),
            &self.pps,
            &self.sps,
            &mut a.next_rps,
        )?;
        let mut h = a.next;
        if first {
            if *fifo.count != 0 {
                return Err(Status::Argument);
            }
            let rps = a.next_rps;
            self.start_picture(&h, &rps)?;
            self.assembly.first_slice = h;
            self.assembly.first_rps = rps;
        } else {
            if !a.agrees(&h) {
                return Err(Status::SliceMismatch);
            }
            if a.fifo_count != *fifo.count {
                return Err(Status::Argument);
            }
        }
        let a = &mut self.assembly;
        let p = &self.pps[h.pps_id as usize];
        let s = &self.sps[p.sps_id as usize];
        if a.picture.segments == MAX_SEGMENTS {
            return Err(Status::SegmentCount);
        }
        if h.dependent == 0 {
            a.reference_lists(&mut h);
            a.next = h;
            if h.temporal_mvp != 0 && h.kind != SLICE_I {
                let r = h.list[usize::from(h.from_l0 == 0)][h.collocated as usize];
                if a.picture.has_collocated != 0 && a.picture.collocated != r {
                    return Err(Status::SliceMismatch);
                }
                if self.queue.dpb[a.picture.ref_slot[r as usize] as usize].motion == 0 {
                    return Err(Status::NoMotion);
                }
                a.picture.has_collocated = 1;
                a.picture.collocated = r;
            }
        }
        let ts = a.to_tile_scan(s, h.address);
        if !first {
            a.end_segment(fifo, s, p, ts, h.dependent == 0, false)?;
        }
        if h.dependent == 0 {
            a.slice_start_ts = ts;
        }
        a.start_ts = ts;
        a.emit_segment(fifo, s, p, &h, iova);
        a.picture.segments += 1;
        a.slice = h;
        if fifo.full() {
            return Err(Status::FifoFull);
        }
        a.fifo_count = *fifo.count;
        Ok(())
    }

    pub fn finish(&mut self, f: &mut Fifo) -> DecodeResult<Picture> {
        let a = &mut self.assembly;
        if a.busy == 0 {
            return Err(Status::State);
        }
        let p = &self.pps[a.first_slice.pps_id as usize];
        let s = &self.sps[p.sps_id as usize];
        let end = u32::from(s.ctb_cols) * u32::from(s.ctb_rows);
        let result = if *f.count == a.fifo_count {
            a.end_segment(f, s, p, end, true, true)
        } else {
            Err(Status::Argument)
        };
        if let Err(status) = result {
            self.resync();
            return Err(status);
        }
        if f.full() {
            self.resync();
            return Err(Status::FifoFull);
        }
        a.picture.commands = *f.count;
        let pic = a.picture;
        // C.5.2.3, bump latency and output in picture order.
        for frame in &mut self.queue.dpb {
            if frame.wanted != 0 && pic.shown != 0 {
                frame.latency = frame.latency.wrapping_add(1);
            }
        }
        self.queue.dpb[pic.slot as usize] = Frame {
            used: 1,
            reference: 1,
            wanted: pic.shown,
            motion: pic.write_motion,
            poc: pic.poc,
            serial: pic.serial,
            ..Frame::default()
        };
        while let Some(slot) = next_output_slot(&self.queue.dpb, s, false) {
            self.queue.output_one(slot, s);
        }
        a.busy = 0;
        Ok(pic)
    }

    fn parameter_set(&mut self, kind: u8, nal: &[u8]) -> DecodeResult {
        if self.assembly.busy != 0 {
            return Err(Status::State);
        }
        let mut b = Bits::new(nal);
        b.read(16);
        match kind {
            VPS => {
                let v = b.vps()?;
                self.vps[v.id as usize] = v;
            }
            SPS => {
                let n = &mut self.new_sps;
                n.parse(&mut b, self.config.max_level_idc)?;
                let index = n.id as usize;
                n.generation = self.sps[index].generation;
                if *n != self.sps[index] {
                    // Waiting pictures describe themselves with the old SPS.
                    if self.active_generation != 0 && self.active_sps == n.id {
                        self.queue.output_all(&self.sps[index]);
                    }
                    self.generation = self.generation.wrapping_add(1);
                    n.generation = self.generation;
                    self.sps[index] = *n;
                }
            }
            _ => {
                self.new_pps.parse(&mut b)?;
                self.pps[self.new_pps.id as usize] = self.new_pps;
            }
        }
        Ok(())
    }

    pub fn nal(&mut self, nal: &[u8], iova: u64, fifo: Option<&mut Fifo>) -> DecodeResult {
        if self.config.slots == 0 {
            return Err(Status::Argument);
        }
        if nal.len() < 2 || nal[0] >> 7 != 0 || nal[1] & 7 == 0 {
            self.resync();
            return Err(Status::Syntax);
        }
        if nal[0] & 1 != 0 || nal[1] >> 3 != 0 {
            return Err(Status::Skipped);
        }
        let kind = nal[0] >> 1;
        match kind {
            0..=RASL_R | BLA_W_LP..=CRA => {
                let result = self.slice(nal, iova, fifo);
                if !matches!(
                    result,
                    Ok(()) | Err(Status::Skipped | Status::NoSlot | Status::State)
                ) {
                    self.resync();
                }
                result
            }
            VPS..=PPS => self.parameter_set(kind, nal),
            EOS | EOB => {
                if self.assembly.busy != 0 {
                    return Err(Status::State);
                }
                self.sequence_start = 1;
                self.need_irap = 1;
                Ok(())
            }
            _ => Err(Status::Skipped),
        }
    }

    pub fn resync(&mut self) {
        self.assembly.busy = 0;
        self.need_irap = 1;
        self.sequence_start = 1;
        for frame in &mut self.queue.dpb {
            frame.reference = 0;
            frame.recycle();
        }
    }

    pub fn flush(&mut self) {
        self.queue.output_all(&self.sps[self.active_sps as usize]);
        self.resync();
    }
}
