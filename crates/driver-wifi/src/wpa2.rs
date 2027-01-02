//! CYW43455 WPA2 station, ported from drivers/wifi/wifi_native_wpa2.cpp
//! at d80e0da6. The worker holds the station through each synchronous call.
#![forbid(unsafe_code)]

use crate::station::write_field;
use crate::wipe::bytes;
use crate::wpa2_auth::{self, Block, Decrypt, derive_ptk, hmac};

pub const RSN_MAX: usize = 257;
const HEADER: usize = 113;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
#[repr(u8)]
pub enum Action {
    None,
    SendM2,
    InstallPtkGtkAndSendM4,
    InstallGtkAndSendG2,
    MicMismatch,
}

#[repr(C)]
pub struct Response {
    pub action: Action,
    pub reply: [u8; HEADER + RSN_MAX],
    pub len: usize,
    pub tk: Block,
    pub gtk: Block,
    pub rsc: [u8; 8],
    pub gtk_index: u8,
    pub have_gtk: bool,
}

#[repr(C)]
pub struct Supplicant {
    pub armed: bool,
    have_message1: bool,
    have_ptk: bool,
    installed: bool,
    have_replay: bool,
    pmk: [u8; 32],
    peer: [u8; 6],
    station: [u8; 6],
    snonce: [u8; 32],
    anonce: [u8; 32],
    kck: Block,
    kek: Block,
    tk: Block,
    message1_replay: [u8; 8],
    message1_version: u8,
    last_replay: [u8; 8],
    association: [u8; RSN_MAX],
    association_len: u16,
    nonce_counter: u32,
}

impl Supplicant {
    pub fn reset(&mut self) {
        self.armed = false;
        self.have_message1 = false;
        self.have_ptk = false;
        self.installed = false;
        self.have_replay = false;
        bytes(&mut self.pmk);
        bytes(&mut self.snonce);
        bytes(&mut self.anonce);
        bytes(&mut self.kck);
        bytes(&mut self.kek);
        bytes(&mut self.tk);
        self.peer.fill(0);
        self.station.fill(0);
        self.last_replay.fill(0);
        self.association.fill(0);
        self.association_len = 0;
        // The seed counter spans resets and subsequent joins.
    }

    pub fn arm(
        &mut self,
        pmk: &[u8; 32],
        peer: &[u8; 6],
        station: &[u8; 6],
        rsn: &[u8],
        seed: u64,
    ) -> bool {
        self.reset();
        if rsn.len() > RSN_MAX {
            return false;
        }
        write_field(&mut self.pmk, pmk);
        write_field(&mut self.peer, peer);
        write_field(&mut self.station, station);
        write_field(&mut self.association, rsn);
        self.association_len = rsn.len() as u16;

        self.nonce_counter = self.nonce_counter.wrapping_add(1);
        let mut input = [0; 28];
        input[..8].copy_from_slice(&seed.to_be_bytes());
        input[8..12].copy_from_slice(&self.nonce_counter.to_be_bytes());
        write_field(&mut input[12..18], peer);
        write_field(&mut input[18..24], station);
        let mut digest = [0; 20];
        input[24..].copy_from_slice(b"SNO1");
        hmac(pmk, &input, &mut digest);
        write_field(&mut self.snonce[..20], &digest);
        input[24..].copy_from_slice(b"SNO2");
        hmac(pmk, &input, &mut digest);
        write_field(&mut self.snonce[20..], &digest[..12]);
        bytes(&mut digest);
        self.armed = true;
        true
    }

    fn reply(&self, out: &mut Response, version: u8, info: u16, replay: &[u8; 8], action: Action) {
        let message2 = action == Action::SendM2;
        let count = if message2 { self.association_len } else { 0 };
        let Some(rsn) = self.association.get(..usize::from(count)) else {
            return;
        };
        let frame = &mut out.reply;
        let length = HEADER + rsn.len();
        frame[..HEADER].fill(0);
        write_field(&mut frame[..6], &self.peer);
        write_field(&mut frame[6..12], &self.station);
        frame[12..16].copy_from_slice(&[0x88, 0x8e, version.max(1), 3]);
        frame[16..18].copy_from_slice(&95u16.wrapping_add(count).to_be_bytes());
        frame[18] = 2;
        frame[19..21].copy_from_slice(&info.to_be_bytes());
        frame[23..31].copy_from_slice(replay);
        if message2 {
            write_field(&mut frame[31..63], &self.snonce);
        }
        frame[111..113].copy_from_slice(&count.to_be_bytes());
        write_field(&mut frame[HEADER..], rsn);
        let Some(signed) = frame.get(14..length) else {
            return;
        };
        let mut digest = [0; 20];
        hmac(&self.kck, signed, &mut digest);
        write_field(&mut frame[95..111], &digest[..16]);
        bytes(&mut digest);
        out.action = action;
        out.len = length;
    }

    fn answer_message1(&self, out: &mut Response) {
        self.reply(
            out,
            self.message1_version,
            0x010a,
            &self.message1_replay,
            Action::SendM2,
        );
    }

    // The association request and the first EAPOL message can arrive in
    // either order. Only reply with the RSN element actually sent.
    pub fn set_association(&mut self, rsn: &[u8], out: &mut Response) {
        out.action = Action::None;
        if !self.armed || rsn.is_empty() || rsn.len() > RSN_MAX {
            return;
        }
        write_field(&mut self.association, rsn);
        self.association_len = rsn.len() as u16;
        if self.have_message1 {
            self.answer_message1(out);
        }
    }

    fn message1(&mut self, message: &Message<'_>, out: &mut Response) {
        write_field(&mut self.anonce, message.nonce);
        let mut ptk = [0; 48];
        derive_ptk(
            &self.pmk,
            &self.peer,
            &self.station,
            &self.anonce,
            &self.snonce,
            &mut ptk,
        );
        write_field(&mut self.kck, &ptk[..16]);
        write_field(&mut self.kek, &ptk[16..32]);
        write_field(&mut self.tk, &ptk[32..]);
        bytes(&mut ptk);
        self.have_ptk = true;
        self.message1_replay = *message.replay;
        self.message1_version = message.version;
        self.have_message1 = true;
        if self.association_len != 0 {
            self.answer_message1(out);
        }
    }

    pub fn receive(&mut self, frame: &[u8], decrypt: &mut Decrypt<'_>, out: &mut Response) {
        out.action = Action::None;
        out.len = 0;
        out.have_gtk = false;
        if !self.armed {
            return;
        }
        let Some(message) = Message::parse(frame, &self.peer) else {
            return;
        };
        let info = message.info;
        let pairwise = info & 8 != 0;
        let install = info & 0x40 != 0;
        let mic = info & 0x100 != 0;
        let secure = info & 0x200 != 0;
        let encrypted = info & 0x1000 != 0;
        if pairwise && !mic && !install {
            self.message1(&message, out);
            return;
        }
        if !mic || !self.have_ptk || (self.have_replay && message.replay <= &self.last_replay) {
            return;
        }
        if message.eapol.len() > 512 {
            return;
        }
        if !message.authenticated(&self.kck) {
            out.action = Action::MicMismatch;
            return;
        }

        let wrapped = encrypted && message.data.len() >= 24;
        if pairwise {
            if !install || *message.nonce != self.anonce {
                return;
            }
        } else if !secure || !wrapped || !self.installed {
            return;
        }
        if wrapped {
            let mut plain = [0; 256];
            let decoded = wpa2_auth::unwrap(&self.kek, message.data, &mut plain, decrypt);
            let valid = decoded.is_some();
            out.have_gtk = decoded.is_some_and(|data| group_key(data, out));
            bytes(&mut plain);
            if !valid {
                if pairwise {
                    out.action = Action::MicMismatch;
                }
                return;
            }
            if !pairwise && !out.have_gtk {
                return;
            }
        }
        out.rsc = *message.rsc;
        self.last_replay = *message.replay;
        self.have_replay = true;
        if pairwise {
            write_field(&mut out.tk, &self.tk);
            self.installed = true;
            self.reply(
                out,
                message.version,
                0x010a | (info & 0x0200),
                message.replay,
                Action::InstallPtkGtkAndSendM4,
            );
        } else {
            self.reply(
                out,
                message.version,
                0x0302,
                message.replay,
                Action::InstallGtkAndSendG2,
            );
        }
    }
}

struct Message<'a> {
    version: u8,
    info: u16,
    replay: &'a [u8; 8],
    nonce: &'a [u8; 32],
    rsc: &'a [u8; 8],
    mic: &'a Block,
    data: &'a [u8],
    eapol: &'a [u8],
}

impl<'a> Message<'a> {
    fn parse(frame: &'a [u8], peer: &[u8; 6]) -> Option<Self> {
        let (header, rest) = frame.split_first_chunk::<HEADER>()?;
        if header[12..14] != [0x88, 0x8e]
            || header[6..12] != *peer
            || header[15] != 3
            || header[18] != 2
        {
            return None;
        }
        let body = usize::from(u16::from_be_bytes([header[16], header[17]]));
        let info = u16::from_be_bytes([header[19], header[20]]);
        // Only RSN descriptor version 2 and frames with the ACK flag.
        let length = usize::from(u16::from_be_bytes([header[111], header[112]]));
        if info & 7 != 2 || info & 0x80 == 0 || 95 + length > body {
            return None;
        }
        Some(Self {
            version: header[14],
            info,
            replay: header[23..].first_chunk()?,
            nonce: header[31..].first_chunk()?,
            rsc: header[79..].first_chunk()?,
            mic: header[95..].first_chunk()?,
            data: rest.get(..length)?,
            eapol: frame.get(14..18 + body)?,
        })
    }

    fn authenticated(&self, key: &Block) -> bool {
        let mut copy = [0u8; 512];
        write_field(&mut copy, self.eapol);
        copy[81..97].fill(0);
        let mut digest = [0; 20];
        let Some(signed) = copy.get(..self.eapol.len()) else {
            return false;
        };
        hmac(key, signed, &mut digest);
        let valid = digest
            .first_chunk()
            .is_some_and(|mic| wpa2_auth::equal(mic, self.mic));
        bytes(&mut digest);
        bytes(&mut copy);
        valid
    }
}

fn group_key(mut data: &[u8], out: &mut Response) -> bool {
    while let Some(([tag, size], body)) = data.split_first_chunk::<2>() {
        if *tag == 0xdd && *size == 0 {
            break;
        }
        let Some((element, next)) = body.split_at_checked(usize::from(*size)) else {
            break;
        };
        if *tag == 0xdd
            && let Some(kde) = element.first_chunk::<22>()
            && kde[..4] == [0, 0x0f, 0xac, 1]
        {
            out.gtk_index = kde[4] & 3;
            write_field(&mut out.gtk, &kde[6..]);
            return true;
        }
        data = next;
    }
    false
}

#[cfg(test)]
#[path = "tests/wpa2.rs"]
mod tests;
