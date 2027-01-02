//! Apple80211 event and query records for 26B131.
//! Station replies follow drivers/wifi/wifi_native_registry.cpp at fb64a6e.

use crate::apple::{BEACON_HEADER, BEACON_IE_MAX};
use crate::station::write_field;
use core::mem::MaybeUninit;

pub const BEACON_BYTES: usize = BEACON_HEADER + BEACON_IE_MAX;
// StationEndpoint retains up to 64 bytes of the 257-byte field in the reply.
pub const ACTIVE_RSN_BYTES: usize = 64;

#[repr(C)]
pub struct Rate {
    pub kind: u8,
    pub mcs: u8,
    pub streams: u8,
    pub width_mhz: u16,
    pub guard_ns: u16,
}

#[cfg(any(test, all(target_os = "none", not(feature = "debug-station"))))]
pub struct Quality {
    pub rssi: i16,
    pub noise: i16,
    pub tx_packets: u32,
    pub rx_packets: u32,
}

fn reply<const N: usize>(out: Option<&mut [MaybeUninit<u8>]>) -> Option<&mut [u8; N]> {
    let prefix = out?.first_chunk_mut::<N>()?;
    prefix.write_copy_of_slice(&[0; N]).try_into().ok()
}

pub fn capabilities(out: Option<&mut [MaybeUninit<u8>]>) -> bool {
    let Some(data) = reply::<28>(out) else {
        return false;
    };
    // CYW43455 station capabilities. Bit 46 enables asynchronous SCAN_DONE.
    data[0] = 1;
    data[4..7].copy_from_slice(&[0x4e, 0xe6, 0x61]);
    data[9] = 0x40;
    data[12..14].copy_from_slice(&[1, 2]);
    true
}

#[cfg(target_os = "none")]
fn result(status: u16, reason: u16) -> [u8; 4] {
    let [a, b] = status.to_le_bytes();
    let [c, d] = reason.to_le_bytes();
    [a, b, c, d]
}

#[cfg(target_os = "none")]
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

#[cfg(target_os = "none")]
pub fn association(data: &mut [u8; 28], status: u16, reason: u16, assoc: bool, peer: &[u8; 6]) {
    data[..4].copy_from_slice(&result(status, reason));
    data[4] = u8::from(assoc);
    crate::station::write_field(&mut data[5..11], peer);
    data[20..].copy_from_slice(&errors(status, reason));
}

#[cfg(target_os = "none")]
pub fn set_ssid(data: &mut [u8; 20], status: u16, reason: u16, peer: &[u8; 6]) {
    data[..4].copy_from_slice(&result(status, reason));
    crate::station::write_field(&mut data[4..10], peer);
    data[12..].copy_from_slice(&errors(status, reason));
}

#[cfg(target_os = "none")]
pub fn connect(data: &mut [u8; 164], status: u16, reason: u16, peer: &[u8; 6]) {
    data[..4].copy_from_slice(&result(status, reason));
    crate::station::write_field(&mut data[4..10], peer);
}

#[cfg(target_os = "none")]
pub fn link_status(data: &mut [u8; 16], peer: &[u8; 6], up: bool, reason: u32) {
    crate::station::write_field(&mut data[..6], peer);
    data[6] = u8::from(up);
    data[8] = if (1..=9).contains(&reason) {
        (reason - 1) as u8
    } else {
        0xff
    };
}

#[cfg(target_os = "none")]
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

pub fn mcs<'a>(out: &'a mut MaybeUninit<[u8; 8]>, rate: &Rate) -> &'a [u8; 8] {
    let data = out.write([0; 8]);
    if rate.kind != LEGACY {
        data[0] = 1;
        data[4] = rate.mcs;
    }
    data
}

pub fn vht_mcs<'a>(out: &'a mut MaybeUninit<[u8; 20]>, rate: &Rate) -> &'a [u8; 20] {
    let data = out.write([0; 20]);
    if rate.kind == VHT {
        data[0] = 1;
        data[4] = rate.mcs;
        data[8] = rate.streams;
        data[12..14].copy_from_slice(&rate.width_mhz.to_le_bytes());
        data[16..18].copy_from_slice(&rate.guard_ns.to_le_bytes());
    }
    data
}

pub fn availability(out: &mut MaybeUninit<[u8; 248]>, available: bool, reason: u32) {
    let data = out.write([0; 248]);
    data[0] = 3;
    data[8] = u8::from(available);
    data[16..20].copy_from_slice(&reason.to_le_bytes());
}

pub fn valid_dbm(dbm: i16) -> bool {
    (-127..=-1).contains(&dbm)
}

pub fn regulatory_country(code: &[u8; 2]) -> Option<[u8; 2]> {
    let [first, second] = code.map(|byte| byte.to_ascii_uppercase());
    (first.is_ascii_uppercase() && second.is_ascii_uppercase()).then_some([first, second])
}

pub fn bss_info(data: &mut [u8; BEACON_BYTES], beacon: &[u8], rssi: i16, noise: i16) {
    write_field(data, beacon);
    if valid_dbm(rssi) {
        data[0x30..0x34].copy_from_slice(&i32::from(rssi).to_le_bytes());
    }
    if valid_dbm(noise) {
        data[0x34..0x36].copy_from_slice(&noise.to_le_bytes());
        if valid_dbm(rssi) {
            data[0x36..0x38].copy_from_slice(&(rssi - noise).max(0).to_le_bytes());
        }
    }
}

pub fn traffic_counters(data: &mut [u8; 56], tx: u64, rx: u64, now_usec: u64) {
    data[16..24].copy_from_slice(&tx.to_le_bytes());
    data[24..32].copy_from_slice(&rx.to_le_bytes());
    data[48..56].copy_from_slice(&now_usec.wrapping_mul(1000).to_le_bytes());
}

pub fn extended_bss_info(data: &mut [u8; 548], chanspec: u16, rsn: &[u8]) {
    // apple80211_rate_set_data followed by single-stream HT and VHT MCS records.
    const OFDM_RATES: [u8; 8] = [6, 9, 12, 18, 24, 36, 48, 54];
    data[0] = 1;
    data[4] = OFDM_RATES.len() as u8;
    for (record, rate) in data[8..188]
        .as_chunks_mut::<12>()
        .0
        .iter_mut()
        .zip(OFDM_RATES)
    {
        record[0] = 1;
        record[4] = rate;
    }
    data[188] = 1;
    data[192] = 0xff;
    if chanspec & 0xc000 == 0xc000 {
        data[204] = 1;
        data[208] = 2;
    }
    write_field(&mut data[288..545], rsn);
}

pub fn rssi(out: Option<&mut [MaybeUninit<u8>]>, dbm: i16) -> bool {
    if !valid_dbm(dbm) {
        return false;
    }
    let Some(data) = reply::<52>(out) else {
        return false;
    };
    data[0] = 1;
    data[4] = 1;
    let measurement = i32::from(dbm).to_le_bytes();
    data[12..16].copy_from_slice(&measurement);
    data[28..32].copy_from_slice(&measurement);
    true
}

// WCLNetManager requires both the beacon and traffic indications.
#[cfg(any(test, all(target_os = "none", not(feature = "debug-station"))))]
pub fn quality(out: &mut MaybeUninit<[u8; 592]>, link: &Quality) -> bool {
    let data = out.write([0; 592]);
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
