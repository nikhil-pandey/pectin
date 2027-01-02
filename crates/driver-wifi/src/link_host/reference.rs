//! Independent hosted reference for the firmware records, translated
//! from drivers/wifi/cyw43455_station.hpp at 6384fd56.
#![forbid(unsafe_code)]

use core::mem::MaybeUninit;

pub(crate) mod frames;
pub(crate) mod join;
pub(crate) mod scan;

pub(crate) fn pack_sae_result<'a>(
    command: &'a mut MaybeUninit<[u8; 60]>,
    ssid: &[u8],
    bssid: &[u8; 6],
    pmkid: Option<&[u8; 16]>,
) -> &'a mut [u8; 60] {
    let bytes = command.write([0; 60]);
    let result: u16 = if pmkid.is_some() { 4 } else { 3 };
    bytes[..2].copy_from_slice(&result.to_le_bytes());
    bytes[2..8].copy_from_slice(bssid);
    bytes[8..12].copy_from_slice(&(ssid.len() as u32).to_le_bytes());
    for (slot, byte) in bytes[12..44].iter_mut().zip(ssid) {
        *slot = *byte;
    }
    if let Some(id) = pmkid {
        bytes[44..].copy_from_slice(id);
    }
    bytes
}

pub(crate) fn pack_ccmp_key<'a>(
    command: &'a mut MaybeUninit<[u8; 164]>,
    bssid: Option<&[u8; 6]>,
    index: u32,
    key: Option<&[u8; 16]>,
    rsc: Option<&[u8; 6]>,
) -> &'a mut [u8; 164] {
    let bytes = command.write([0; 164]);
    bytes[..4].copy_from_slice(&index.to_le_bytes());
    if bssid.is_none() {
        bytes[116..120].copy_from_slice(&2u32.to_le_bytes());
    }
    if let Some(key) = key {
        bytes[4..8].copy_from_slice(&16u32.to_le_bytes());
        bytes[8..24].copy_from_slice(key);
        bytes[112..116].copy_from_slice(&4u32.to_le_bytes());
    }
    if let Some(sequence) = rsc {
        bytes[132..136].copy_from_slice(&1u32.to_le_bytes());
        bytes[140..144].copy_from_slice(&sequence[2..]);
        bytes[144..146].copy_from_slice(&sequence[..2]);
    }
    if let Some(peer) = bssid {
        bytes[156..162].copy_from_slice(peer);
    }
    bytes
}
