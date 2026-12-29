//! The native mailbox and KMS adapters own device mappings and perform all I/O.
#![allow(
    unsafe_code,
    reason = "C linkage, EDID payload slices and synchronous native callbacks"
)]

use crate::ddc::{self, Bus};
use crate::edid::{self, Axis, Descriptor, DetailedTiming, ExtensionTiming, Size, VendorBlock};
use crate::hdr::{self, Sink};
#[cfg(not(target_os = "none"))]
use crate::scanout::Light;
use core::ffi::c_void;
use core::mem::{MaybeUninit, align_of, offset_of, size_of};

#[repr(C)]
pub struct Callbacks {
    context: *mut c_void,
    read: unsafe extern "C" fn(*mut c_void, u32) -> u32,
    write: unsafe extern "C" fn(*mut c_void, u32, u32),
    now: unsafe extern "C" fn(*mut c_void) -> u64,
    delay: unsafe extern "C" fn(*mut c_void, u32),
}

const _: () = {
    assert!(size_of::<Callbacks>() == 40 && align_of::<Callbacks>() == 8);
    assert!(offset_of!(Callbacks, read) == 8 && offset_of!(Callbacks, write) == 16);
    assert!(offset_of!(Callbacks, now) == 24 && offset_of!(Callbacks, delay) == 32);
    assert!(size_of::<Axis>() == 10 && offset_of!(Axis, border) == 8);
    assert!(size_of::<DetailedTiming>() == 28 && align_of::<DetailedTiming>() == 2);
    assert!(
        offset_of!(DetailedTiming, horizontal) == 2 && offset_of!(DetailedTiming, vertical) == 12
    );
    assert!(offset_of!(DetailedTiming, width) == 22 && offset_of!(DetailedTiming, flags) == 26);
    assert!(size_of::<Size>() == 4 && offset_of!(Size, height) == 2);
    assert!(size_of::<ExtensionTiming>() == 24 && align_of::<ExtensionTiming>() == 4);
    assert!(offset_of!(ExtensionTiming, width) == 4 && offset_of!(ExtensionTiming, height) == 12);
    assert!(
        offset_of!(ExtensionTiming, h_positive) == 20
            && offset_of!(ExtensionTiming, preferred) == 22
    );
    assert!(size_of::<VendorBlock>() == 20 && align_of::<VendorBlock>() == 1);
    assert!(offset_of!(VendorBlock, identifier) == 2 && offset_of!(VendorBlock, address) == 8);
    assert!(offset_of!(VendorBlock, clock) == 12 && offset_of!(VendorBlock, version) == 14);
    assert!(offset_of!(VendorBlock, rate) == 16 && offset_of!(VendorBlock, flags) == 18);
    assert!(size_of::<Sink>() == 7 && align_of::<Sink>() == 1);
    assert!(offset_of!(Sink, peak) == 4 && offset_of!(Sink, darkest) == 6);
};

impl Bus for Callbacks {
    fn read(&self, register: u32) -> u32 {
        // SAFETY: The live native mapping covers the command and reply registers.
        unsafe { (self.read)(self.context, register) }
    }
    fn write(&self, register: u32, value: u32) {
        // SAFETY: Only aligned DDC register offsets in the mapped controller are used.
        unsafe { (self.write)(self.context, register, value) }
    }
    fn now(&self) -> u64 {
        // SAFETY: The timer and context are valid until this transaction returns.
        unsafe { (self.now)(self.context) }
    }
    fn delay(&self, us: u32) {
        // SAFETY: The native delay object lives through the synchronous wait.
        unsafe { (self.delay)(self.context, us) }
    }
}

/// # Safety
/// Supply live, non-throwing callbacks for the DDC block and monotonic clock.
/// The reply and optional status must be writable and disjoint from the callbacks.
// SAFETY: monitor_controller.hpp borrows the mapping and output for one read.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_read_ddc(
    bus: &Callbacks,
    offset: u32,
    clock: u32,
    out: &mut [MaybeUninit<u8>; 32],
    last: Option<&mut MaybeUninit<u32>>,
) -> bool {
    let mut bytes = out.iter_mut();
    let result = ddc::read(bus, offset, clock, |word| {
        for byte in word.to_le_bytes() {
            if let Some(slot) = bytes.next() {
                slot.write(byte);
            }
        }
    });
    let Some((ok, status)) = result else {
        return false;
    };
    if let Some(last) = last {
        last.write(status);
    }
    ok
}

/// # Safety
/// All callbacks must be live, non-throwing and paired with the device and timer
/// until the transaction completes.
// SAFETY: The native adapter keeps the callback context on its stack.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_write_scdc(
    bus: &Callbacks,
    reg: u8,
    value: u8,
    clock: u32,
) -> bool {
    ddc::write(bus, reg, value, clock)
}

// SAFETY: The caller supplies the extension count and either null or an extension header.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_block_count(count: u8, extension: Option<&[u8; 7]>) -> u32 {
    edid::block_count(count, extension)
}

/// # Safety
/// The context must support synchronous non-throwing updates to the native size
/// or timing list. The callback must copy the timing before it returns, and
/// may not mutate the caller's EDID block.
// SAFETY: edid_extension.hpp keeps the visitor and EDID live through all descriptors.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_display_id(
    block: &[u8; 128],
    context: *mut c_void,
    visit: unsafe extern "C" fn(*mut c_void, Size, Option<&ExtensionTiming>),
) {
    edid::display_id(block, |item| {
        let (size, timing) = match &item {
            Descriptor::Native(size) => (
                Size {
                    width: size.width,
                    height: size.height,
                },
                None,
            ),
            Descriptor::Timing(timing) => (
                Size {
                    width: 0,
                    height: 0,
                },
                Some(timing),
            ),
        };
        // SAFETY: The borrowed timing is live until the synchronous visitor returns.
        unsafe { visit(context, size, timing) }
    });
}

// SAFETY: The native guard checks for 18 readable bytes and a separate output.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_detailed_timing(
    bytes: &[u8; 18],
    out: &mut MaybeUninit<DetailedTiming>,
) -> bool {
    let Some(timing) = edid::detailed(bytes) else {
        return false;
    };
    out.write(timing);
    true
}

/// # Safety
/// The caller must lend a non-null payload valid for len bytes (at most 31),
/// separate from the writable result.
// SAFETY: sink_caps.hpp checks both the payload pointer and the CTA length.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn pectin_display_inspect_vendor(
    payload: *const u8,
    len: usize,
    out: &mut MaybeUninit<VendorBlock>,
) {
    // SAFETY: The caller verified that this payload is wholly within the block.
    let bytes = unsafe { core::slice::from_raw_parts(payload, len) };
    out.write(edid::inspect_vendor(bytes));
}

// SAFETY: The caller lends the whole CTA block separately from its accumulator.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_hdr_sink(sink: &mut Sink, cta: &[u8; 128]) {
    sink.read(cta)
}

// SAFETY: The brightness code and nit count are integers.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_hdr_nits(code: u8) -> u32 {
    hdr::nits(code)
}

// SAFETY: The adapter lends all nine initialized words of a local packet image.
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_hdr_infoframe(peak: u8, image: &mut [u32; 9]) {
    hdr::infoframe(peak, image)
}

// SAFETY: The host pointer workload lends a matching immutable tint::Light.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_hdr_pointer(pixel: u32, white: u32, tint: &Light) -> u32 {
    hdr::pointer(pixel, white, tint)
}

// SAFETY: The host pointer workload lends a matching immutable tint::Light.
#[cfg(not(target_os = "none"))]
#[unsafe(no_mangle)]
pub extern "C" fn pectin_display_sdr_pointer(pixel: u32, tint: &Light) -> u32 {
    hdr::sdr_pointer(pixel, tint)
}
