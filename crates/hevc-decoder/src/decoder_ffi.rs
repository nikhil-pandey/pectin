//! Caller-owned decoder, output storage and FIFO in media/hevc/lib/hevcfe.h.
//! The native reference is linked separately or renamed for host comparisons.
#![allow(
    unsafe_code,
    reason = "Bind hevcfe.h and borrow caller-owned buffers for one call"
)]

use core::ffi::{CStr, c_char};
use core::mem::{MaybeUninit, align_of, offset_of, size_of};
use pectin_hevc_bitstream::{
    Config, DecodeResult, Decoder, Fifo, MAX_SLOTS, Output, Picture, Sps, Status, starts_picture,
};

#[repr(C)]
pub(crate) struct NativeFifo {
    entry: *mut MaybeUninit<u64>,
    capacity: u32,
    count: u32,
}

const _: () = {
    assert!(size_of::<NativeFifo>() == 16 && align_of::<NativeFifo>() == 8);
    assert!(offset_of!(NativeFifo, capacity) == 8);
    assert!(offset_of!(NativeFifo, count) == 12);
};

impl NativeFifo {
    /// # Safety
    /// A non-null aligned entry must cover capacity exclusively writable u64
    /// elements in one allocation disjoint from the FIFO header, decoder and NAL.
    unsafe fn borrow(&mut self) -> Option<Fifo<'_>> {
        if self.entry.is_null() || !self.entry.is_aligned() {
            return None;
        }
        // SAFETY: The caller reserves the entire allocation until the borrow
        // ends. A u32 count of u64s fits isize on the supported 64-bit targets.
        // The buffer is write-only and may initially be uninitialized.
        let entries =
            unsafe { core::slice::from_raw_parts_mut(self.entry, self.capacity as usize) };
        Some(Fifo {
            entries,
            count: &mut self.count,
        })
    }
}

fn status(result: DecodeResult) -> Status {
    result.err().unwrap_or(Status::Ok)
}

fn status_text(status: u32) -> &'static CStr {
    const TEXT: &[&CStr] = &[
        c"OK: accepted",
        c"SKIPPED: not decoded by rule: RASL after a random access point, other layer, or NAL without effect",
        c"E_ARGUMENT: caller error",
        c"E_STATE: call or NAL out of sequence",
        c"E_SYNTAX: truncated or malformed header, or value outside the standard",
        c"E_NEED_IRAP: waiting for a random access picture",
        c"E_NO_PARAMETER_SET: SPS or PPS not received",
        c"E_PARAMETER_CHANGE: SPS changed inside a coded video sequence",
        c"E_PROFILE: not Main, Main 10 or Main Still Picture",
        c"E_LEVEL: level above the configured limit",
        c"E_CHROMA: not 4:2:0",
        c"E_BIT_DEPTH: not 8/8 or 10/10 bit",
        c"E_SIZE: picture size outside the decoder range",
        c"E_CTB_SIZE: coding tree block smaller than 16",
        c"E_EXTENSION: range, 3D or screen content extension",
        c"E_TILES_AND_WPP: tiles together with wavefront",
        c"E_TILE_COUNT: more than 20x22 tiles",
        c"E_PARTITION: slice, tile or wavefront partition breaks the standard",
        c"E_SEGMENT_COUNT: more than 600 slice segments",
        c"E_SLICE_MISMATCH: slices of one picture disagree",
        c"E_MISSING_REFERENCE: a picture needed for prediction is absent",
        c"E_NO_MOTION: collocated picture has no stored motion vectors",
        c"E_NO_SLOT: no free frame slot: release one and send the NAL again",
        c"E_FIFO_FULL: command buffer too small",
        c"E_ADDRESS: buffer misaligned, out of range, too small or overlapping",
    ];
    TEXT.get(status as usize)
        .copied()
        .unwrap_or(c"unknown status")
}

// SAFETY: hevcfe.h returns a static C string. Accept unknown status codes too.
#[unsafe(no_mangle)]
pub extern "C" fn hfe_status_text(code: u32) -> *const c_char {
    status_text(code).as_ptr()
}

/// # Safety
/// Non-null storage must be aligned and exclusively writable for one decoder,
/// disjoint from the initialized immutable config. No prior state is required.
// SAFETY: The decoder is embedded in the engine or allocated with malloc.
// hevcfe.h gives its size and makes the caller responsible for its lifetime.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_init(
    storage: Option<&mut MaybeUninit<Decoder>>,
    config: Option<&Config>,
) -> Status {
    let (Some(storage), Some(config)) = (storage, config) else {
        return Status::Argument;
    };
    if !(1..=MAX_SLOTS as u32).contains(&config.slots) || config.max_level_idc > 186 {
        return Status::Argument;
    }
    // SAFETY: The complete decoder consists of integers, arrays and one bool.
    // All admit zero, and the caller granted exclusive storage. Initialize in
    // place to avoid materializing a 170 KiB temporary on the worker stack.
    let decoder = unsafe {
        storage.as_mut_ptr().write_bytes(0, 1);
        storage.assume_init_mut()
    };
    decoder.config = *config;
    if decoder.config.max_level_idc == 0 {
        decoder.config.max_level_idc = 153;
    }
    decoder.need_irap = 1;
    decoder.sequence_start = 1;
    Status::Ok
}

/// # Safety
/// If size exceeds two, nal must point to at least three readable bytes
/// which cannot change for the duration of this call.
// SAFETY: hfe_starts_picture is the three-byte probe used before hfe_nal.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_starts_picture(nal: *const u8, size: usize) -> bool {
    if size <= 2 || nal.is_null() {
        return false;
    }
    // SAFETY: The caller provides the three immutable bytes checked above.
    starts_picture(unsafe { &*nal.cast::<[u8; 3]>() })
}

/// # Safety
/// Non-null state must be aligned, initialized by hfe_init and exclusively
/// accessible during this call. A non-null nal must provide size immutable
/// bytes in one allocation. A supplied FIFO header must be initialized and
/// grant exclusive access to itself and capacity aligned writable entries
/// in one allocation. These regions must all be disjoint until return.
// SAFETY: The engine feeds one NAL at a time as specified in hevcfe.h.
// Nothing in Decoder retains pointers into the sample or the FIFO.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_nal(
    state: Option<&mut Decoder>,
    nal: *const u8,
    size: usize,
    iova: u64,
    fifo: Option<&mut NativeFifo>,
) -> Status {
    let Some(state) = state else {
        return Status::Argument;
    };
    if nal.is_null() || size > isize::MAX as usize {
        return Status::Argument;
    }
    // SAFETY: The checked length fits isize and the caller keeps these bytes
    // readable, contiguous and separate from both mutable borrows.
    let nal = unsafe { core::slice::from_raw_parts(nal, size) };
    // SAFETY: The caller grants exclusive access to the FIFO storage, if supplied.
    let mut fifo = fifo.and_then(|header| unsafe { header.borrow() });
    status(state.nal(nal, iova, fifo.as_mut()))
}

/// # Safety
/// Non-null state and FIFO have the same requirements as hfe_nal. A non-null
/// output must be aligned and exclusively writable for one picture, disjoint
/// from the state, FIFO and its entries. It need not be initialized.
// SAFETY: hevcfe.h takes one caller-owned picture, written only on success.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_finish(
    state: Option<&mut Decoder>,
    fifo: Option<&mut NativeFifo>,
    out: Option<&mut MaybeUninit<Picture>>,
) -> Status {
    let (Some(state), Some(fifo), Some(out)) = (state, fifo, out) else {
        return Status::Argument;
    };
    // SAFETY: The caller reserves the entries as for hfe_nal until this returns.
    let Some(mut fifo) = (unsafe { fifo.borrow() }) else {
        return Status::Argument;
    };
    match state.finish(&mut fifo) {
        Ok(picture) => {
            out.write(picture);
            Status::Ok
        }
        Err(error) => error,
    }
}

/// # Safety
/// The caller must exclusively lend an aligned, initialized decoder and
/// separate, aligned writable storage for one output until this call returns.
// SAFETY: hevcfe.h hands one queued output back to the engine by value.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_next_output(
    state: &mut Decoder,
    out: &mut MaybeUninit<Output>,
) -> bool {
    if let Some(output) = state.queue.pop() {
        out.write(output);
        true
    } else {
        false
    }
}

/// # Safety
/// The caller must exclusively lend an aligned, initialized decoder until return.
// SAFETY: The engine releases held slots by index as specified in hevcfe.h.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_release(state: &mut Decoder, slot: u32) -> Status {
    status(state.queue.release(slot))
}

/// # Safety
/// The caller must exclusively lend an aligned, initialized decoder until return.
// SAFETY: The hevcfe.h end-of-stream operation only mutates this decoder.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_flush(state: &mut Decoder) {
    state.flush();
}

/// # Safety
/// The caller must exclusively lend an aligned, initialized decoder until return.
// SAFETY: The hevcfe.h seek operation only mutates this decoder.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_resync(state: &mut Decoder) {
    state.resync();
}

/// # Safety
/// Lend an aligned, initialized decoder immutably for the call. Keep its
/// storage live and the returned SPS unchanged while reading through the
/// pointer. The engine may update unrelated fields such as config.slots.
// SAFETY: hevcfe.h lends the active parameter set within the caller's decoder.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn hfe_active_sps(state: &Decoder) -> *const Sps {
    if state.active_generation == 0 {
        core::ptr::null()
    } else {
        &state.sps[state.active_sps as usize]
    }
}
