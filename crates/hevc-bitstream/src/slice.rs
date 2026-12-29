//! Slice segment headers, H.265 clauses 7.3.6 and 7.4.7.
#![forbid(unsafe_code)]

use crate::params::{ANY, Bits};
use crate::types::{DecodeResult, Pps, Rps, SLICE_B, SLICE_I, SLICE_P, Slice, Sps, Status};

fn ceil_log2(value: u32) -> u8 {
    (u32::BITS - (value - 1).leading_zeros()) as u8
}

// Discard cabac_zero_words, including the emulation prevention bytes between
// them. Leave the byte containing the stop bit in the hardware's input.
fn trimmed(mut nal: &[u8]) -> usize {
    loop {
        while let Some(tail) = nal.strip_suffix(&[0]) {
            nal = tail;
        }
        let Some(tail) = nal.strip_suffix(&[0, 0, 3]) else {
            return nal.len();
        };
        nal = tail;
    }
}

impl Slice {
    fn weights(&mut self, b: &mut Bits) -> DecodeResult {
        self.denom_luma = b.ue(7) as u8;
        let chroma = i32::from(self.denom_luma) + b.se(-7, 7);
        b.good()?;
        if !(0..=7).contains(&chroma) {
            return Err(Status::Syntax);
        }
        self.denom_chroma = chroma as u8;
        let mut sum = 0;
        for (list, &count) in self.w.iter_mut().zip(&self.refs) {
            let mut luma = 0_u16;
            let mut both = 0_u16;
            for i in 0..count {
                luma |= u16::from(b.flag()) << i;
            }
            for i in 0..count {
                both |= u16::from(b.flag()) << i;
            }
            for (i, w) in list[..count as usize].iter_mut().enumerate() {
                if luma >> i & 1 != 0 {
                    w.weight[0] = b.se(-128, 127) as i16;
                    w.offset[0] = b.se(-128, 127) as i16;
                    sum += 1;
                }
                if both >> i & 1 != 0 {
                    sum += 2;
                    for c in 1..3 {
                        w.weight[c] = b.se(-128, 127) as i16;
                        let full = (1 << chroma) + i32::from(w.weight[c]);
                        let offset = 128 + b.se(-512, 508) - ((128 * full) >> chroma);
                        w.offset[c] = offset.clamp(-128, 127) as i16;
                    }
                }
            }
        }
        b.good()?;
        if sum > 24 {
            return Err(Status::Syntax);
        }
        Ok(())
    }

    fn long_term(&mut self, b: &mut Bits, s: &Sps) -> DecodeResult {
        let from_sps = if s.lt_count != 0 {
            b.ue(u32::from(s.lt_count))
        } else {
            0
        } as usize;
        let total = from_sps + b.ue(32) as usize;
        b.good()?;
        if total > 16 {
            return Err(Status::Syntax);
        }
        self.lt_count = total as u8;
        for i in 0..total {
            let used = if i < from_sps {
                let k = b.read(ceil_log2(u32::from(s.lt_count))) as usize;
                if k >= s.lt_count as usize {
                    return Err(Status::Syntax);
                }
                self.lt_lsb[i] = s.lt_lsb[k];
                s.lt_used >> k & 1 != 0
            } else {
                self.lt_lsb[i] = b.read(s.log2_poc_lsb) as u16;
                b.flag()
            };
            self.lt_used |= u16::from(used) << i;
            let msb = b.flag();
            self.lt_msb_present |= u16::from(msb) << i;
            let mut cycle = if msb { i64::from(b.ue(ANY)) } else { 0 };
            if i != 0 && i != from_sps {
                cycle += self.lt_cycle[i - 1];
            }
            self.lt_cycle[i] = cycle;
        }
        b.good()
    }

    fn prediction(&mut self, b: &mut Bits, p: &Pps, rps: &Rps) -> DecodeResult {
        let bidirectional = self.kind == SLICE_B;
        self.refs[0] = p.refs0;
        self.refs[1] = if bidirectional { p.refs1 } else { 0 };
        if b.flag() {
            self.refs[0] = b.ue(14) as u8 + 1;
            if bidirectional {
                self.refs[1] = b.ue(14) as u8 + 1;
            }
        }
        let total = rps.used.count_ones() + self.lt_used.count_ones();
        if total == 0 {
            return Err(Status::Syntax);
        }
        if p.lists_modification != 0 && total > 1 {
            for list in 0..=usize::from(bidirectional) {
                self.modified[list] = b.flag() as u8;
                if self.modified[list] != 0 {
                    for entry in &mut self.entry[list][..self.refs[list] as usize] {
                        *entry = b.read(ceil_log2(total)) as u8;
                        if u32::from(*entry) >= total {
                            return Err(Status::Syntax);
                        }
                    }
                }
            }
        }
        if bidirectional {
            self.mvd_l1_zero = b.flag() as u8;
        }
        if p.cabac_init != 0 {
            self.cabac_init = b.flag() as u8;
        }
        if self.temporal_mvp != 0 {
            if bidirectional {
                self.from_l0 = b.flag() as u8;
            }
            let count = self.refs[usize::from(self.from_l0 == 0)];
            if count > 1 {
                self.collocated = b.ue(u32::from(count - 1)) as u8;
            }
        }
        if (p.weighted != 0 && self.kind == SLICE_P) || (p.weighted_bi != 0 && bidirectional) {
            self.weights(b)?;
        }
        self.max_merge = 5 - b.ue(4) as u8;
        Ok(())
    }

    fn independent(&mut self, b: &mut Bits, s: &Sps, p: &Pps, rps: &mut Rps) -> DecodeResult {
        b.read(p.extra_bits);
        self.kind = b.ue(2) as u8;
        if self.nal_type >= 16 && self.kind != SLICE_I {
            return Err(Status::Syntax);
        }
        self.output = u8::from(p.output_flag == 0 || b.flag());
        *rps = Rps::default();
        if !matches!(self.nal_type, 19 | 20) {
            // IDR_W_RADL and IDR_N_LP
            self.poc_lsb = b.read(s.log2_poc_lsb);
            self.rps_from_sps = b.flag() as u8;
            let sets = &s.rps.0[..s.rps_count as usize];
            if self.rps_from_sps != 0 {
                if sets.is_empty() {
                    return Err(Status::Syntax);
                }
                self.rps_index = b.read(ceil_log2(u32::from(s.rps_count))) as u8;
                *rps = *sets.get(self.rps_index as usize).ok_or(Status::Syntax)?;
            } else {
                *rps = Rps::parse(b, sets, true)?;
            }
            if s.long_term != 0 {
                self.long_term(b, s)?;
            }
            if rps.negative + rps.positive + self.lt_count > 16 {
                return Err(Status::Syntax);
            }
            if s.temporal_mvp != 0 {
                self.temporal_mvp = b.flag() as u8;
            }
        }
        if s.sao != 0 {
            self.sao_luma = b.flag() as u8;
            self.sao_chroma = b.flag() as u8;
        }
        self.from_l0 = 1;
        if self.kind != SLICE_I {
            self.prediction(b, p, rps)?;
        }
        let qp = i32::from(p.init_qp) + b.se(-128, 127);
        b.good()?;
        let minimum = -6 * i32::from(s.depth_luma - 8);
        if !(minimum..=51).contains(&qp) || i32::from(p.init_qp) < minimum {
            return Err(Status::Syntax);
        }
        self.qp = qp as i8;
        if p.slice_chroma_qp != 0 {
            self.cb_offset = b.se(-12, 12) as i8;
            self.cr_offset = b.se(-12, 12) as i8;
            if !(-12..=12).contains(&(self.cb_offset + p.cb_offset))
                || !(-12..=12).contains(&(self.cr_offset + p.cr_offset))
            {
                return Err(Status::Syntax);
            }
        }
        self.deblock_off = p.deblock_off;
        self.beta = p.beta;
        self.tc = p.tc;
        if p.deblock_override != 0 && b.flag() {
            self.deblock_off = b.flag() as u8;
            if self.deblock_off == 0 {
                self.beta = b.se(-6, 6) as i8;
                self.tc = b.se(-6, 6) as i8;
            }
        }
        self.across_slices = p.across_slices;
        if p.across_slices != 0
            && (self.sao_luma != 0 || self.sao_chroma != 0 || self.deblock_off == 0)
        {
            self.across_slices = b.flag() as u8;
        }
        Ok(())
    }

    pub fn parse(
        &mut self,
        nal: &[u8],
        previous: Option<&Slice>,
        pps: &[Pps],
        sps: &[Sps],
        rps: &mut Rps,
    ) -> DecodeResult {
        let mut b = Bits::new(nal);
        let header = b.read(16);
        let nal_type = (header >> 9 & 63) as u8;
        let first = b.flag();
        let no_prior = nal_type >= 16 && b.flag();
        let pps_id = b.ue(63) as u8;
        b.good()?;
        let p = &pps[pps_id as usize];
        let s = &sps[p.sps_id as usize];
        if p.valid == 0 || s.valid == 0 {
            return Err(Status::NoParameterSet);
        }
        let dependent = !first && p.dependent_slices != 0 && b.flag();
        let mut address = 0;
        if !first {
            let area = u32::from(s.ctb_cols) * u32::from(s.ctb_rows);
            address = b.read(ceil_log2(area));
            if address == 0 || address >= area {
                return Err(Status::Syntax);
            }
        }
        *self = if dependent {
            *previous.ok_or(Status::Syntax)?
        } else {
            Self::default()
        };
        self.nal_type = nal_type;
        self.temporal_id = (header & 7) as u8 - 1;
        self.first = first as u8;
        self.no_prior_output = no_prior as u8;
        self.pps_id = pps_id;
        self.dependent = dependent as u8;
        self.address = address;
        if !dependent {
            self.independent(&mut b, s, p, rps)?;
        }
        let mut entry_bytes = 0_u64;
        self.entry_points = 0;
        if p.tiles != 0 || p.wavefront != 0 {
            let regions = if p.tiles != 0 {
                u32::from(p.cols) * u32::from(p.rows)
            } else {
                u32::from(s.ctb_rows)
            };
            self.entry_points = b.ue(regions - 1);
            if self.entry_points != 0 {
                let width = b.ue(31) as u8 + 1;
                for _ in 0..self.entry_points {
                    entry_bytes += u64::from(b.read(width)) + 1;
                }
            }
        }
        if p.header_extension != 0 {
            for _ in 0..b.ue(256) {
                b.read(8);
            }
        }
        if !b.flag() || b.read(b.left) != 0 {
            return Err(Status::Syntax);
        }
        b.good()?;
        let bytes = trimmed(nal).checked_sub(b.pos).ok_or(Status::Syntax)?;
        if bytes > u32::MAX as usize || entry_bytes >= bytes as u64 {
            return Err(Status::Syntax);
        }
        self.data_offset = b.pos as u32;
        self.data_bytes = bytes as u32;
        Ok(())
    }
}
