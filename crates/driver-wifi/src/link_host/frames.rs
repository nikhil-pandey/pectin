//! Original C++ SDPCM helpers, used only by the hosted comparison profile.
#![allow(
    unsafe_code,
    reason = "C++ constexpr functions with synchronous frame borrows"
)]

use crate::control::{Glom, Header};
use crate::station_ffi::{BdcFrame, ByteView, EscanTarget};
use core::mem::{MaybeUninit, offset_of};

const _: () = {
    assert!(size_of::<Header>() == 8 && align_of::<Header>() == 2);
    assert!(offset_of!(Header, size) == 0 && offset_of!(Header, channel) == 2);
    assert!(offset_of!(Header, offset) == 3 && offset_of!(Header, credit) == 4);
    assert!(offset_of!(Header, flow) == 5 && offset_of!(Header, descriptor) == 6);
    assert!(size_of::<Glom>() == 136 && align_of::<Glom>() == 4);
    assert!(offset_of!(Glom, segments) == 0 && offset_of!(Glom, count) == 128);
    assert!(offset_of!(Glom, bytes) == 132);
};

// SAFETY: test_wifi_link.cpp binds these exact function addresses and
// checks both output layouts. A C++ reference is passed by address.
unsafe extern "C" {
    static pectin_link_escan:
        unsafe extern "C" fn(*mut MaybeUninit<u8>, bool, u16, &EscanTarget) -> u32;
    static pectin_link_bdc: unsafe extern "C" fn(ByteView, &mut MaybeUninit<BdcFrame>) -> bool;
    static pectin_link_header: unsafe extern "C" fn(*mut u8, u16, u8);
    static pectin_link_bcdc: unsafe extern "C" fn(*mut u8, u32, u32, u16, bool);
    static pectin_link_match: unsafe extern "C" fn(*const u8, usize, u32, u16, &mut u32) -> bool;
    static pectin_link_parse: unsafe extern "C" fn(*const u8, usize, &mut Header, u32) -> bool;
    static pectin_link_remaining: extern "C" fn(u32, u32) -> u32;
    static pectin_link_descriptor: unsafe extern "C" fn(*const u8, u32, &mut Glom) -> bool;
    static pectin_link_validate: unsafe extern "C" fn(*const u8, &Glom, &mut Header) -> bool;
    static pectin_link_subframe: unsafe extern "C" fn(*const u8, u32, u32, &mut Header) -> bool;
}

pub(crate) fn credit(sequence: u8, reported: u8) -> u8 {
    // The original reference branch of ControlLink::update_credits.
    let advance = reported.wrapping_sub(sequence);
    if advance > 0x40 {
        return sequence.wrapping_add(2);
    }
    reported
}

pub(crate) fn remaining(bytes: u32, limit: u32) -> u32 {
    // SAFETY: The immutable function address takes only byte counts.
    unsafe { pectin_link_remaining(bytes, limit) }
}

pub(crate) fn header(bytes: &[u8], limit: u32) -> Option<Header> {
    let mut output = Header::default();
    // SAFETY: The parser checks the exact supplied length before reading.
    let ok = unsafe { pectin_link_parse(bytes.as_ptr(), bytes.len(), &mut output, limit) };
    ok.then_some(output)
}

pub(crate) fn descriptor(glom: &mut Glom, bytes: &[u8]) -> bool {
    let Ok(count) = u32::try_from(bytes.len()) else {
        return false;
    };
    // SAFETY: count covers this entire immutable view. The C++ parser
    // bounds the number of segments before writing to the separate result.
    unsafe { pectin_link_descriptor(bytes.as_ptr(), count, glom) }
}

pub(crate) fn aggregate(glom: &Glom, bytes: &[u8]) -> Option<Header> {
    let segments = glom.segments.get(..glom.count as usize)?;
    if *segments.first()? < 24
        || glom.bytes as usize > bytes.len()
        || segments
            .iter()
            .map(|&size| usize::from(size))
            .sum::<usize>()
            > bytes.len()
    {
        return None;
    }
    let mut output = Header::default();
    // SAFETY: The outer header and all segments fit the provided slice.
    // C++ checks the offset against the first segment before subtracting.
    let ok = unsafe { pectin_link_validate(bytes.as_ptr(), glom, &mut output) };
    ok.then_some(output)
}

pub(crate) fn subframe(bytes: &[u8]) -> Option<Header> {
    let mut output = Header::default();
    let size = u32::try_from(bytes.len()).ok()?;
    // SAFETY: The slice already starts at the offset of this segment.
    let ok = unsafe { pectin_link_subframe(bytes.as_ptr(), 0, size, &mut output) };
    ok.then_some(output)
}

pub(crate) fn pack_header(output: &mut [u8; 12], size: u16, sequence: u8) {
    // SAFETY: The reference fills exactly one SDPCM header.
    unsafe { pectin_link_header(output.as_mut_ptr(), size, sequence) };
}

pub(crate) fn pack_bcdc(command: u32, bytes: u32, id: u16, set: bool) -> [u8; 16] {
    let mut output = [0; 16];
    // SAFETY: The reference fills exactly one BCDC header.
    unsafe { pectin_link_bcdc(output.as_mut_ptr(), command, bytes, id, set) };
    output
}

pub(crate) fn match_bcdc(message: &[u8], command: u32, id: u16, status: &mut u32) -> bool {
    // SAFETY: The reference checks length before reading. The status is
    // a separate initialized word borrowed through this synchronous call.
    unsafe { pectin_link_match(message.as_ptr(), message.len(), command, id, status) }
}

pub(crate) fn parse_bdc(bytes: &[u8]) -> Option<crate::station::BdcFrame<'_>> {
    let mut output = MaybeUninit::uninit();
    // SAFETY: The reference reads this whole frame and writes a separate
    // result on success. Its Ethernet view borrows only the input frame.
    if !unsafe { pectin_link_bdc(bytes.into(), &mut output) } {
        return None;
    }
    // SAFETY: A successful parse initialized each field.
    let bdc = unsafe { output.assume_init() };
    let start = bytes.len().checked_sub(bdc.ethernet.count)?;
    let ethernet = bytes.get(start..)?;
    if ethernet.as_ptr() != bdc.ethernet.bytes {
        return None;
    }
    Some(crate::station::BdcFrame {
        ethernet,
        interface: bdc.interface,
        priority: bdc.priority,
    })
}

/// # Safety
/// The caller supplies a full-size disjoint request and lends each target
/// array and SSID immutably for the duration of the pack operation.
pub(crate) unsafe fn pack_escan(
    request: *mut MaybeUninit<u8>,
    version2: bool,
    id: u16,
    target: &EscanTarget,
) -> u32 {
    // SAFETY: The C++ target is passed by reference and the checked record
    // layout matches the view of the caller's arrays.
    unsafe { pectin_link_escan(request, version2, id, target) }
}
