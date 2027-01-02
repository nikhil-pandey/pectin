//! Three station cases from tests/wifi/test_wifi_native_wpa2.cpp at d80e0da6.
#![forbid(unsafe_code)]

use super::{Action, Response, Supplicant};
use crate::wpa2_auth::{derive_ptk, hmac};

const PMK: [u8; 32] = {
    let mut key = [0; 32];
    key[0] = 1;
    key[1] = 2;
    key[2] = 3;
    key
};
const ROUTER: [u8; 6] = [2, 0, 0, 0, 0, 1];
const STATION: [u8; 6] = [2, 0, 0, 0, 0, 2];
// The first RSN element the firmware sent, including its capabilities.
const SENT: [u8; 22] = [
    48, 20, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 4, 1, 0, 0, 0x0f, 0xac, 2, 0x0c, 0,
];

fn fixture() -> (Supplicant, Response) {
    let mut state = Supplicant {
        armed: false,
        have_message1: false,
        have_ptk: false,
        installed: false,
        have_replay: false,
        pmk: [0; 32],
        peer: [0; 6],
        station: [0; 6],
        snonce: [0; 32],
        anonce: [0; 32],
        kck: [0; 16],
        kek: [0; 16],
        tk: [0; 16],
        message1_replay: [0; 8],
        message1_version: 0,
        last_replay: [0; 8],
        association: [0; 257],
        association_len: 0,
        nonce_counter: 0,
    };
    assert!(state.arm(&PMK, &ROUTER, &STATION, &[], 1));
    let response = Response {
        action: Action::None,
        reply: [0; 370],
        len: 0,
        tk: [0; 16],
        gtk: [0; 16],
        rsc: [0; 8],
        gtk_index: 1,
        have_gtk: false,
    };
    (state, response)
}

fn message1(replay: u8) -> [u8; 113] {
    let mut frame = [0; 113];
    frame[..6].copy_from_slice(&STATION);
    frame[6..12].copy_from_slice(&ROUTER);
    frame[12..23].copy_from_slice(&[0x88, 0x8e, 2, 3, 0, 95, 2, 0, 0x8a, 0, 16]);
    frame[30] = replay;
    frame[31..63].fill(replay);
    frame
}

fn check_message2(result: &Response, message: &[u8; 113]) {
    let reply = &result.reply;
    assert_eq!(result.action, Action::SendM2);
    assert_eq!(result.len, 113 + SENT.len());
    assert_eq!(usize::from(reply[112]), SENT.len());
    assert_eq!(reply[113..result.len], SENT);
    assert_eq!(reply[23..31], message[23..31]);
    let mut ptk = [0; 48];
    derive_ptk(
        &PMK,
        &ROUTER,
        &STATION,
        message[31..63].try_into().unwrap(),
        reply[31..63].try_into().unwrap(),
        &mut ptk,
    );
    let mut signed = [0; 512];
    signed[..result.len - 14].copy_from_slice(&reply[14..result.len]);
    signed[81..97].fill(0);
    let mut mic = [0; 20];
    hmac(
        ptk.first_chunk::<16>().unwrap(),
        &signed[..result.len - 14],
        &mut mic,
    );
    assert_eq!(mic[..16], reply[95..111]);
}

#[test]
fn message1_before_association_request() {
    let (mut state, mut result) = fixture();
    let second = message1(2);
    let third = message1(3);
    for frame in [&message1(1), &second] {
        state.receive(frame, &mut |_, _, _| false, &mut result);
        assert_eq!(result.action, Action::None);
    }
    state.set_association(&SENT, &mut result);
    check_message2(&result, &second);
    state.receive(&third, &mut |_, _, _| false, &mut result);
    check_message2(&result, &third);
}

#[test]
fn message1_after_association_request() {
    let (mut state, mut result) = fixture();
    let message = message1(1);
    state.set_association(&SENT, &mut result);
    assert_eq!(result.action, Action::None);
    state.receive(&message, &mut |_, _, _| false, &mut result);
    check_message2(&result, &message);
}

#[test]
fn new_join_forgets_message1() {
    let (mut state, mut result) = fixture();
    state.receive(&message1(1), &mut |_, _, _| false, &mut result);
    assert_eq!(result.action, Action::None);
    assert!(state.arm(&PMK, &ROUTER, &STATION, &[], 2));
    state.set_association(&SENT, &mut result);
    assert_eq!(result.action, Action::None);
}
