//! The encoder owns two distinct collections. A used BO pins its first
//! named buffer. A mirror pins each buffer object until writeback.

use super::{List, Object, realloc};
use crate::recording::{Arguments, Backing, Draw, Grid, Indirect};
use core::ffi::c_void;
use core::mem::offset_of;
use core::slice;

type Retain = unsafe extern "C" fn(Object) -> Object;

// mfcs.h stores the same binding for direct and indirect buffer accesses.
// Only handle, va and owned_bo are populated in the indirect list.
#[repr(C)]
#[derive(Default)]
struct Buffer {
    handle: u32,
    va: u32,
    offset: u32,
    size: u32,
    bytes: *const c_void,
    bytes_len: u32,
    attr_stride: u32,
    surface_id: u32,
    owned_bo: u8,
    contents: *const c_void,
}

#[repr(C)]
struct Used {
    gpu: *mut Buffer,
    objects: *mut Object,
    count: u32,
    capacity: u32,
}

#[repr(C)]
struct Mirrors {
    buffers: List,
    uploaded: usize,
}

const _: () = {
    assert!(size_of::<Backing>() == 12 && align_of::<Backing>() == 4);
    assert!(offset_of!(Backing, handle) == 0 && offset_of!(Backing, va) == 4);
    assert!(offset_of!(Backing, no_copy) == 8 && offset_of!(Backing, imported) == 9);
    assert!(offset_of!(Backing, heap) == 10);
    assert!(size_of::<Buffer>() == 48 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, handle) == 0 && offset_of!(Buffer, va) == 4);
    assert!(offset_of!(Buffer, offset) == 8 && offset_of!(Buffer, size) == 12);
    assert!(offset_of!(Buffer, bytes) == 16 && offset_of!(Buffer, bytes_len) == 24);
    assert!(offset_of!(Buffer, attr_stride) == 28 && offset_of!(Buffer, surface_id) == 32);
    assert!(offset_of!(Buffer, owned_bo) == 36 && offset_of!(Buffer, contents) == 40);
    assert!(size_of::<Used>() == 24 && align_of::<Used>() == 8);
    assert!(offset_of!(Used, gpu) == 0 && offset_of!(Used, objects) == 8);
    assert!(offset_of!(Used, count) == 16 && offset_of!(Used, capacity) == 20);
    assert!(size_of::<Mirrors>() == 32 && align_of::<Mirrors>() == 8);
    assert!(offset_of!(Mirrors, buffers) == 0 && offset_of!(Mirrors, uploaded) == 24);
    assert!(size_of::<Indirect>() == 4 && Indirect::Dispatch as u32 == 0);
    assert!(Indirect::Draw as u32 == 1 && Indirect::Indexed as u32 == 2);
    assert!(size_of::<Arguments>() == 20 && align_of::<Arguments>() == 4);
    assert!(offset_of!(Arguments, words) == 0);
    assert!(size_of::<Grid>() == 16 && align_of::<Grid>() == 4);
    assert!(offset_of!(Grid, width) == 0 && offset_of!(Grid, height) == 4);
    assert!(offset_of!(Grid, depth) == 8 && offset_of!(Grid, active) == 12);
    assert!(size_of::<Draw>() == 24 && align_of::<Draw>() == 8);
    assert!(offset_of!(Draw, start) == 0 && offset_of!(Draw, count) == 8);
    assert!(offset_of!(Draw, instances) == 12 && offset_of!(Draw, base_vertex) == 16);
    assert!(offset_of!(Draw, base_instance) == 20);
};

// SAFETY: The adapter passes only initialized object fields by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_owned_buffer(backing: Backing) -> bool {
    backing.owned()
}

/// # Safety
/// Lend the exclusive zeroed or previously populated set and a live buffer.
/// Retain must return one owned reference without reentering the encoder.
// SAFETY: The split hook reads only the completed prefix between updates.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_note_mirror(
    mirrors: &mut Mirrors,
    object: Object,
    backing: Backing,
    window_server: bool,
    mirrored: bool,
    retain: Retain,
) {
    if backing.track(window_server, mirrored) && !mirrors.buffers.items().contains(&object) {
        // SAFETY: The buffer stays live through the synchronous retain.
        mirrors.buffers.append(8, || unsafe { retain(object) });
    }
}

impl Used {
    // Keep the first allocation even if the parallel object array fails
    // to grow. The render adapter refreshes its GPU pointer on every call.
    fn grow(&mut self) -> bool {
        let capacity = match self.capacity {
            0 => 16,
            old => match old.checked_mul(2) {
                Some(n) => n,
                None => return false,
            },
        };
        // SAFETY: Both slots start null and are owned by this encoder.
        // A u32 count of either 48- or 8-byte slots fits in isize on both
        // supported slices. Each realloc preserves the initialized prefix.
        unsafe {
            let gpu = realloc(self.gpu.cast(), capacity as usize * size_of::<Buffer>());
            if gpu.is_null() {
                return false;
            }
            self.gpu = gpu.cast();
            let objects = realloc(self.objects.cast(), capacity as usize * size_of::<Object>());
            if objects.is_null() {
                return false;
            }
            self.objects = objects.cast();
        }
        self.capacity = capacity;
        true
    }
}

/// # Safety
/// Lend the encoder's exclusive zeroed or previously populated set, a live
/// buffer and its GPU mapping. The synchronous retain must not reenter the
/// encoder. Refresh borrowed GPU pointers after every call, even on failure.
// SAFETY: Both encoders keep the counted objects alive until rv_used_free.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_use_resource(
    used: &mut Used,
    object: Object,
    backing: Backing,
    handle: u32,
    va: u32,
    retain: Retain,
) -> bool {
    let count = used.count as usize;
    if count != 0 {
        // SAFETY: Every counted slot was fully initialized below. End
        // this loan before either allocation can move.
        let gpu = unsafe { slice::from_raw_parts(used.gpu, count) };
        if gpu.iter().any(|buffer| buffer.handle == handle) {
            return false;
        }
    }
    if used.count == used.capacity && !used.grow() {
        return false;
    }
    let binding = Buffer {
        handle,
        va,
        owned_bo: u8::from(backing.owned()),
        ..Buffer::default()
    };
    // SAFETY: Each allocation contains one free slot. Take the single
    // reference only after both allocations have succeeded.
    unsafe {
        used.gpu.add(count).write(binding);
        used.objects.add(count).write(retain(object));
    }
    used.count += 1;
    true
}

// SAFETY: The three selectors supply the matching kind and byte bounds.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_indirect_bytes(kind: Indirect, length: usize, offset: usize) -> usize {
    kind.bytes(length, offset)
}

// SAFETY: The native adapter copies three words and zeroes the remaining two.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_indirect_dispatch(args: Arguments) -> Grid {
    args.dispatch()
}

// SAFETY: The adapter copies four or five words and zeroes any unused slot.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_indirect_draw(
    args: Arguments,
    indexed: bool,
    index_type: usize,
    offset: usize,
) -> Draw {
    args.draw(indexed, index_type, offset)
}
