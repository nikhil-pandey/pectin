//! Apple80211 event and query records for 26B131.

#[repr(C)]
pub struct Rate {
    pub kind: u8,
    pub mcs: u8,
    pub streams: u8,
    pub width_mhz: u16,
    pub guard_ns: u16,
}

#[repr(C)]
pub struct Quality {
    pub rssi: i16,
    pub noise: i16,
    pub tx_packets: u32,
    pub rx_packets: u32,
}

pub fn capabilities(data: &mut [u8; 28]) {
    // CYW43455 station capabilities. Bit 46 enables asynchronous SCAN_DONE.
    data[0] = 1;
    data[4..7].copy_from_slice(&[0x4e, 0xe6, 0x61]);
    data[9] = 0x40;
    data[12..14].copy_from_slice(&[1, 2]);
}

fn result(status: u16, reason: u16) -> [u8; 4] {
    let [a, b] = status.to_le_bytes();
    let [c, d] = reason.to_le_bytes();
    [a, b, c, d]
}

fn errors(status: u16, reason: u16) -> [u8; 8] {
    let mut data = [0; 8];
    if status != 0 {
        data[..4].copy_from_slice(&(0xe082_0400 | u32::from(status & 0xff)).to_le_bytes());
    }
    if reason != 0 {
        data[4..].copy_from_slice(&(0xe082_1000 + u32::from(reason)).to_le_bytes());
    }
    data
}

pub fn association(data: &mut [u8; 28], status: u16, reason: u16, assoc: bool, peer: &[u8; 6]) {
    data[..4].copy_from_slice(&result(status, reason));
    data[4] = u8::from(assoc);
    crate::station::write_field(&mut data[5..11], peer);
    data[20..].copy_from_slice(&errors(status, reason));
}

pub fn set_ssid(data: &mut [u8; 20], status: u16, reason: u16, peer: &[u8; 6]) {
    data[..4].copy_from_slice(&result(status, reason));
    crate::station::write_field(&mut data[4..10], peer);
    data[12..].copy_from_slice(&errors(status, reason));
}

pub fn connect(data: &mut [u8; 164], status: u16, reason: u16, peer: &[u8; 6]) {
    data[..4].copy_from_slice(&result(status, reason));
    crate::station::write_field(&mut data[4..10], peer);
}

pub fn link_status(data: &mut [u8; 16], peer: &[u8; 6], up: bool, reason: u32) {
    crate::station::write_field(&mut data[..6], peer);
    data[6] = u8::from(up);
    data[8] = if (1..=9).contains(&reason) {
        (reason - 1) as u8
    } else {
        0xff
    };
}

pub fn deauth(data: &mut [u8; 20], reason: u16, peer: &[u8; 6], deauth: bool) {
    data[8..10].copy_from_slice(&reason.to_le_bytes());
    crate::station::write_field(&mut data[10..16], peer);
    data[16] = u8::from(deauth);
}

pub fn channel(data: &mut [u8; 16], number: u32, flags: u32) {
    data[0] = 1;
    data[4] = 1;
    data[8..12].copy_from_slice(&number.to_le_bytes());
    data[12..].copy_from_slice(&flags.to_le_bytes());
}

pub fn rate(data: &mut [u8; 24], mbps: u32) {
    data[0] = 1;
    data[4] = 1;
    data[8..12].copy_from_slice(&mbps.to_le_bytes());
}

const LEGACY: u8 = 0;
const HT: u8 = 1;
const VHT: u8 = 2;

pub fn decode(word: u32) -> Rate {
    let width = (word >> 16) & 7;
    let mut rate = Rate {
        kind: LEGACY,
        mcs: 0,
        streams: 0,
        width_mhz: if (1..=4).contains(&width) {
            10 << width
        } else {
            0
        },
        guard_ns: 800,
    };
    match (word >> 24) & 7 {
        1 => {
            rate.kind = HT;
            rate.mcs = (word & 0x7f) as u8;
            if rate.mcs < 32 {
                rate.streams = rate.mcs / 8 + 1;
            }
        }
        2 => {
            rate.kind = VHT;
            rate.mcs = (word & 15) as u8;
            rate.streams = ((word >> 4) & 15) as u8;
        }
        _ => return rate,
    }
    if word & 0x80_0000 != 0 {
        rate.guard_ns = 400;
    }
    rate
}

pub fn mcs(data: &mut [u8; 8], rate: &Rate) {
    if rate.kind != LEGACY {
        data[0] = 1;
        data[4] = rate.mcs;
    }
}

pub fn vht_mcs(data: &mut [u8; 20], rate: &Rate) {
    if rate.kind == VHT {
        data[0] = 1;
        data[4] = rate.mcs;
        data[8] = rate.streams;
        data[12..14].copy_from_slice(&rate.width_mhz.to_le_bytes());
        data[16..18].copy_from_slice(&rate.guard_ns.to_le_bytes());
    }
}

pub fn availability(data: &mut [u8; 248], available: bool, reason: u32) {
    data[0] = 3;
    data[8] = u8::from(available);
    data[16..20].copy_from_slice(&reason.to_le_bytes());
}

pub fn valid_dbm(dbm: i16) -> bool {
    (-127..=-1).contains(&dbm)
}

pub fn rssi(data: &mut [u8; 52], dbm: i16) {
    data[0] = 1;
    data[4] = 1;
    let measurement = i32::from(dbm).to_le_bytes();
    data[12..16].copy_from_slice(&measurement);
    data[28..32].copy_from_slice(&measurement);
}

// WCLNetManager requires both the beacon and traffic indications.
pub fn quality(data: &mut [u8; 592], link: &Quality) -> bool {
    if !valid_dbm(link.rssi) {
        return false;
    }
    data[0] = 1;
    data[4..8].copy_from_slice(&i32::from(link.rssi).to_le_bytes());
    if valid_dbm(link.noise) {
        data[11] = 1;
        data[12..14].copy_from_slice(&(link.rssi - link.noise).max(0).to_le_bytes());
        data[14] = 1;
        data[16..18].copy_from_slice(&link.noise.to_le_bytes());
    }
    data[108..112].copy_from_slice(&link.tx_packets.to_le_bytes());
    data[116..120].copy_from_slice(&link.rx_packets.to_le_bytes());
    data[120] = 1; // Firmware reports the presence of beacons without a count.
    data[128] = 1;
    data[129] = 1;
    data[560] = 1;
    data[561] = 1;
    true
}
