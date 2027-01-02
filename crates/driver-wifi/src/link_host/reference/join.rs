//! Independent reference from cyw43455_station.hpp and cyw43455_link.cpp
//! at e41c679f. The hosted scanner supplies borrowed records.
#![forbid(unsafe_code)]

use crate::station::{ScanBss, StationBss};
use core::mem::MaybeUninit;

fn suites(data: &mut &[u8], suite: u8) -> bool {
    if data.len() < 2 {
        return false;
    }
    let count = usize::from(u16::from_le_bytes([data[0], data[1]]));
    if count == 0 || count > (data.len() - 2) / 4 {
        return false;
    }
    let end = 2 + count * 4;
    let mut found = false;
    for element in data[2..end].as_chunks::<4>().0 {
        found |= *element == [0, 15, 172, suite];
    }
    *data = &data[end..];
    found
}

pub(crate) fn rsn_personal(element: &[u8], sae: bool) -> bool {
    if element.len() < 20
        || element[0] != 48
        || usize::from(element[1]) + 2 != element.len()
        || element[2..8] != [1, 0, 0, 15, 172, 4]
    {
        return false;
    }
    let mut rest = &element[8..];
    if !suites(&mut rest, 4) || !suites(&mut rest, if sae { 8 } else { 2 }) {
        return false;
    }
    if rest.is_empty() {
        return !sae;
    }
    if rest.len() < 2 {
        return false;
    }
    let flags = u16::from_le_bytes([rest[0], rest[1]]);
    if !sae {
        return flags & 64 == 0;
    }
    if flags & 128 == 0 {
        return false;
    }
    if rest.len() == 2 {
        return true;
    }
    if rest.len() < 4 {
        return false;
    }
    let count = usize::from(u16::from_le_bytes([rest[2], rest[3]]));
    if count > (rest.len() - 4) / 16 {
        return false;
    }
    let tail = &rest[4 + count * 16..];
    tail.is_empty() || tail == [0, 15, 172, 6]
}

fn element(mut elements: &[u8], id: u8) -> &[u8] {
    while elements.len() >= 2 {
        let length = 2 + usize::from(elements[1]);
        if length > elements.len() {
            break;
        }
        if elements[0] == id {
            return &elements[..length];
        }
        elements = &elements[length..];
    }
    &[]
}

pub(crate) fn hidden_ssid(name: &[u8]) -> bool {
    name.iter().all(|byte| *byte == 0)
}

pub(crate) fn matches(bss: &ScanBss<'_>, name: &[u8], peer: &[u8; 6]) -> bool {
    bss.chanspec != 0
        && bss.ssid == name
        && bss.bssid[0] & 1 == 0
        && bss.bssid != &[0; 6]
        && (peer == &[0; 6] || peer == bss.bssid)
}

fn primary(chanspec: u16, mut channel: u8) -> u8 {
    if channel == 0 {
        let center = i32::from(chanspec & 255);
        let width = (chanspec >> 11) & 7;
        let sideband = i32::from((chanspec >> 8) & 7);
        if (2..=5).contains(&width) {
            let sub = 1 << (width - 2);
            if sideband < sub {
                let value = center + 4 * sideband - 2 * (sub - 1);
                if (1..=196).contains(&value) {
                    channel = value as u8;
                }
            }
        }
    }
    channel
}

pub(crate) fn select(
    selected: &mut StationBss,
    bss: &ScanBss<'_>,
    rank: u32,
    previous: Option<u32>,
    open: bool,
    sae: bool,
) -> bool {
    if rank == u32::MAX
        || previous.is_some_and(|last| rank > last || (rank == last && bss.rssi <= selected.rssi))
    {
        return false;
    }
    let rsn = if open {
        &[][..]
    } else {
        element(bss.information_elements, 48)
    };
    if !open && !rsn_personal(rsn, sae) {
        return false;
    }
    selected.bssid = *bss.bssid;
    selected.chanspec = bss.chanspec;
    selected.rssi = bss.rssi;
    selected.channel = primary(bss.chanspec, bss.control_channel);
    let ext = element(bss.information_elements, 244);
    selected.rsnxe_bytes = 0;
    if ext.len() <= 17 {
        selected.rsnxe_bytes = ext.len() as u8;
        for (slot, &byte) in selected.rsnxe.iter_mut().zip(ext) {
            slot.write(byte);
        }
    }
    selected.sae_h2e = ext.len() >= 3 && ext[2] & 32 != 0;
    selected.rsn_bytes = rsn.len() as u16;
    selected.rsn[..rsn.len()].copy_from_slice(rsn);
    true
}

pub(crate) fn station_join_chanspec(chanspec: u16, channel: u8) -> u16 {
    if chanspec & 0x3800 == 0x1000 {
        return chanspec;
    }
    let channel = primary(chanspec, channel);
    if channel == 0 {
        0
    } else {
        (chanspec & 0xc000) | 0x1000 | u16::from(channel)
    }
}

pub(crate) fn pack_station_join<'a>(
    output: &'a mut MaybeUninit<[u8; 70]>,
    ssid: &[u8],
    peer: &[u8; 6],
    chanspec: u16,
    channel: u8,
) -> &'a mut [u8; 70] {
    let join = output.write([0; 70]);
    join[..4].copy_from_slice(&(ssid.len() as u32).to_le_bytes());
    for (slot, &byte) in join[4..36].iter_mut().zip(ssid) {
        *slot = byte;
    }
    join[36] = 255;
    join[40..56].fill(255);
    join[56..62].copy_from_slice(peer);
    join[64] = 1;
    join[68..].copy_from_slice(&station_join_chanspec(chanspec, channel).to_le_bytes());
    join
}

pub(crate) fn pack_sae_events(mask: &mut [u8; 29], legacy: &[u8; 16]) {
    mask.fill(0);
    mask[..3].copy_from_slice(&[1, 3, 25]);
    mask[4..20].copy_from_slice(legacy);
    for event in [187, 188, 189] {
        mask[4 + event / 8] |= 1 << (event % 8);
    }
}
