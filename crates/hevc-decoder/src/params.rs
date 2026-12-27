//! HEVC parameter sets, H.265 clauses 7.3.2–7.3.4, 7.3.7 and Annex E.
#![forbid(unsafe_code)]

use crate::types::{DecodeResult, MAX_COLS, MAX_ROWS, Pps, Rps, Scaling, Sps, Status, Vps, Vui};

pub(crate) const ANY: u32 = u32::MAX - 1;

// Count encoded bytes even when removing emulation prevention bytes. A bad
// read returns zero until the next syntax checkpoint, as in params.c.
#[derive(Default)]
pub(crate) struct Bits<'a> {
    data: &'a [u8],
    pub pos: usize,
    zeros: u8,
    pub left: u8,
    byte: u8,
    bad: bool,
}

impl<'a> Bits<'a> {
    pub fn new(data: &'a [u8]) -> Self {
        Self {
            data,
            ..Self::default()
        }
    }

    pub fn good(&self) -> DecodeResult {
        if self.bad {
            Err(Status::Syntax)
        } else {
            Ok(())
        }
    }

    fn next_byte(&mut self) -> Option<u8> {
        let mut byte = *self.data.get(self.pos)?;
        self.pos += 1;
        if self.zeros == 2 && byte <= 3 {
            if byte != 3 {
                return None;
            }
            byte = *self.data.get(self.pos)?;
            if byte > 3 {
                return None;
            }
            self.pos += 1;
            self.zeros = 0;
        }
        self.zeros = if byte == 0 { self.zeros + 1 } else { 0 };
        Some(byte)
    }

    pub fn read(&mut self, mut n: u8) -> u32 {
        let mut value = 0;
        while n != 0 && !self.bad {
            if self.left == 0 {
                let Some(byte) = self.next_byte() else {
                    self.bad = true;
                    return 0;
                };
                self.byte = byte;
                self.left = 8;
            }
            let take = n.min(self.left);
            self.left -= take;
            n -= take;
            value = (value << take) | (u32::from(self.byte >> self.left) & ((1 << take) - 1));
        }
        value
    }

    pub fn flag(&mut self) -> bool {
        self.read(1) != 0
    }

    pub fn ue(&mut self, max: u32) -> u32 {
        let mut zeros = 0;
        while !self.bad && !self.flag() {
            zeros += 1;
            if zeros > 31 {
                self.bad = true;
            }
        }
        if self.bad {
            return 0;
        }
        let value = (1_u32 << zeros) - 1 + self.read(zeros);
        self.bad |= value > max;
        if self.bad { 0 } else { value }
    }

    pub fn se(&mut self, min: i32, max: i32) -> i32 {
        let code = self.ue(ANY);
        let half = (code / 2) as i32;
        let value = if code & 1 != 0 { half + 1 } else { -half };
        self.bad |= !(min..=max).contains(&value);
        if self.bad { 0 } else { value }
    }

    fn profile(&mut self, sub_layers: u8) -> Profile {
        let space = self.read(2);
        let tier = self.flag() as u8;
        let idc = self.read(5) as u8;
        let compatible = self.read(32);
        self.read(48);
        let level = self.read(8) as u8;
        if sub_layers > 1 {
            let present = self.read(16);
            for i in 0..sub_layers - 1 {
                if present >> (15 - 2 * i) & 1 != 0 {
                    self.read(88);
                }
                if present >> (14 - 2 * i) & 1 != 0 {
                    self.read(8);
                }
            }
        }
        Profile {
            space,
            tier,
            idc,
            compatible,
            level,
        }
    }

    fn hrd(&mut self, common: bool, sub_layers: u8) {
        let nal = common && self.flag();
        let vcl = common && self.flag();
        let mut sub_pic = false;
        if nal || vcl {
            sub_pic = self.flag();
            if sub_pic {
                self.read(8 + 5 + 1 + 5);
            }
            self.read(8);
            if sub_pic {
                self.read(4);
            }
            self.read(15);
        }
        for _ in 0..sub_layers {
            let fixed = self.flag() || self.flag();
            if fixed {
                self.ue(2047);
            }
            let low_delay = !fixed && self.flag();
            let count = if low_delay { 1 } else { self.ue(31) + 1 };
            for _ in 0..u8::from(nal) + u8::from(vcl) {
                for _ in 0..count {
                    self.ue(ANY);
                    self.ue(ANY);
                    if sub_pic {
                        self.ue(ANY);
                        self.ue(ANY);
                    }
                    self.flag();
                }
            }
        }
    }

    fn ordering_layers(&mut self, count: u8) -> core::ops::Range<u8> {
        let start = if self.flag() { 0 } else { count - 1 };
        start..count
    }

    pub fn vps(&mut self) -> DecodeResult<Vps> {
        let id = self.read(4) as u8;
        self.read(2);
        let max_layers = self.read(6) as u8 + 1;
        let max_sub_layers = self.read(3) as u8 + 1;
        self.read(1);
        let reserved = self.read(16);
        self.good()?;
        if max_sub_layers > 7 || reserved != 0xffff {
            return Err(Status::Syntax);
        }
        let mut v = Vps {
            id,
            max_layers,
            max_sub_layers,
            level_idc: self.profile(max_sub_layers).level,
            ..Vps::default()
        };
        for _ in self.ordering_layers(max_sub_layers) {
            let dpb = self.ue(15);
            self.ue(dpb);
            self.ue(ANY);
        }
        let last_layer = self.read(6) as u8;
        for _ in 0..self.ue(1023) {
            self.read(last_layer + 1);
            self.good()?;
        }
        if self.flag() {
            v.tick = self.read(32);
            v.time_scale = self.read(32);
            if self.flag() {
                self.ue(ANY);
            }
            for i in 0..self.ue(1024) {
                self.ue(1023);
                let common = i == 0 || self.flag();
                self.hrd(common, max_sub_layers);
                self.good()?;
            }
        }
        self.flag(); // Extension data has no effect on the base layer.
        self.good()?;
        v.valid = 1;
        Ok(v)
    }
}

struct Profile {
    space: u32,
    tier: u8,
    idc: u8,
    compatible: u32,
    level: u8,
}

// Table 7-6, in up-right diagonal scan order.
const DEFAULT8: [[u8; 64]; 2] = [
    [
        16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 17, 16, 17, 16, 17, 18, 17, 18, 18, 17, 18, 21, 19,
        20, 21, 20, 19, 21, 24, 22, 22, 24, 24, 22, 22, 24, 25, 25, 27, 30, 27, 25, 25, 29, 31, 35,
        35, 31, 29, 36, 41, 44, 41, 36, 47, 54, 54, 47, 65, 70, 65, 88, 88, 115,
    ],
    [
        16, 16, 16, 16, 16, 16, 16, 16, 16, 16, 17, 17, 17, 17, 17, 18, 18, 18, 18, 18, 18, 20, 20,
        20, 20, 20, 20, 20, 24, 24, 24, 24, 24, 24, 24, 24, 25, 25, 25, 25, 25, 25, 25, 28, 28, 28,
        28, 28, 28, 33, 33, 33, 33, 33, 41, 41, 41, 41, 54, 54, 54, 71, 71, 91,
    ],
];

impl Scaling {
    fn standard() -> Self {
        let lists = core::array::from_fn(|m| DEFAULT8[usize::from(m >= 3)]);
        Self {
            list4: [[16; 16]; 6],
            list8: lists,
            list16: lists,
            list32: DEFAULT8,
            dc16: [16; 6],
            dc32: [16; 2],
        }
    }

    fn parse(&mut self, bits: &mut Bits) -> DecodeResult {
        fn matrices<const N: usize>(
            bits: &mut Bits,
            lists: &mut [[u8; N]],
            mut dc: Option<&mut [u8]>,
        ) -> DecodeResult {
            for m in 0..lists.len() {
                if !bits.flag() {
                    let delta = bits.ue(m as u32) as usize;
                    bits.good()?;
                    if delta != 0 {
                        lists[m] = lists[m - delta];
                    } else if N == 16 {
                        lists[m].fill(16);
                    } else {
                        let index = usize::from(m >= lists.len() / 2);
                        lists[m].copy_from_slice(&DEFAULT8[index]);
                    }
                    if let Some(values) = &mut dc {
                        values[m] = if delta == 0 { 16 } else { values[m - delta] };
                    }
                    continue;
                }
                let mut next = 8;
                if let Some(values) = &mut dc {
                    next += bits.se(-7, 247);
                    values[m] = next as u8;
                }
                for coefficient in &mut lists[m] {
                    next = (next + bits.se(-128, 127)) & 255;
                    if next == 0 {
                        return Err(Status::Syntax);
                    }
                    *coefficient = next as u8;
                }
                bits.good()?;
            }
            Ok(())
        }
        matrices(bits, &mut self.list4, None)?;
        matrices(bits, &mut self.list8, None)?;
        matrices(bits, &mut self.list16, Some(&mut self.dc16))?;
        matrices(bits, &mut self.list32, Some(&mut self.dc32))
    }
}

impl Rps {
    // 7.3.7 and 7.4.8. A slice can predict from any earlier set.
    pub(crate) fn parse(bits: &mut Bits, earlier: &[Rps], in_slice: bool) -> DecodeResult<Self> {
        let mut r = Self::default();
        if !earlier.is_empty() && bits.flag() {
            let back = if in_slice {
                bits.ue(earlier.len() as u32 - 1) as usize + 1
            } else {
                1
            };
            let sign = bits.flag();
            let mut shift = bits.ue(32767) as i32 + 1;
            bits.good()?;
            if sign {
                shift = -shift;
            }
            let reference = &earlier[earlier.len() - back];
            let negatives = reference.negative as usize;
            let n = negatives + reference.positive as usize;
            let mut used = 0_u32;
            let mut keep = 0_u32;
            for j in 0..=n {
                let current = bits.flag();
                used |= u32::from(current) << j;
                keep |= u32::from(current || bits.flag()) << j;
            }
            bits.good()?;

            // Walk the shifted entries from nearest to farthest on each side
            // of zero. Entry n represents the shift alone.
            let mut append = |j: usize, positive: bool| -> DecodeResult {
                let delta = if j == n { 0 } else { reference.delta[j] } + shift;
                if keep >> j & 1 == 0 || delta == 0 || (delta > 0) != positive {
                    return Ok(());
                }
                let index = (r.negative + r.positive) as usize;
                *r.delta.get_mut(index).ok_or(Status::Syntax)? = delta;
                r.used |= ((used >> j & 1) as u16) << index;
                if positive {
                    r.positive += 1
                } else {
                    r.negative += 1
                }
                Ok(())
            };
            for j in (negatives..n).rev().chain([n]).chain(0..negatives) {
                append(j, false)?;
            }
            for j in (0..negatives).rev().chain([n]).chain(negatives..n) {
                append(j, true)?;
            }
        } else {
            r.negative = bits.ue(16) as u8;
            r.positive = bits.ue(16 - u32::from(r.negative)) as u8;
            let mut delta = 0;
            for i in 0..r.negative + r.positive {
                if i == r.negative {
                    delta = 0;
                }
                let step = bits.ue(32767) as i32 + 1;
                delta += if i < r.negative { -step } else { step };
                r.delta[i as usize] = delta;
                r.used |= u16::from(bits.flag()) << i;
            }
            bits.good()?;
        }
        if r.delta.iter().any(|&delta| i16::try_from(delta).is_err()) {
            return Err(Status::Syntax);
        }
        Ok(r)
    }
}

impl Vui {
    fn parse(&mut self, b: &mut Bits, sub_layers: u8) {
        if b.flag() {
            self.aspect_idc = b.read(8) as u8;
            if self.aspect_idc == 255 {
                self.sar_width = b.read(16) as u16;
                self.sar_height = b.read(16) as u16;
            }
        }
        if b.flag() {
            b.flag();
        }
        if b.flag() {
            self.video_format = b.read(3) as u8;
            self.full_range = b.flag() as u8;
            if b.flag() {
                self.primaries = b.read(8) as u8;
                self.transfer = b.read(8) as u8;
                self.matrix = b.read(8) as u8;
            }
        }
        if b.flag() {
            self.chroma_loc_top = b.ue(5) as u8;
            self.chroma_loc_bottom = b.ue(5) as u8;
        }
        b.flag();
        self.field_seq = b.flag() as u8;
        b.flag();
        if b.flag() {
            for edge in &mut self.window {
                *edge = b.ue(65535);
            }
        }
        if b.flag() {
            self.has_timing = 1;
            self.tick = b.read(32);
            self.time_scale = b.read(32);
            if b.flag() {
                b.ue(ANY);
            }
            if b.flag() {
                b.hrd(true, sub_layers);
            }
        }
        if b.flag() {
            b.read(3);
            for bound in [4095, 16, 16, 15, 15] {
                b.ue(bound);
            }
        }
    }
}

impl Sps {
    pub(crate) fn parse(&mut self, b: &mut Bits, max_level: u32) -> DecodeResult {
        *self = Self::default();
        self.vps_id = b.read(4) as u8;
        self.max_sub_layers = b.read(3) as u8 + 1;
        b.flag();
        if self.max_sub_layers > 7 {
            return Err(Status::Syntax);
        }
        let profile = b.profile(self.max_sub_layers);
        self.id = b.ue(15) as u8;
        self.chroma_idc = b.ue(3) as u8;
        b.good()?;
        self.profile_idc = profile.idc;
        self.high_tier = profile.tier;
        self.level_idc = profile.level;
        if self.chroma_idc != 1 {
            return Err(Status::Chroma);
        }
        if profile.space != 0
            || (!(1..=3).contains(&profile.idc) && profile.compatible >> 28 & 7 == 0)
        {
            return Err(Status::Profile);
        }
        if u32::from(profile.level) > max_level {
            return Err(Status::Level);
        }
        let width = b.ue(ANY);
        let height = b.ue(ANY);
        if b.flag() {
            for edge in &mut self.crop {
                *edge = 2 * b.ue(32767);
            }
        }
        self.depth_luma = b.ue(8) as u8 + 8;
        self.depth_chroma = b.ue(8) as u8 + 8;
        b.good()?;
        if self.depth_luma != self.depth_chroma || !matches!(self.depth_luma, 8 | 10) {
            return Err(Status::BitDepth);
        }
        if !(16..=4096).contains(&width)
            || !(16..=4096).contains(&height)
            || width * height > 8_912_896
        {
            return Err(Status::Size);
        }
        if self.crop[0] + self.crop[1] >= width || self.crop[2] + self.crop[3] >= height {
            return Err(Status::Syntax);
        }
        self.width = width as u16;
        self.height = height as u16;
        self.log2_poc_lsb = b.ue(12) as u8 + 4;
        // Highest sub-layer wins because every temporal layer is decoded.
        for _ in b.ordering_layers(self.max_sub_layers) {
            let dpb = b.ue(15);
            let reorder = b.ue(dpb) as u8;
            if dpb + 1 < u32::from(self.max_dpb) || reorder < self.max_reorder {
                return Err(Status::Syntax);
            }
            self.max_dpb = dpb as u8 + 1;
            self.max_reorder = reorder;
            self.max_latency_plus1 = b.ue(ANY);
        }
        self.log2_min_cb = b.ue(3) as u8 + 3;
        let ctb = self.log2_min_cb + b.ue(3) as u8;
        self.log2_min_tb = b.ue(3) as u8 + 2;
        let max_tb = self.log2_min_tb + b.ue(3) as u8;
        b.good()?;
        if ctb > 6 || self.log2_min_tb >= self.log2_min_cb || max_tb > 5 || max_tb > ctb {
            return Err(Status::Syntax);
        }
        if ctb < 4 {
            return Err(Status::CtbSize);
        }
        if (width | height) & ((1 << self.log2_min_cb) - 1) != 0 {
            return Err(Status::Syntax);
        }
        self.log2_ctb = ctb;
        self.log2_max_tb = max_tb;
        self.ctb_cols = self.width.div_ceil(1 << ctb);
        self.ctb_rows = self.height.div_ceil(1 << ctb);
        self.depth_inter = b.ue(u32::from(ctb - self.log2_min_tb)) as u8;
        self.depth_intra = b.ue(u32::from(ctb - self.log2_min_tb)) as u8;
        self.scaling_enabled = b.flag() as u8;
        if self.scaling_enabled != 0 {
            self.scaling = Scaling::standard();
            if b.flag() {
                self.scaling.parse(b)?;
            }
        }
        self.amp = b.flag() as u8;
        self.sao = b.flag() as u8;
        self.pcm = b.flag() as u8;
        // The hardware word keeps the smallest legal values even without PCM.
        self.pcm_depth_luma = 1;
        self.pcm_depth_chroma = 1;
        self.log2_min_pcm = 3;
        self.log2_max_pcm = 3;
        if self.pcm != 0 {
            self.pcm_depth_luma = b.read(4) as u8 + 1;
            self.pcm_depth_chroma = b.read(4) as u8 + 1;
            self.log2_min_pcm = b.ue(2) as u8 + 3;
            self.log2_max_pcm = self.log2_min_pcm + b.ue(2) as u8;
            self.pcm_filter_off = b.flag() as u8;
            if self.pcm_depth_luma > self.depth_luma
                || self.pcm_depth_chroma > self.depth_chroma
                || self.log2_min_pcm < self.log2_min_cb.min(5)
                || self.log2_max_pcm > ctb.min(5)
            {
                return Err(Status::Syntax);
            }
        }
        self.rps_count = b.ue(64) as u8;
        b.good()?;
        for i in 0..self.rps_count as usize {
            self.rps.0[i] = Rps::parse(b, &self.rps.0[..i], false)?;
        }
        self.long_term = b.flag() as u8;
        if self.long_term != 0 {
            self.lt_count = b.ue(32) as u8;
            for i in 0..self.lt_count as usize {
                self.lt_lsb[i] = b.read(self.log2_poc_lsb) as u16;
                self.lt_used |= u32::from(b.flag()) << i;
            }
        }
        self.temporal_mvp = b.flag() as u8;
        self.strong_intra = b.flag() as u8;
        if b.flag() {
            self.vui.parse(b, self.max_sub_layers);
        }
        if b.flag() {
            let extension = b.read(8);
            if extension & 0xb0 != 0 {
                return Err(Status::Extension);
            }
            if extension & 0x40 != 0 {
                b.flag();
            }
        }
        b.good()?;
        self.valid = 1;
        Ok(())
    }
}

impl Pps {
    pub(crate) fn parse(&mut self, b: &mut Bits) -> DecodeResult {
        *self = Self::default();
        self.id = b.ue(63) as u8;
        self.sps_id = b.ue(15) as u8;
        self.dependent_slices = b.flag() as u8;
        self.output_flag = b.flag() as u8;
        self.extra_bits = b.read(3) as u8;
        self.sign_hiding = b.flag() as u8;
        self.cabac_init = b.flag() as u8;
        self.refs0 = b.ue(14) as u8 + 1;
        self.refs1 = b.ue(14) as u8 + 1;
        self.init_qp = (26 + b.se(-38, 25)) as i8;
        self.constrained_intra = b.flag() as u8;
        self.transform_skip = b.flag() as u8;
        self.cu_qp_delta = b.flag() as u8;
        if self.cu_qp_delta != 0 {
            self.qp_delta_depth = b.ue(3) as u8;
        }
        self.cb_offset = b.se(-12, 12) as i8;
        self.cr_offset = b.se(-12, 12) as i8;
        self.slice_chroma_qp = b.flag() as u8;
        self.weighted = b.flag() as u8;
        self.weighted_bi = b.flag() as u8;
        self.transquant_bypass = b.flag() as u8;
        self.tiles = b.flag() as u8;
        self.wavefront = b.flag() as u8;
        self.cols = 1;
        self.rows = 1;
        self.uniform = 1;
        b.good()?;
        if self.tiles != 0 && self.wavefront != 0 {
            return Err(Status::TilesAndWpp);
        }
        if self.tiles != 0 {
            let cols = b.ue(4095) as usize;
            let rows = b.ue(4095) as usize;
            b.good()?;
            if cols >= MAX_COLS || rows >= MAX_ROWS {
                return Err(Status::TileCount);
            }
            if cols == 0 && rows == 0 {
                return Err(Status::Syntax);
            }
            self.cols = cols as u8 + 1;
            self.rows = rows as u8 + 1;
            self.uniform = b.flag() as u8;
            if self.uniform == 0 {
                for width in &mut self.col_width[..cols] {
                    *width = b.ue(255) as u16 + 1;
                }
                for height in &mut self.row_height[..rows] {
                    *height = b.ue(255) as u16 + 1;
                }
            }
            self.across_tiles = b.flag() as u8;
        }
        self.across_slices = b.flag() as u8;
        if b.flag() {
            self.deblock_override = b.flag() as u8;
            self.deblock_off = b.flag() as u8;
            if self.deblock_off == 0 {
                self.beta = b.se(-6, 6) as i8;
                self.tc = b.se(-6, 6) as i8;
            }
        }
        self.scaling_present = b.flag() as u8;
        if self.scaling_present != 0 {
            self.scaling.parse(b)?;
        }
        self.lists_modification = b.flag() as u8;
        self.log2_merge = b.ue(4) as u8 + 2;
        self.header_extension = b.flag() as u8;
        if b.flag() && b.read(8) & 0xf0 != 0 {
            return Err(Status::Extension);
        }
        b.good()?;
        self.valid = 1;
        Ok(())
    }
}
