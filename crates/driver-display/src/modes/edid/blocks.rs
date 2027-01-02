//! Monitor records from vc_mailbox.cpp. The mailbox supplies each block in
//! discovery order and owns both the raw bytes and the cleared output record.

use super::{Detail, H_POS, HAS_DTD, Preference, Range, Timing, Timings, V_POS};
use crate::edid::{self, Descriptor, Diagnostic, ExtensionTiming, Vendor};
use crate::hdr;
use crate::scanout::Overscan;

#[repr(C)]
#[cfg_attr(test, derive(Default))]
pub struct EdidMode {
    pub valid: bool,
    pub manufacturer: [u8; 4],
    pub monitor_name: [u8; 14],
    pub serial_text: [u8; 14],
    pub blocks: u8,
    pub features: u8,
    pub native_w: u16,
    pub native_h: u16,
    pub product_id: u16,
    pub serial_number: u32,
    pub week_of_manufacture: u8,
    pub year_of_manufacture: u16,
    pub width: u32,
    pub height: u32,
    pub refresh_mhz: u32,
    pub width_cm: u32,
    pub height_cm: u32,
    pub interlaced: bool,
    pub min_vrefresh: u8,
    pub max_vrefresh: u8,
    pub max_hfreq_khz: u16,
    pub max_pclk_mhz: u16,
    pub max_tmds_mhz: u16,
    pub is_hdmi: bool,
    pub scdc_supported: bool,
    pub scan: Overscan,
    pub hdr: hdr::Sink,
    pub red_x: u32,
    pub red_y: u32,
    pub green_x: u32,
    pub green_y: u32,
    pub blue_x: u32,
    pub blue_y: u32,
    pub white_x: u32,
    pub white_y: u32,
    pub timings: Timings,
}

pub fn valid(block: &[u8; 128], base: bool) -> bool {
    (!base || block[..8] == edid::HEADER)
        && block.iter().fold(0u8, |sum, &byte| sum.wrapping_add(byte)) == 0
}

fn descriptor_text(text: &mut [u8; 14], bytes: &[u8]) {
    if text[0] != 0 {
        return;
    }
    let mut length = 0;
    for (index, (slot, &byte)) in text.iter_mut().zip(bytes).enumerate() {
        if byte == 0 || byte == b'\n' {
            break;
        }
        *slot = byte;
        if byte != b' ' {
            length = index + 1;
        }
    }
    if let Some(end) = text.get_mut(length) {
        *end = 0;
    }
}

impl EdidMode {
    // parse_edid_full in platform/bcm2712/vc_mailbox.cpp at 89c628d3.
    // The native caller clears the entire mode before checking its inputs.
    pub fn parse(
        &mut self,
        base: &[u8; 128],
        extension: Option<&[u8; 128]>,
        more: impl FnOnce(&mut Self, &[u8; 128], u32),
    ) -> bool {
        if !valid(base, true) {
            return false;
        }
        let mut preference = Preference::default();
        self.base(base, &mut preference);
        if let Some(extension) = extension {
            self.extension(extension, true);
            // Count extensions from the raw header even when the first
            // extension itself was rejected by the mode parser.
            let count = edid::block_count(base[126], extension.first_chunk());
            if count > 2 {
                more(self, extension, count);
            }
        }
        self.finish(base, &mut preference)
    }

    fn base(&mut self, block: &[u8; 128], preference: &mut Preference) {
        let manufacturer = u16::from_be_bytes([block[8], block[9]]);
        let letter = |shift: u32| b'@' + ((manufacturer >> shift) & 31) as u8;
        self.manufacturer = [letter(10), letter(5), letter(0), 0];
        self.product_id = u16::from_le_bytes([block[10], block[11]]);
        self.serial_number = u32::from_le_bytes([block[12], block[13], block[14], block[15]]);
        self.week_of_manufacture = block[16];
        self.year_of_manufacture = 1990 + u16::from(block[17]);
        preference.width_cm = block[21].into();
        preference.height_cm = block[22].into();
        self.features = block[24];
        self.scan = Overscan::PLAIN;

        // EDID packs the low two bits of each 10-bit CIE coordinate into
        // bytes 25 and 26. The monitor record uses 16.16 fixed point.
        let coordinate = |high: u8, low: u8| u32::from(high) << 8 | u32::from(low & 3) << 6;
        self.red_x = coordinate(block[27], block[25] >> 6);
        self.red_y = coordinate(block[28], block[25] >> 4);
        self.green_x = coordinate(block[29], block[25] >> 2);
        self.green_y = coordinate(block[30], block[25]);
        self.blue_x = coordinate(block[31], block[26] >> 6);
        self.blue_y = coordinate(block[32], block[26] >> 4);
        self.white_x = coordinate(block[33], block[26] >> 2);
        self.white_y = coordinate(block[34], block[26]);

        for descriptor in block[54..126].as_chunks::<18>().0 {
            match descriptor {
                [0, 0, 0, 0xfc, _, name @ ..] => descriptor_text(&mut self.monitor_name, name),
                [0, 0, 0, 0xff, _, serial @ ..] => descriptor_text(&mut self.serial_text, serial),
                [0, 0, 0, 0xfd, _, min, max, _, horizontal, clock, ..] => {
                    self.min_vrefresh = *min;
                    self.max_vrefresh = *max;
                    self.max_hfreq_khz = (*horizontal).into();
                    if *clock != 0 && *clock != 255 {
                        self.max_pclk_mhz = u16::from(*clock) * 10;
                    }
                }
                _ => self.timings.add_detailed(descriptor, Some(preference)),
            }
        }
    }

    pub fn extension(&mut self, block: &[u8; 128], first: bool) {
        // Only block one sets overscan. Later blocks have already passed
        // the mailbox checksum check before it increments the stored count.
        match block[0] {
            2 if !first || valid(block, false) => {
                if first {
                    self.scan = Overscan::read(block);
                }
                self.hdr.read(block);
                let offset = usize::from(block[2]);
                if let Some(data) = block[..127].get(4..offset) {
                    self.cea_data(data);
                    for descriptor in block[offset..127].as_chunks::<18>().0 {
                        self.timings.add_detailed(descriptor, None);
                    }
                }
            }
            0x70 if !first => edid::display_id(block, |descriptor| match descriptor {
                Descriptor::Native(size) => {
                    self.native_w = size.width;
                    self.native_h = size.height;
                }
                Descriptor::Timing(timing) => self.display_id_timing(&timing),
            }),
            _ => {}
        }
    }

    fn cea_data(&mut self, mut data: &[u8]) {
        let mut forum_limit = 0;
        while let [header, rest @ ..] = data {
            let Some((payload, next)) = rest.split_at_checked(usize::from(header & 31)) else {
                break;
            };
            data = next;
            match header >> 5 {
                2 => {
                    for &code in payload {
                        let vic = if code <= 64 || code >= 193 {
                            code & 127
                        } else {
                            code
                        };
                        self.timings.add_vic(vic);
                    }
                }
                3 => {
                    let block = edid::inspect_vendor(payload);
                    match block.kind {
                        Vendor::Legacy => {
                            self.is_hdmi = true;
                            let clock = u16::from(block.clock.value) * 5;
                            self.max_tmds_mhz = self.max_tmds_mhz.max(clock);
                            self.timings.hdmi_vics(payload);
                        }
                        Vendor::Forum if matches!(block.status, Diagnostic::Ok) => {
                            self.is_hdmi = true;
                            let rate = u16::from(block.rate.value) * 5;
                            let limit = if rate == 0 { 340 } else { rate };
                            self.scdc_supported = block.flags.value & 0x80 != 0
                                && (forum_limit == 0 || self.scdc_supported);
                            if forum_limit == 0 || limit < forum_limit {
                                forum_limit = limit;
                            }
                        }
                        _ => {}
                    }
                }
                _ => {}
            }
        }
        // Resolve legacy and Forum limits after the entire collection so
        // their order does not affect the high-rate extension.
        if forum_limit != 0
            && (forum_limit > 340 || self.max_tmds_mhz == 0 || forum_limit < self.max_tmds_mhz)
        {
            self.max_tmds_mhz = forum_limit;
        }
    }

    fn display_id_timing(&mut self, timing: &ExtensionTiming) {
        // The panel size survives even when its timing exceeds the link limit.
        if timing.preferred && self.native_w == 0 {
            self.native_w = timing.width;
            self.native_h = timing.height;
        }
        if timing.clock_khz > 600_000 {
            return;
        }
        let detail = Detail {
            h_blank: timing.h_blank,
            h_fp: timing.h_front,
            h_sw: timing.h_sync,
            v_blank: timing.v_blank,
            v_fp: timing.v_front,
            v_sw: timing.v_sync,
            pclk_hz: timing.clock_khz * 1000,
        };
        let timing = Timing::descriptor(
            timing.width,
            timing.height,
            detail,
            timing.h_positive,
            timing.v_positive,
        );
        self.timings.add(&timing);
    }

    fn finish(&mut self, base: &[u8; 128], preference: &mut Preference) -> bool {
        self.timings.high_rates(Range {
            max_hfreq_khz: self.max_hfreq_khz,
            max_pclk_mhz: self.max_pclk_mhz,
            max_tmds_mhz: self.max_tmds_mhz,
            max_vrefresh: self.max_vrefresh,
            scdc: self.scdc_supported,
        });
        self.timings.standard_and_established(base);
        let first = (self.timings.count != 0).then_some(&self.timings.entries[0]);
        self.valid = preference.finish(first);
        self.width = preference.width;
        self.height = preference.height;
        self.refresh_mhz = preference.refresh;
        self.width_cm = preference.width_cm;
        self.height_cm = preference.height_cm;
        self.valid
    }
}

impl Timing {
    #[inline]
    fn descriptor(
        width: u16,
        height: u16,
        detail: Detail,
        h_positive: bool,
        v_positive: bool,
    ) -> Self {
        let horizontal = u64::from(width) + u64::from(detail.h_blank);
        let vertical = u64::from(height) + u64::from(detail.v_blank);
        let refresh = (u64::from(detail.pclk_hz) * 1000)
            .checked_div(horizontal * vertical)
            .unwrap_or(0);
        Self {
            width,
            height,
            refresh: refresh as u32,
            detail,
            flags: HAS_DTD
                | if h_positive { H_POS } else { 0 }
                | if v_positive { V_POS } else { 0 },
            ..Self::default()
        }
    }
}

impl Timings {
    fn add_detailed(&mut self, bytes: &[u8; 18], preference: Option<&mut Preference>) {
        let Some(descriptor) = edid::detailed(bytes) else {
            return;
        };
        let h = descriptor.horizontal;
        let v = descriptor.vertical;
        if h.active == 0 || v.active == 0 || descriptor.flags & 0x80 != 0 {
            return;
        }
        let detail = Detail {
            h_blank: h.blank,
            h_fp: h.front,
            h_sw: h.sync,
            v_blank: v.blank,
            v_fp: v.front,
            v_sw: v.sync,
            pclk_hz: u32::from(descriptor.clock) * 10_000,
        };
        // The mailbox uses +H/-V when separate digital sync is unavailable.
        let separate = descriptor.flags & 0x18 == 0x18;
        let mut timing = Timing::descriptor(
            h.active,
            v.active,
            detail,
            !separate || descriptor.flags & 2 != 0,
            separate && descriptor.flags & 4 != 0,
        );
        if let Some(preference) = preference {
            preference.base(
                &mut timing,
                descriptor.width.into(),
                descriptor.height.into(),
            );
        }
        self.add(&timing);
    }

    fn hdmi_vics(&mut self, payload: &[u8]) {
        let [_, _, _, _, _, _, _, flags, data @ ..] = payload else {
            return;
        };
        if flags & 0x20 == 0 {
            return;
        }
        // Each advertised latency field occupies two bytes before HDMI video.
        let latency = (flags >> 6).count_ones() as usize * 2;
        let Some([_, lengths, vics @ ..]) = data.get(latency..) else {
            return;
        };
        for &vic in vics.iter().take(usize::from(lengths >> 5)) {
            self.add_vic(match vic {
                1 => 95,
                2 => 94,
                3 => 93,
                4 => 98,
                _ => continue,
            });
        }
    }

    fn standard_and_established(&mut self, base: &[u8; 128]) {
        for &[size, rate] in base[38..54].as_chunks::<2>().0 {
            if (size, rate) == (1, 1) || (size, rate) == (0, 0) {
                continue;
            }
            let width = (u32::from(size) + 31) * 8;
            let height = match rate >> 6 {
                0 => width * 10 / 16,
                1 => width * 3 / 4,
                2 => width * 4 / 5,
                _ => width * 9 / 16,
            };
            self.add_standard(width, height, (u32::from(rate & 63) + 60) * 1000);
        }
        for (byte, bit, width, height, refresh) in [
            (base[36], 0x01, 1280, 1024, 75_000),
            (base[36], 0x02, 1024, 768, 75_000),
            (base[36], 0x04, 1024, 768, 70_000),
            (base[36], 0x08, 1024, 768, 60_000),
            (base[36], 0x40, 800, 600, 75_000),
            (base[36], 0x80, 800, 600, 72_000),
            (base[35], 0x01, 800, 600, 60_000),
            (base[35], 0x04, 640, 480, 75_000),
            (base[35], 0x08, 640, 480, 72_000),
            (base[35], 0x20, 640, 480, 60_000),
        ] {
            if byte & bit != 0 {
                self.add_standard(width, height, refresh);
            }
        }
    }
}
