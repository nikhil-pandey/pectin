//! Synchronous C linkage for SDIO, backplane, firmware and control adapters.
//! No Rust reference outlives a call or spans native ownership of a DMA buffer.
#![allow(
    unsafe_code,
    reason = "C linkage, synchronous bus reads, borrowed buffers and the kernel trap"
)]

use core::ffi::{CStr, c_char, c_void};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use core::slice;
use pectin_platform_firmware::{FDT_MAX, property, radio};

use crate::control::{self, Glom, Header};
use crate::firmware::{self, Descriptor};
use crate::sdio::{self, CisInfo, Core, Cores, Transfer};
use crate::station_ffi::ByteView;

const _: () = {
    assert!(size_of::<CisInfo>() == 8 && align_of::<CisInfo>() == 2);
    assert!(offset_of!(CisInfo, vendor) == 0 && offset_of!(CisInfo, device) == 2);
    assert!(offset_of!(CisInfo, block_size) == 4 && offset_of!(CisInfo, has_identity) == 6);
    assert!(size_of::<Core>() == 12 && align_of::<Core>() == 4);
    assert!(offset_of!(Core, registers) == 0 && offset_of!(Core, wrapper) == 4);
    assert!(offset_of!(Core, revision) == 8);
    assert!(size_of::<Cores>() == 52 && align_of::<Cores>() == 4);
    assert!(offset_of!(Cores, arm_cr4) == 0 && offset_of!(Cores, sdio) == 12);
    assert!(offset_of!(Cores, d11) == 24 && offset_of!(Cores, d11_count) == 48);
    assert!(size_of::<Transfer>() == 16 && align_of::<Transfer>() == 4);
    assert!(offset_of!(Transfer, argument) == 0 && offset_of!(Transfer, block_size) == 4);
    assert!(offset_of!(Transfer, blocks) == 8 && offset_of!(Transfer, mode) == 12);
    assert!(size_of::<Descriptor>() == 20 && align_of::<Descriptor>() == 4);
    assert!(offset_of!(Descriptor, bytes) == 0 && offset_of!(Descriptor, binary_bytes) == 4);
    assert!(offset_of!(Descriptor, nvram_bytes) == 8 && offset_of!(Descriptor, clm_bytes) == 12);
    assert!(offset_of!(Descriptor, crc32) == 16);
    assert!(size_of::<Header>() == 8 && align_of::<Header>() == 2);
    assert!(offset_of!(Header, size) == 0 && offset_of!(Header, channel) == 2);
    assert!(offset_of!(Header, offset) == 3 && offset_of!(Header, credit) == 4);
    assert!(offset_of!(Header, flow) == 5 && offset_of!(Header, descriptor) == 6);
    assert!(size_of::<Glom>() == 136 && align_of::<Glom>() == 4);
    assert!(offset_of!(Glom, segments) == 0 && offset_of!(Glom, count) == 128);
    assert!(offset_of!(Glom, bytes) == 132);
};

fn publish<T>(out: &mut MaybeUninit<T>, value: Option<T>) -> bool {
    if let Some(value) = value {
        out.write(value);
        true
    } else {
        false
    }
}

// SAFETY: native/sdio.hpp passes only scalar values.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_cmd5_functions(r4: u32) -> u32 {
    sdio::functions(r4)
}

// SAFETY: native/sdio.hpp passes the R4 word by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_cmd5_voltage(r4: u32) -> u32 {
    sdio::voltage(r4)
}

// SAFETY: Both CCCR bytes are passed by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_ddr50(revision: u8, uhs: u8) -> bool {
    sdio::ddr50(revision, uhs)
}

// SAFETY: Both clock rates are passed by value in Hz.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_clock(base: u32, hz: u32) -> u32 {
    sdio::clock(base, hz)
}

/// # Safety
/// Lend an aligned, exclusively writable argument word for the call.
// SAFETY: The CMD52 adapter lends its local argument by reference.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_direct(
    write: bool,
    function: u32,
    address: u32,
    value: u8,
    raw: bool,
    out: &mut MaybeUninit<u32>,
) -> bool {
    publish(out, sdio::direct(write, function, address, value, raw))
}

/// # Safety
/// Lend an aligned, exclusively writable Transfer for the call.
// SAFETY: Bcm2712Host::transfer retains the data buffer, DMA descriptors and MMIO.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_transfer(
    write: bool,
    function: u32,
    address: u32,
    increment: bool,
    blocks: bool,
    block_size: u32,
    size: usize,
    dma: bool,
    out: &mut MaybeUninit<Transfer>,
) -> bool {
    publish(
        out,
        sdio::transfer(
            sdio::Command {
                write,
                function,
                address,
                increment,
                blocks_mode: blocks,
            },
            block_size,
            size,
            dma,
        ),
    )
}

/// # Safety
/// Lend three aligned, initialized card records read-only for this call.
// SAFETY: The card probe owns all three records.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_matches_cis(
    common: &CisInfo,
    f1: &CisInfo,
    f2: &CisInfo,
) -> bool {
    sdio::matches(common, f1, f2)
}

/// The native host executes already planned requests, including response
/// checks and interrupt waits. Neither transaction re-enters the SDIO planner.
#[repr(C)]
pub struct Discovery {
    host: *mut c_void,
    cmd52: unsafe extern "C" fn(*mut c_void, u32, &mut u32) -> bool,
    read_word: unsafe extern "C" fn(*mut c_void, &Transfer, *mut u8) -> bool,
}

const _: () = {
    assert!(size_of::<Discovery>() == 24 && align_of::<Discovery>() == 8);
    assert!(offset_of!(Discovery, host) == 0 && offset_of!(Discovery, cmd52) == 8);
    assert!(offset_of!(Discovery, read_word) == 16);
};

impl Discovery {
    fn direct(&self, argument: u32) -> Option<u32> {
        let mut response = 0;
        // SAFETY: The native probe keeps the host live and writes the R5
        // response synchronously into this exclusive word.
        unsafe { (self.cmd52)(self.host, argument, &mut response) }.then_some(response)
    }

    fn word(&self, plan: &Transfer) -> Option<[u8; 4]> {
        let mut bytes = [0; 4];
        if plan.blocks != 1 || plan.block_size != bytes.len() as u32 {
            return None;
        }
        // SAFETY: The EROM reader supplies one four-byte PIO read. The host
        // borrows the descriptor and writes only these bytes before returning.
        unsafe { (self.read_word)(self.host, plan, bytes.as_mut_ptr()) }.then_some(bytes)
    }
}

/// # Safety
/// Lend a live exclusive SDIO host with synchronous, non-retaining callbacks
/// and separate exclusive storage for the diagnostic address and card record.
// SAFETY: Bcm2712Host::cis retains the host and both outputs through the call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_cis(
    probe: &Discovery,
    function: u32,
    address: &mut u32,
    out: &mut MaybeUninit<CisInfo>,
) -> bool {
    publish(out, sdio::cis(function, address, |arg| probe.direct(arg)))
}

/// # Safety
/// Keep the host and synchronous, non-retaining callbacks live throughout
/// enumeration. Lend the initialized window and zeroed scratch record exclusively.
/// Neither output may overlap the host or be accessed by the callbacks.
// SAFETY: Backplane lends its cached window separately from the SDIO host.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_cores(
    probe: &Discovery,
    window: &mut u32,
    erom: u32,
    found: &mut Cores,
) -> bool {
    sdio::cores(
        found,
        window,
        erom,
        |arg| probe.direct(arg),
        |plan| probe.word(plan),
    )
    .is_some()
}

type ReadWord = unsafe extern "C" fn(*mut c_void, u32) -> u32;

/// # Safety
/// Keep the reader and mapping live through the call. The callback must
/// synchronously read each requested aligned word, including a padded tail,
/// without unwinding. Lend a disjoint writable output allocation exclusively
/// for `size` bytes. The callback must not access that output.
// SAFETY: native/radio.hpp keeps the reader on its stack. Callers supply
// separate RAM for the HCD record, firmware scratch buffer or firmware tree.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_radio_copy_bytes(
    context: *mut c_void,
    read: ReadWord,
    offset: u32,
    dest: *mut MaybeUninit<u8>,
    size: u32,
) {
    if size == 0 {
        return;
    }
    // SAFETY: The caller owns the entire byte-aligned destination. It can be
    // uninitialized. A u32 byte count fits isize on the 64-bit driver target.
    let dest = unsafe { slice::from_raw_parts_mut(dest, size as usize) };
    // SAFETY: The reader is live and each aligned load intersects the requested range.
    radio::copy_bytes(|off| unsafe { read(context, off) }, offset, dest);
}

/// # Safety
/// Keep the reader and mapping live through the call. The callback must
/// synchronously read each aligned word covering `length` bytes, including
/// a padded tail, without unwinding.
// SAFETY: native/radio.hpp lends the reader on its stack for this call only.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_radio_firmware_crc32(
    context: *mut c_void,
    read: ReadWord,
    length: u32,
) -> u32 {
    // SAFETY: The reader is live and the final word includes any Stage 1 padding.
    radio::firmware_crc32(|off| unsafe { read(context, off) }, length)
}

/// # Safety
/// Lend 32 initialized bytes read-only when present and a separate aligned,
/// exclusively writable descriptor.
// SAFETY: The OSData owner retains the property through this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_firmware_descriptor(
    data: &[u8; 32],
    address: u32,
    capacity: u32,
    out: &mut MaybeUninit<Descriptor>,
) -> bool {
    publish(out, firmware::descriptor(data, address, capacity))
}

/// # Safety
/// Lend the bounded tree and two NUL-terminated strings read-only and a separate,
/// aligned writable size. Use any returned view only while the tree is live.
// SAFETY: native/board.hpp passes the copied firmware tree and strings from
// the caller or the tree. No pointer into the mapped device is borrowed.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_fdt_property(
    tree: *const u8,
    size: u32,
    path: *const c_char,
    key: *const c_char,
    length: &mut u32,
) -> *const u8 {
    *length = 0;
    if size as usize > FDT_MAX || path.is_null() || key.is_null() {
        return core::ptr::null();
    }
    // SAFETY: Native callers supply two live terminated strings.
    let path = unsafe { CStr::from_ptr(path) }.to_bytes();
    // SAFETY: The property name is a live terminated string, too.
    let key = unsafe { CStr::from_ptr(key) }.to_bytes();
    let copy = ByteView::new(tree, size as usize);
    // SAFETY: The caller holds this many bytes of the same immutable copy.
    let tree = unsafe { copy.as_slice() };
    let Some(value) = tree.and_then(|tree| property(tree, path, key)) else {
        return core::ptr::null();
    };
    *length = value.len() as u32;
    value.as_ptr()
}

/// # Safety
/// Lend an initialized tree copy read-only or pass null. The six-byte output
/// must be disjoint and exclusively writable for this call.
// SAFETY: read_wifi_mac owns the copy until it frees it after this call.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_board_mac(
    tree: *const u8,
    size: u32,
    out: &mut MaybeUninit<[u8; 6]>,
) -> bool {
    let copy = ByteView::new(tree, size as usize);
    // SAFETY: The caller retains the initialized firmware copy.
    publish(out, unsafe { copied_board_mac(copy) })
}

/// # Safety
/// A non-null view must name one initialized, immutable firmware copy.
pub(crate) unsafe fn copied_board_mac(copy: ByteView) -> Option<[u8; 6]> {
    if copy.count > FDT_MAX {
        return None;
    }
    // SAFETY: The caller lends the copy for this call. ByteView rejects null
    // for a nonempty tree without dereferencing the pointer.
    firmware::board_mac(unsafe { copy.as_slice() }?)
}

/// # Safety
/// Supply separate input and output ranges, each in one allocation, and a
/// six-byte address. Lend input and address read-only and output exclusively.
// SAFETY: upload reserves adjacent non-overlapping 4096-byte scratch areas.
// The packed output can be uninitialized on entry.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_nvram(
    out: *mut MaybeUninit<u8>,
    capacity: u32,
    input: *const u8,
    length: u32,
    mac: &[u8; 6],
) -> u32 {
    if out.is_null()
        || capacity as usize > firmware::NVRAM_MAX
        || length as usize > firmware::NVRAM_MAX
    {
        return 0;
    }
    // SAFETY: The caller supplies the exclusive output allocation, alignment one.
    let target = unsafe { slice::from_raw_parts_mut(out, capacity as usize) };
    let input = ByteView::new(input, length as usize);
    // SAFETY: A complete read initialized the input prefix.
    let source = unsafe { input.as_slice() };
    source
        .and_then(|source| firmware::nvram(target, source, mac))
        .unwrap_or(0)
}

// SAFETY: Native control code passes only byte counts by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_remaining(bytes: u32, capacity: u32) -> u32 {
    control::remaining(bytes, capacity)
}

// SAFETY: Native control code passes sequence and reported credit by value.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_wifi_credit(sequence: u8, reported: u8) -> u8 {
    control::credit(sequence, reported)
}

/// # Safety
/// Lend twelve exclusively writable bytes for the SDPCM header.
// SAFETY: native/control.hpp supplies the start of the transmit frame.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_pack_header(
    out: &mut MaybeUninit<[u8; 12]>,
    size: u16,
    sequence: u8,
) {
    control::pack_header(out.write([0; 12]), size, sequence)
}

/// # Safety
/// Lend a complete twelve-byte header and a disjoint aligned writable result.
// SAFETY: native/control.hpp checks the available length before borrowing.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_header(
    data: &[u8; 12],
    limit: u32,
    out: &mut MaybeUninit<Header>,
) -> bool {
    publish(out, control::header(data, limit))
}

/// # Safety
/// Lend the descriptor range in one allocation read-only and a separate
/// aligned, initialized Glom exclusively for this call.
// SAFETY: receive_glom supplies a zero-initialized local aggregate.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_glom_descriptor(
    data: *const u8,
    count: u32,
    glom: &mut Glom,
) -> bool {
    let packet = ByteView::new(data, if count > 128 { 0 } else { count as usize });
    // SAFETY: The native caller lends the descriptor from the current packet.
    let descriptor = unsafe { packet.as_slice() };
    glom.parse(descriptor.unwrap_or_default())
}

/// # Safety
/// Lend the initialized aggregate and the first glom.bytes bytes of the FIFO
/// read immutably and an aligned, disjoint, exclusively writable header.
// SAFETY: receive_glom waits for the read to complete before validation.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_validate_glom(
    buffer: *const u8,
    glom: &Glom,
    out: &mut MaybeUninit<Header>,
) -> bool {
    if glom.count == 0 || glom.bytes > control::GLOM_LIMIT {
        return false;
    }
    let packet = ByteView::new(buffer, glom.bytes as usize);
    // SAFETY: glom.bytes is the unpadded length of the completed read.
    let Some(buffer) = (unsafe { packet.as_slice() }) else {
        return false;
    };
    let Some(outer) = control::header(buffer, control::GLOM_LIMIT) else {
        return false;
    };
    out.write(outer);
    glom.validate(buffer, outer)
}

/// # Safety
/// Lend one complete twelve-byte header read-only and a separate aligned,
/// exclusively writable header result.
// SAFETY: The native adapter checks segment length and passes its first byte.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_subframe(
    data: &[u8; 12],
    segment: u32,
    out: &mut MaybeUninit<Header>,
) -> bool {
    let Some(frame) = control::header(data, 2048) else {
        return false;
    };
    out.write(frame);
    frame.subframe(segment as usize)
}

/// # Safety
/// Exclusively lend the sixteen bytes following the transmit SDPCM header.
// SAFETY: ControlLink::exchange reserves the complete BCDC header.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_pack_bcdc(
    out: &mut MaybeUninit<[u8; 16]>,
    command: u32,
    bytes: u32,
    id: u16,
    set: bool,
) {
    out.write(control::pack_bcdc(command, bytes, id, set));
}

/// # Safety
/// Lend the sixteen initialized header bytes immutably and an aligned,
/// exclusively writable, disjoint status word.
// SAFETY: native/control.hpp checks length and calls only after receive.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_wifi_match_bcdc(
    data: &[u8; 16],
    command: u32,
    id: u16,
    status: &mut MaybeUninit<u32>,
) -> bool {
    let Some((value, matched)) = control::match_bcdc(data, command, id) else {
        return false;
    };
    status.write(value);
    matched
}

#[cfg(target_os = "none")]
#[panic_handler]
fn panic(_: &core::panic::PanicInfo<'_>) -> ! {
    // SAFETY: The freestanding kernel cannot unwind. Trap again if resumed.
    // The production object check rejects reachable panic code.
    unsafe { core::arch::asm!("2: brk #0", "b 2b", options(noreturn, nostack)) }
}
