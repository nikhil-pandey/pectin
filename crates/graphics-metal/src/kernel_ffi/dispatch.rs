//! The encoder owns each binding. Native projections only read ivars and
//! never submit work, message the object or reenter the Metal device.
use crate::kernel::dispatch::{self, Action, Builtin, Completion, Flush, Launch, Size};
use crate::recording::Backing;
use core::ffi::{CStr, c_char, c_void};
use core::mem::offset_of;

type Object = *mut c_void;
type Buffer = unsafe extern "C" fn(Object) -> Backing;

#[repr(C)]
struct Texture {
    handle: *const u32,
    surface: bool,
    parent: bool,
}

const _: () = {
    assert!(size_of::<Texture>() == 16 && align_of::<Texture>() == 8);
    assert!(offset_of!(Texture, handle) == 0 && offset_of!(Texture, surface) == 8);
    assert!(offset_of!(Texture, parent) == 9);
    assert!(size_of::<Flush>() == 196 && align_of::<Flush>() == 4);
    assert!(offset_of!(Flush, handles) == 0 && offset_of!(Flush, count) == 188);
    assert!(offset_of!(Flush, known) == 192);
    assert!(size_of::<Size>() == 24 && align_of::<Size>() == 8);
    assert!(offset_of!(Size, width) == 0 && offset_of!(Size, height) == 8);
    assert!(offset_of!(Size, depth) == 16);
    assert!(size_of::<Launch>() == 172 && align_of::<Launch>() == 4);
    assert!(offset_of!(Launch, groups) == 0 && offset_of!(Launch, group_size) == 12);
    assert!(offset_of!(Launch, threads) == 24 && offset_of!(Launch, lengths) == 36);
    assert!(offset_of!(Launch, image_width) == 160 && offset_of!(Launch, image_height) == 164);
    assert!(offset_of!(Launch, over_limit) == 168 && offset_of!(Launch, nonempty) == 169);
    assert!(
        size_of::<Action>() == 1 && size_of::<Completion>() == 17 && align_of::<Completion>() == 1
    );
    assert!(Action::Skip as u8 == 0 && Action::Stale as u8 == 1 && Action::CheckSeed as u8 == 2);
    assert!(Action::WriteMirror as u8 == 3 && Action::WriteGpu as u8 == 4);
    assert!(offset_of!(Completion, actions) == 0 && offset_of!(Completion, clean_writes) == 16);
    assert!(size_of::<Builtin>() == 32 && align_of::<Builtin>() == 4);
    assert!(offset_of!(Builtin, addresses) == 0 && offset_of!(Builtin, handles) == 12);
    assert!(offset_of!(Builtin, groups) == 24 && offset_of!(Builtin, slot) == 28);
    assert!(offset_of!(Builtin, bytes) == 29 && offset_of!(Builtin, saxpy) == 30);
    assert!(offset_of!(Builtin, run) == 31);
};

/// # Safety
/// Lend the encoder's live bindings and lengths. Projections must read
/// only the specified object and its retained root. Keep the handle of
/// each private texture stable until return.
// SAFETY: Unique native/dispatch.h entry. No object or pointer escapes.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_dispatch_flush(
    indirect: bool,
    textures: &[Object; 16],
    buffers: &[Object; 31],
    constants: &[usize; 31],
    texture: unsafe extern "C" fn(Object) -> Texture,
    buffer: Buffer,
) -> Flush {
    dispatch::flush(
        indirect,
        textures,
        buffers,
        constants,
        |&object| {
            if object.is_null() {
                return None;
            }
            // SAFETY: Each bound texture and any view root remain retained.
            let root = unsafe { texture(object) };
            Some(dispatch::texture_handle(root.surface, root.parent, || {
                // SAFETY: Only a private root reaches this read. Its
                // callback lent the aligned, initialized BO handle.
                unsafe { *root.handle }
            }))
        },
        |&object| {
            // SAFETY: A non-null buffer slot retains the projected buffer.
            (!object.is_null()).then(|| unsafe { buffer(object) })
        },
    )
}

// SAFETY: Unique native/dispatch.h entry with paired MTLSize layouts.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_dispatch_grid(threads: Size, group: Size) -> Size {
    threads.grid(group)
}

/// # Safety
/// Lend all 31 initialized threadgroup lengths and any supplied thread count.
// SAFETY: Unique native/dispatch.h entry. The returned launch contains only values.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_air_launch(
    grid: Size,
    group: Size,
    threads: Option<&Size>,
    limit: usize,
    lengths: &[usize; 31],
    image_width: usize,
    image_height: usize,
) -> Launch {
    dispatch::launch(
        grid,
        group,
        threads,
        limit,
        lengths,
        image_width,
        image_height,
    )
}

// SAFETY: Unique native/dispatch.h entry with checked action discriminants.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_air_complete(
    writes: u32,
    mirrors: u32,
    success: bool,
    window_server: bool,
) -> Completion {
    dispatch::complete(writes, mirrors, success, window_server)
}

/// # Safety
/// Lend a terminated name or null, retained buffer bindings and the encoder's
/// 12 inline slots and lengths. For the selected uniform binding the first
/// word must contain an initialized element count. The rest stays opaque.
// SAFETY: Unique native/dispatch.h entry. The caller keeps all bindings live.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_builtin_launch(
    name: *const c_char,
    width: usize,
    buffers: &[Object; 31],
    buffer: Buffer,
    lengths: &[usize; 12],
    bytes: *const [u8; 256],
) -> Builtin {
    // SAFETY: The pipeline retains its name through this call.
    let name = (!name.is_null()).then(|| unsafe { CStr::from_ptr(name) }.to_bytes());
    dispatch::builtin(
        name.unwrap_or_default(),
        width,
        |slot| {
            let object = buffers[slot];
            // SAFETY: The encoder owns this buffer until the dispatch ends.
            (!object.is_null()).then(|| unsafe { buffer(object) })
        },
        lengths,
        |slot| {
            // SAFETY: Slots 0, 1 or 3 with at least eight bytes have a
            // readable element count. Inline storage is byte-aligned.
            unsafe { bytes.add(slot).cast::<u32>().read_unaligned() }
        },
    )
}
