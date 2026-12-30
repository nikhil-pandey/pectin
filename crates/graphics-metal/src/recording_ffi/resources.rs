//! The encoder owns two distinct collections. A used BO pins its first
//! named buffer. A mirror pins each buffer object until writeback.

use super::{List, Object, realloc};
use crate::recording::{Arguments, Backing, Buffer, Change, Draw, Grid, Indirect, Mapping, Role};
use core::ffi::c_void;
use core::mem::offset_of;
use core::slice;

type Retain = unsafe extern "C" fn(Object) -> Object;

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
    assert!(size_of::<Role>() == 4 && Role::Standard as u32 == 0);
    assert!(Role::WindowVertex as u32 == 1 && Role::WindowFragment as u32 == 2);
    assert!(Role::WindowIndex as u32 == 3);
    assert!(size_of::<Change>() == 4 && Change::Offset as u32 == 0 && Change::Stride as u32 == 1);
    assert!(size_of::<Mapping>() == 64 && align_of::<Mapping>() == 8);
    assert!(offset_of!(Mapping, backing) == 0 && offset_of!(Mapping, handle) == 12);
    assert!(offset_of!(Mapping, va) == 16 && offset_of!(Mapping, role) == 20);
    assert!(offset_of!(Mapping, offset) == 24 && offset_of!(Mapping, length) == 32);
    assert!(offset_of!(Mapping, contents) == 40 && offset_of!(Mapping, surface) == 48);
    assert!(offset_of!(Mapping, window_server) == 56 && offset_of!(Mapping, mirrored) == 57);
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
    if backing.track(window_server, mirrored) {
        // SAFETY: The native owner supplies a live buffer for this operation.
        unsafe { mirrors.note(object, retain) };
    }
}

impl Mirrors {
    /// # Safety
    /// The live buffer must support a synchronous, non-reentrant retain.
    unsafe fn note(&mut self, object: Object, retain: Retain) {
        if !self.buffers.items().contains(&object) {
            // SAFETY: Take one reference only after reserving the slot.
            self.buffers.append(8, || unsafe { retain(object) });
        }
    }
}

/// # Safety
/// Lend a live mapped buffer and an exclusive mirror set. Only failed
/// application index mappings omit the set. The native owner keeps any
/// CPU address and IOSurface alive through use. Retain and IOSurfaceGetID
/// must return synchronously without unwinding or reentering the encoder.
// SAFETY: The adapter retains the buffer and supplies its mapping by value.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_bind_buffer(
    mirrors: Option<&mut Mirrors>,
    object: Object,
    mapping: Mapping,
    retain: Retain,
    surface_id: unsafe extern "C" fn(Object) -> u32,
) -> Buffer {
    if let Some(mirrors) = mirrors
        && mapping
            .backing
            .track(mapping.window_server, mapping.mirrored)
    {
        // SAFETY: This buffer remains live until the native caller returns.
        unsafe { mirrors.note(object, retain) };
    }
    mapping.binding(|| {
        // SAFETY: Only WindowServer requests an ID for a live non-null surface.
        unsafe { surface_id(mapping.surface) }
    })
}

// SAFETY: Only copies the borrowed pointer. The caller owns the byte storage.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_inline_buffer(bytes: *const c_void, length: usize) -> Buffer {
    Buffer::inline(bytes, length)
}

/// # Safety
/// Lend one initialized, exclusive slot of the application render encoder.
// SAFETY: The native setter checks its buffer index before taking the slot.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_change_buffer(buffer: &mut Buffer, change: Change, value: usize) {
    buffer.change(change, value);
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
/// Lend the encoder's exclusive, disjoint sets, a live buffer and its successful
/// GPU mapping. The synchronous retain must not reenter the encoder. Refresh
/// borrowed GPU pointers after every call, even on failure.
// SAFETY: Both encoders keep the counted objects alive until rv_used_free.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_use_resource(
    used: &mut Used,
    mirrors: Option<&mut Mirrors>,
    object: Object,
    backing: Backing,
    handle: u32,
    va: u32,
    window_server: bool,
    retain: Retain,
) {
    let count = used.count as usize;
    if count != 0 {
        // SAFETY: Every counted slot was fully initialized below. End
        // this loan before either allocation can move.
        let gpu = unsafe { slice::from_raw_parts(used.gpu, count) };
        if gpu.iter().any(|buffer| buffer.handle == handle) {
            return;
        }
    }
    if used.count == used.capacity && !used.grow() {
        return;
    }
    let binding = Buffer::allocation(&backing, handle, va);
    // SAFETY: Each allocation contains one free slot. Take the single
    // reference only after both allocations have succeeded.
    unsafe {
        used.gpu.add(count).write(binding);
        used.objects.add(count).write(retain(object));
    }
    used.count += 1;
    // A successful non-direct mapping always has a mirror handle. Only
    // render tracks it now. Compute waits for an address-reading dispatch.
    if let Some(mirrors) = mirrors
        && backing.track(window_server, handle != 0)
    {
        // SAFETY: The first retain above pins the buffer independently.
        unsafe { mirrors.note(object, retain) };
    }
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
