//! 26B131 WCL event order from drivers/wifi/wifi_native_boot.cpp at b0ef3e73.
//! The worker releases the station lock before delivering any of these events.
#![forbid(unsafe_code)]

use crate::reports;

#[repr(u32)]
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Notice {
    CountryChanged = 0,
    AssociationFailed = 1,
    Associated = 2,
    AssociatedAndConnected = 3,
    Connected = 4,
    HandshakeFailed = 5,
    Deauthenticated = 6,
    Disassociated = 7,
    LinkDown = 8,
}

pub fn notify(notice: Notice, peer: &[u8; 6], reason: u16, mut send: impl FnMut(u32, &[u8])) {
    use Notice::*;

    let mut link = [0; 16];
    let mut connect = [0; 164];
    match notice {
        CountryChanged => send(0x0b, &[]),
        AssociationFailed | Associated | AssociatedAndConnected => {
            let failed = notice == AssociationFailed;
            let status = u16::from(failed);
            let mut assoc = [0; 28];
            reports::association(&mut assoc, status, reason, true, peer);
            send(0xd3, &assoc);
            let mut ssid = [0; 20];
            reports::set_ssid(&mut ssid, status, reason, peer);
            send(0xd4, &ssid);
            if !failed {
                reports::link_status(&mut link, peer, true, 0);
                send(0xd8, &link);
            }
            // A successful association can precede the final connection event.
            if notice != Associated {
                reports::connect(&mut connect, status, reason, peer);
                send(0xd5, &connect);
            }
        }
        Connected | HandshakeFailed => {
            let failed = notice == HandshakeFailed;
            reports::connect(&mut connect, u16::from(failed), reason, peer);
            send(0xd5, &connect);
            if failed {
                reports::link_status(&mut link, peer, false, reason.into());
                send(0xd8, &link);
            }
        }
        Deauthenticated | Disassociated | LinkDown => {
            if notice != LinkDown {
                let mut event = [0; 20];
                reports::deauth(&mut event, reason, peer, notice == Deauthenticated);
                send(0xcb, &event);
            }
            reports::link_status(&mut link, peer, false, reason.into());
            send(0xd8, &link);
        }
    }
}
