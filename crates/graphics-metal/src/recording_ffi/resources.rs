//! The encoder owns two distinct collections. A used BO pins its first
//! named buffer. A mirror pins each buffer object until writeback.

mod mirrors;

use super::{List, Object, free, realloc, release_objects};
use crate::objc;
use crate::recording::render::{self, Area, Command, Direct};
use crate::recording::{Arguments, Backing, Buffer, Change, Draw, Grid, Indirect, Mapping, Role};
use core::mem::offset_of;
use core::slice;

unsafe extern "C" {
    fn IOSurfaceGetID(surface: Object) -> u32;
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
    assert!(size_of::<Area>() == 80 && align_of::<Area>() == 8);
    assert!(offset_of!(Area, width) == 0 && offset_of!(Area, height) == 4);
    assert!(offset_of!(Area, viewport) == 8 && offset_of!(Area, scissor) == 56);
    assert!(offset_of!(Area, has_scissor) == 72 && offset_of!(Area, cull_mode) == 73);
    assert!(size_of::<Direct>() == 64 && align_of::<Direct>() == 8);
    assert!(offset_of!(Direct, primitive) == 0 && offset_of!(Direct, start) == 8);
    assert!(offset_of!(Direct, count) == 16 && offset_of!(Direct, instances) == 24);
    assert!(offset_of!(Direct, base_instance) == 32 && offset_of!(Direct, index_type) == 40);
    assert!(offset_of!(Direct, base_vertex) == 48 && offset_of!(Direct, indexed) == 56);
    assert!(offset_of!(Direct, window) == 57);
    assert!(size_of::<Command>() == 80 && align_of::<Command>() == 8);
    assert!(offset_of!(Command, primitive) == 0 && offset_of!(Command, vertex_start) == 4);
    assert!(offset_of!(Command, vertex_count) == 8 && offset_of!(Command, instance_count) == 12);
    assert!(offset_of!(Command, base_instance) == 16 && offset_of!(Command, indexed) == 20);
    assert!(offset_of!(Command, index_type) == 21 && offset_of!(Command, index) == 24);
    assert!(offset_of!(Command, base_vertex) == 72);
};

// SAFETY: The adapter passes only initialized object fields by value.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_owned_buffer(backing: Backing) -> bool {
    backing.owned()
}

impl Mirrors {
    /// # Safety
    /// The live buffer must support a synchronous, non-reentrant retain.
    unsafe fn note(&mut self, object: Object) {
        if !self.buffers.items().contains(&object) {
            // SAFETY: Take one reference only after reserving the slot.
            self.buffers.append(8, || unsafe { objc::retain(object) });
        }
    }
}

/// # Safety
/// Lend a live mapped buffer and an exclusive mirror set. Only failed
/// application index mappings omit the set. The native owner keeps any
/// CPU address and IOSurface alive through use. Retain and IOSurfaceGetID
/// must return synchronously without unwinding or reentering the encoder.
unsafe fn bind_buffer(mirrors: Option<&mut Mirrors>, object: Object, mapping: &Mapping) -> Buffer {
    if let Some(mirrors) = mirrors
        && mapping
            .backing
            .track(mapping.window_server, mapping.mirrored)
    {
        // SAFETY: This buffer remains live until the native caller returns.
        unsafe { mirrors.note(object) };
    }
    mapping.binding(|| {
        // SAFETY: Only WindowServer requests an ID for a live non-null surface.
        unsafe { IOSurfaceGetID(mapping.surface) }
    })
}

/// # Safety
/// Supply a live shader buffer, its mapping and exclusive mirror set as
/// required by bind_buffer. Hold the binding through the consuming draw.
// SAFETY: The adapter retains the buffer and supplies its mapping by value.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_bind_buffer(
    mirrors: &mut Mirrors,
    object: Object,
    mapping: Mapping,
) -> Buffer {
    // SAFETY: Shader bindings always have a successful mapping.
    unsafe { bind_buffer(Some(mirrors), object, &mapping) }
}

/// # Safety
/// Any supplied viewport and scissor must be live, initialized and
/// immutable for this call. The native header checks both array layouts.
// SAFETY: Only WindowServer lends the optional native fields.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_render_area(
    width: u32,
    height: u32,
    requested_width: usize,
    requested_height: usize,
    viewport: Option<&[f64; 6]>,
    scissor: Option<&[usize; 4]>,
    cull_back: bool,
) -> Area {
    render::area(
        width,
        height,
        requested_width,
        requested_height,
        viewport,
        scissor,
        cull_back,
    )
}

/// # Safety
/// Supply an index mapping only for a live index buffer. Its owner,
/// exclusive mirrors and synchronous callbacks must satisfy bind_buffer.
/// On application mapping failure lend the buffer with no mirror set.
// SAFETY: The adapter completes the native mapping before this call and
// keeps the index resource alive through submission.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_direct_draw(
    draw: Direct,
    mirrors: Option<&mut Mirrors>,
    object: Object,
    mapping: Option<&Mapping>,
) -> Command {
    let index = mapping.map_or_else(Buffer::default, |mapping| {
        // SAFETY: Any supplied index follows the same ownership rules as
        // shader buffers. Only a successful mapping can add a mirror.
        unsafe { bind_buffer(mirrors, object, mapping) }
    });
    draw.command(index)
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
// SAFETY: Both encoders keep the counted objects alive until teardown.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_use_resource(
    used: &mut Used,
    mirrors: Option<&mut Mirrors>,
    object: Object,
    backing: Backing,
    handle: u32,
    va: u32,
    window_server: bool,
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
        used.objects.add(count).write(objc::retain(object));
    }
    used.count += 1;
    // A successful non-direct mapping always has a mirror handle. Only
    // render tracks it now. Compute waits for an address-reading dispatch.
    if let Some(mirrors) = mirrors
        && backing.track(window_server, handle != 0)
    {
        // SAFETY: The first retain above pins the buffer independently.
        unsafe { mirrors.note(object) };
    }
}

/// # Safety
/// Surrender an initialized mirror set after the last GPU writeback. No
/// caller may change it while the held objects are being released.
// SAFETY: native/recording.h declares one entry for all three encoder paths.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_free_mirrors(mirrors: *mut Mirrors) {
    // SAFETY: The caller owns the set. Each inserted object owns one
    // reference, and the pointer array is a libSystem allocation or null.
    unsafe {
        let objects = (*mirrors).buffers.items;
        release_objects(objects, (*mirrors).buffers.count);
        free(objects.cast());
        mirrors.write_bytes(0, 1);
    }
}

/// # Safety
/// Surrender the encoder's used set once no draw or dispatch can read it.
// SAFETY: native/recording.h declares the compute and render cleanup entry.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_free_used(used: *mut Used) {
    // SAFETY: Release only counted entries. Each array can have a distinct
    // capacity after failed growth and both belong to this encoder.
    unsafe {
        release_objects((*used).objects, (*used).count as usize);
        free((*used).objects.cast());
        free((*used).gpu.cast());
        used.write_bytes(0, 1);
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
