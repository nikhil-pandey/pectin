//! Deterministic radio and SDPCM reply queue from test_wifi_link.cpp at 88951d6f.
#![forbid(unsafe_code)]

use super::{BSSID, CHANNEL_100, SSID, header};
use std::collections::VecDeque;
use std::vec;
use std::vec::Vec;

pub(super) const ALL_CHANNELS: u32 = 36;
const SDPCM: usize = 12;
const BCDC: usize = 16;
const CONTROL: u8 = 0;
const EVENT: u8 = 1;
const DATA: u8 = 2;
const RSN: &[u8] = &[
    48, 20, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0, 0,
];

struct Packet {
    at: u64,
    bytes: Vec<u8>,
}

pub(super) struct Firmware {
    frames: VecDeque<Packet>,
    reading: Vec<u8>,
    read_offset: usize,
    credit: u8,
    pub deadline: u64,
    pub channel_us: u64,
    pub visible_from_scan: usize,
    pub scans: Vec<u32>,
    pub name: Vec<u8>,
    pub halt_report: bool,
    pub joins: u32,
    pub data_frames: u32,
    pub flow: u8,
    pub last_priority: u8,
}

impl Default for Firmware {
    fn default() -> Self {
        Self {
            frames: VecDeque::new(),
            reading: Vec::new(),
            read_offset: 0,
            credit: 8,
            deadline: 0,
            channel_us: 110_000,
            visible_from_scan: 0,
            scans: Vec::new(),
            name: SSID.to_vec(),
            halt_report: false,
            joins: 0,
            data_frames: 0,
            flow: 0,
            last_priority: 0,
        }
    }
}

impl Firmware {
    pub fn next_frame(&self) -> Option<u64> {
        self.frames.front().map(|p| p.at)
    }

    fn ready(&self, now: u64) -> bool {
        self.next_frame().is_some_and(|at| at <= now)
    }

    pub fn read32(&mut self, now: u64, address: u32) -> u32 {
        match address {
            0x20 => (u32::from(self.ready(now)) << 6) | (u32::from(self.halt_report) << 7),
            0x4c if self.halt_report => {
                self.halt_report = false;
                0x10
            }
            _ => 0,
        }
    }

    pub fn read(&mut self, now: u64, data: &mut [u8]) {
        if self.read_offset >= self.reading.len() {
            if !self.ready(now) {
                return;
            }
            self.reading = self.frames.pop_front().unwrap().bytes;
            self.read_offset = 0;
        }
        let remaining = &self.reading[self.read_offset..];
        let copied = remaining.len().min(data.len());
        data[..copied].copy_from_slice(&remaining[..copied]);
        self.read_offset += data.len();
    }

    fn push(&mut self, at: u64, channel: u8, body: &[u8]) {
        let mut bytes = Vec::with_capacity(SDPCM + body.len());
        bytes.extend_from_slice(&header((SDPCM + body.len()) as u16));
        bytes[5] = channel;
        bytes[8] = self.flow;
        bytes[9] = self.credit;
        bytes.extend_from_slice(body);
        // Equal timestamps retain issue order, including the final scan event.
        let later = self.frames.partition_point(|other| other.at <= at);
        self.frames.insert(later, Packet { at, bytes });
    }

    fn event(&mut self, at: u64, kind: u32, status: u32, payload: &[u8]) {
        let mut body = vec![0; 4 + 24 + 48 + payload.len()];
        body[0] = 0x20;
        let event = &mut body[4..];
        event[12..16].copy_from_slice(&[0x88, 0x6c, 0x80, 0x01]);
        event[20] = 0x10;
        event[21] = 0x18;
        event[23] = 1;
        let fields = &mut event[24..];
        fields[4..8].copy_from_slice(&kind.to_be_bytes());
        fields[8..12].copy_from_slice(&status.to_be_bytes());
        fields[20..24].copy_from_slice(&(payload.len() as u32).to_be_bytes());
        fields[24..30].copy_from_slice(&BSSID);
        fields[48..].copy_from_slice(payload);
        self.push(at, EVENT, &body);
    }

    fn scan_event(&mut self, at: u64, status: u32, id: u16, record: &[u8]) {
        let len = 12 + record.len();
        let mut result = vec![0; len];
        result[..4].copy_from_slice(&(len as u32).to_le_bytes());
        result[8..10].copy_from_slice(&id.to_le_bytes());
        result[10..12].copy_from_slice(&u16::from(!record.is_empty()).to_le_bytes());
        result[12..].copy_from_slice(record);
        self.event(at, 69, status, &result);
    }

    fn network(&self) -> Vec<u8> {
        let len = 128 + RSN.len();
        let mut bss = vec![0; len];
        bss[..4].copy_from_slice(&109u32.to_le_bytes());
        bss[4..8].copy_from_slice(&(len as u32).to_le_bytes());
        bss[8..14].copy_from_slice(&BSSID);
        bss[18] = self.name.len() as u8;
        bss[19..19 + self.name.len()].copy_from_slice(&self.name);
        bss[72..74].copy_from_slice(&CHANNEL_100.to_le_bytes());
        bss[78..80].copy_from_slice(&(-50i16).to_le_bytes());
        bss[88] = 100;
        bss[116..118].copy_from_slice(&128u16.to_le_bytes());
        bss[120..124].copy_from_slice(&(RSN.len() as u32).to_le_bytes());
        bss[128..].copy_from_slice(RSN);
        bss
    }

    pub fn command(&mut self, now: u64, frame: &[u8]) {
        self.credit = frame[4].wrapping_add(9);
        if frame[5] == DATA {
            self.last_priority = frame[13];
            self.data_frames += 1;
            let mut answer = [0; 4 + 60];
            answer[0] = 0x20;
            // Firmware returns credit on its next frame, after 5 ms.
            self.push(now + 5_000, DATA, &answer);
            return;
        }
        let (bcdc, data) = frame[SDPCM..].split_at(BCDC);
        let mut reply = [0; BCDC + 1500];
        reply[..BCDC].copy_from_slice(bcdc);
        reply[8..10].fill(0);
        reply[12..16].fill(0);
        self.push(now, CONTROL, &reply);
        if bcdc[..4] != 263u32.to_le_bytes() {
            return;
        }
        if data.starts_with(b"join\0") {
            self.joins += 1;
            self.event(now, 0, 0, &[]);
        }
        let Some(request) = data.strip_prefix(b"escan\0") else {
            return;
        };
        let id = u16::from_le_bytes(request[6..8].try_into().unwrap());
        let listed = u32::from_le_bytes(request[76..80].try_into().unwrap()) & 0xffff;
        let channels = if listed == 0 { ALL_CHANNELS } else { listed };
        self.scans.push(channels);
        let end = now + u64::from(channels) * self.channel_us;
        if self.visible_from_scan != 0 && self.scans.len() >= self.visible_from_scan {
            self.scan_event(end, 8, id, &self.network());
        }
        self.scan_event(end, 0, id, &[]);
    }
}
