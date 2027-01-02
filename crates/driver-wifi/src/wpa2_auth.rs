//! WPA2 packet authentication from wifi_native_wpa2.cpp at d80e0da6.
//! The only HMAC keys used by the station are 16 and 32 bytes long.
#![forbid(unsafe_code)]

use crate::station::write_field;
use crate::wipe::{bytes, words};

fn compress(state: &mut [u32; 5], block: &[u8; 64]) {
    let mut schedule = [0u32; 80];
    for (word, chunk) in schedule.iter_mut().zip(block.as_chunks::<4>().0) {
        *word = u32::from_be_bytes(*chunk);
    }
    for i in 16..80 {
        schedule[i] = (schedule[i - 3] ^ schedule[i - 8] ^ schedule[i - 14] ^ schedule[i - 16])
            .rotate_left(1);
    }
    let [mut a, mut b, mut c, mut d, mut e] = *state;
    for (index, &word) in schedule.iter().enumerate() {
        let (function, constant) = match index {
            0..20 => ((b & c) | (!b & d), 0x5a82_7999),
            20..40 => (b ^ c ^ d, 0x6ed9_eba1),
            40..60 => ((b & c) | (b & d) | (c & d), 0x8f1b_bcdc),
            _ => (b ^ c ^ d, 0xca62_c1d6),
        };
        let next = a
            .rotate_left(5)
            .wrapping_add(function)
            .wrapping_add(e)
            .wrapping_add(constant)
            .wrapping_add(word);
        e = d;
        d = c;
        c = b.rotate_left(30);
        b = a;
        a = next;
    }
    for (slot, value) in state.iter_mut().zip([a, b, c, d, e]) {
        *slot = slot.wrapping_add(value);
    }
    words(&mut schedule);
}

// Both the inner and outer messages start with a full block of HMAC padding.
fn digest(pad: &[u8; 64], message: &[u8], result: &mut [u8; 20]) {
    let mut state = [
        0x6745_2301,
        0xefcd_ab89,
        0x98ba_dcfe,
        0x1032_5476,
        0xc3d2_e1f0,
    ];
    compress(&mut state, pad);
    let (blocks, tail) = message.as_chunks::<64>();
    for block in blocks {
        compress(&mut state, block);
    }
    let mut last = [0u8; 64];
    write_field(&mut last, tail);
    last[tail.len() & 63] = 0x80;
    if tail.len() >= 56 {
        compress(&mut state, &last);
        last.fill(0);
    }
    let bits = (message.len() as u64).wrapping_add(64).wrapping_mul(8);
    last[56..].copy_from_slice(&bits.to_be_bytes());
    compress(&mut state, &last);
    for (chunk, word) in result.as_chunks_mut::<4>().0.iter_mut().zip(&state) {
        *chunk = word.to_be_bytes();
    }
    words(&mut state);
    bytes(&mut last);
}

pub fn hmac<const N: usize>(key: &[u8; N], message: &[u8], result: &mut [u8; 20]) {
    const {
        assert!(N == 16 || N == 32);
    }
    let mut pad = [0x36u8; 64];
    for (slot, byte) in pad.iter_mut().zip(key) {
        *slot ^= byte;
    }
    let mut inner = [0; 20];
    digest(&pad, message, &mut inner);
    for slot in &mut pad {
        *slot ^= 0x36 ^ 0x5c;
    }
    digest(&pad, &inner, result);
    bytes(&mut inner);
    bytes(&mut pad);
}

// IEEE 802.11i PRF-384 orders the addresses and nonces independently.
pub fn derive_ptk(
    pmk: &[u8; 32],
    aa: &[u8; 6],
    spa: &[u8; 6],
    anonce: &[u8; 32],
    snonce: &[u8; 32],
    out: &mut [u8; 48],
) {
    let mut input = [0u8; 100];
    write_field(&mut input[..23], b"Pairwise key expansion\0");
    let (first, second) = if aa < spa { (aa, spa) } else { (spa, aa) };
    write_field(&mut input[23..29], first);
    write_field(&mut input[29..35], second);
    let (first, second) = if anonce < snonce {
        (anonce, snonce)
    } else {
        (snonce, anonce)
    };
    write_field(&mut input[35..67], first);
    write_field(&mut input[67..99], second);
    let mut block = [0; 20];
    for (index, target) in out.chunks_mut(20).enumerate() {
        input[99] = index as u8;
        hmac(pmk, &input, &mut block);
        write_field(target, &block);
    }
    bytes(&mut block);
    bytes(&mut input);
}

// Accumulate all differences before making the authentication decision.
pub fn equal<const N: usize>(expected: &[u8; N], actual: &[u8; N]) -> bool {
    let mut difference = 0;
    for (&left, &right) in expected.iter().zip(actual) {
        difference |= core::hint::black_box(left ^ right);
    }
    difference == 0
}

pub type Block = [u8; 16];
pub type Decrypt<'a> = dyn FnMut(&Block, &Block, &mut Block) -> bool + 'a;

// RFC 3394. Keep the unwrapped bytes local until the integrity check
// succeeds. The caller erases the full output buffer on either result.
pub fn unwrap<'a>(
    key: &Block,
    input: &[u8],
    scratch: &'a mut [u8; 256],
    decrypt: &mut Decrypt<'_>,
) -> Option<&'a [u8]> {
    if !(24..=256).contains(&input.len()) || !input.len().is_multiple_of(8) {
        return None;
    }
    let (initial, payload) = input.split_first_chunk::<8>()?;
    let plain = scratch.get_mut(..payload.len())?;
    write_field(plain, payload);
    let mut integrity = *initial;
    let mut block = [0; 16];
    let mut decoded = [0; 16];
    let mut counter = (payload.len() / 8 * 6) as u64;
    let mut success = true;
    'rounds: for _ in 0..6 {
        for segment in plain.as_chunks_mut::<8>().0.iter_mut().rev() {
            let prefix = u64::from_be_bytes(integrity) ^ counter;
            block[..8].copy_from_slice(&prefix.to_be_bytes());
            block[8..].copy_from_slice(segment);
            if !decrypt(key, &block, &mut decoded) {
                success = false;
                break 'rounds;
            }
            integrity.copy_from_slice(&decoded[..8]);
            segment.copy_from_slice(&decoded[8..]);
            counter = counter.wrapping_sub(1);
        }
    }
    success &= equal(&integrity, &[0xa6; 8]);
    bytes(&mut integrity);
    bytes(&mut block);
    bytes(&mut decoded);
    success.then_some(plain)
}
