//! Pass and texture exports in graphics/compiler/mfcs_pass.h and mfcs.h.
#![allow(
    unsafe_code,
    reason = "Native Metal pass descriptors and texture bindings"
)]

mod bounds;
mod counters;
#[cfg(native_depth_stencil)]
pub(crate) mod depth_stencil;
mod draw;
#[cfg(native_config_test)]
pub(crate) use draw::state::config::ConfigState;
#[cfg(native_mfcs_test)]
pub(crate) use draw::state::mfcs::DrawState;
#[cfg(native_pipeline_test)]
pub(crate) use draw::state::{FixtureInput, fixture_draw};
mod finish;
#[cfg(native_mip_cache)]
mod mip_cache;
#[cfg(native_open_passes)]
mod open_passes;
#[cfg(test)]
pub(crate) mod parity;
pub(crate) mod pending;
mod record;
mod start;
#[cfg(any(native_mfcs_test, all(native_pipeline_test, feature = "comparison")))]
pub(crate) use start::abort_pass;
#[cfg(any(native_pipeline_test, native_mfcs_test))]
pub(crate) use start::begin_pass;
#[cfg(not(feature = "comparison"))]
mod window;
pub(crate) mod wrappers;

use crate::pass::{Diagnostic, Pass, Texture};

#[cfg(native_mfcs_test)]
pub(crate) use finish::barrier;
#[cfg(any(native_pipeline_test, native_mfcs_test))]
pub(crate) use finish::end_pass;
#[cfg(any(native_mip_cache, native_shared_jobs))]
pub(crate) use finish::fixture_complete;

/// # Safety
/// Lend a disjoint diagnostic buffer of size writable bytes when nonempty.
/// Preserve the native snprintf prefix, terminator and untouched suffix.
pub(crate) unsafe fn report(error: *mut u8, size: usize, message: core::fmt::Arguments<'_>) {
    // SAFETY: Forward the same exclusive diagnostic span.
    unsafe { report_diagnostic(error, size, &crate::pass::error(message)) };
}

/// # Safety
/// Lend a writable span of size bytes separate from the diagnostic.
unsafe fn report_diagnostic(error: *mut u8, size: usize, diagnostic: &Diagnostic) {
    if size == 0 {
        return;
    }
    let text = &diagnostic.text;
    let len = text.iter().position(|&b| b == 0).unwrap_or(text.len());
    let count = len.min(size - 1);
    // SAFETY: The caller's writable span holds this prefix plus one NUL.
    unsafe {
        core::ptr::copy_nonoverlapping(text.as_ptr(), error, count);
        error.add(count).write(0);
    }
}

#[repr(C)]
struct StencilLayout {
    stride: u32,
    padded: u32,
    xor: bool,
}

const _: () = {
    use core::mem::offset_of;
    assert!(size_of::<StencilLayout>() == 12 && align_of::<StencilLayout>() == 4);
    assert!(offset_of!(StencilLayout, stride) == 0 && offset_of!(StencilLayout, padded) == 4);
    assert!(offset_of!(StencilLayout, xor) == 8);
};

// SAFETY: Unique value-only implementation of the Mesa layout query in mfcs_pass.h.
#[unsafe(no_mangle)]
extern "C" fn pectin_stencil_layout(width: u32, height: u32) -> StencilLayout {
    use pectin_graphics_layout::image::{UIF_XOR, format::S8, uif_level};
    let level = uif_level(width, height, S8);
    StencilLayout {
        stride: level.stride,
        padded: level.padded_height,
        xor: level.tiling == UIF_XOR,
    }
}

/// # Safety
/// Supply one initialized mode block and its zero-filled, synchronized GPU
/// allocation. Each active slot in results must provide eight writable bytes
/// disjoint from both inputs and initialized when accumulating. No alignment
/// is required. The native pass owner excludes concurrent access.
unsafe fn read_visibility(
    modes: &[u8; crate::pass::COUNTERS],
    gpu: &[u8; crate::pass::COUNTER_BYTES],
    results: *mut u8,
    add: bool,
) {
    crate::pass::visibility(modes, gpu, |slot, boolean, count| {
        // SAFETY: Only slots checked at counter allocation are marked active.
        // In overwrite mode the previous result may be uninitialized.
        unsafe {
            let dst = results.add(slot * 8).cast::<u64>();
            let previous = if add { dst.read_unaligned() } else { 0 };
            dst.write_unaligned(crate::pass::accumulate(previous, boolean, count));
        }
    });
}

use crate::resources::{self, Binding};
use core::ffi::c_void;

/// # Safety
/// Lend one immutable, aligned wrapper chunk under the compiler lock.
/// The disjoint, writable output has space for one value per wrapper.
/// Both pointers are non-null even for empty chunks.
unsafe fn binding_plan<T>(
    wrappers: *const Binding,
    count: u32,
    output: *mut core::mem::MaybeUninit<T>,
    plan: impl Fn(&Binding) -> Option<T>,
) -> u32 {
    // SAFETY: The caller lends the initialized prefix and disjoint output.
    let bindings = unsafe { core::slice::from_raw_parts(wrappers, count as usize) };
    // SAFETY: The output can receive all count items, including duplicates.
    let slots = unsafe { core::slice::from_raw_parts_mut(output, count as usize) };
    let mut used = 0;
    for (slot, value) in slots.iter_mut().zip(bindings.iter().filter_map(plan)) {
        slot.write(value);
        used += 1;
    }
    used
}

use crate::pass::params;
use crate::texture::SLOTS;
use core::mem::MaybeUninit;

type Textures = [MaybeUninit<Texture>; SLOTS];
/// # Safety
/// The selected stencil slot must initialize width, height and kind.
unsafe fn stencil_layout(texture: *const Texture) -> u32 {
    // SAFETY: Only the three required fields are accessed.
    unsafe {
        pectin_graphics_layout::image::stencil_layout(
            (*texture).width,
            (*texture).height,
            (*texture).kind == crate::pass::TEX_2D_MS,
        )
    }
}

/// # Safety
/// Supply an immutable slot with an initialized format and either a raster
/// pitch or the stencil layout inputs. The query must be synchronous,
/// read-only, non-unwinding and retain no pointer.
unsafe fn layout_pitch(texture: *const Texture, uif: &impl Fn(*const Texture) -> u32) -> u32 {
    params::pitch(
        // SAFETY: All slots provide their pixel format.
        unsafe { (*texture).pixel_format },
        // SAFETY: Only raster layouts need an initialized pitch.
        || unsafe { (*texture).pitch },
        || uif(texture),
    )
}

/// # Safety
/// Supply a zeroed, exclusive parameter block and an immutable grid and
/// binding table. Each selected slot must be initialized.
pub(crate) unsafe fn write_compute_params(
    words: &mut [u32; params::COMPUTE_WORDS],
    grid: &[u32; 3],
    width: u32,
    height: u32,
    mask: u32,
    textures: &Textures,
) {
    // SAFETY: The validated slots supply the required stencil layout fields.
    unsafe {
        compute_params(words, grid, width, height, mask, textures, |texture| {
            stencil_layout(texture)
        })
    }
}

/// # Safety
/// Uphold the slot and output contracts of write_compute_params.
/// Only stencil slots reach pitch, which must read only their layout inputs.
unsafe fn compute_params(
    words: &mut [u32; params::COMPUTE_WORDS],
    grid: &[u32; 3],
    width: u32,
    height: u32,
    mask: u32,
    textures: &Textures,
    pitch: impl Fn(*const Texture) -> u32,
) {
    params::compute(words, *grid, [width, height], |slot| {
        if mask & (1 << slot) == 0 {
            return None;
        }
        // SAFETY: The selected binding passed compute texture validation.
        let t = unsafe { textures[slot].assume_init_ref() };
        // SAFETY: The adapter reads only this live descriptor.
        Some((t, unsafe { layout_pitch(t, &pitch) }))
    });
}

fn render_param_bytes(mask: u32) -> u32 {
    (params::render_words(mask) * size_of::<u32>()) as u32
}

/// # Safety
/// Lend an exclusive, aligned block of render_param_bytes(mask) bytes.
/// All immutable slots must provide width, height, layers, pixel format
/// and either raster pitch or stencil layout inputs. Masked slots also
/// supply a handle and, if bound, a complete descriptor.
unsafe fn write_render_params(
    words: *mut u32,
    base_vertex: i32,
    mask: u32,
    vs: &Textures,
    fs: &Textures,
) {
    // SAFETY: The new upload covers the whole block. Preserve the parameter
    // clear after the arena has already cleared the aligned allocation.
    unsafe {
        words.write_bytes(0, params::render_words(mask));
        render_params(words, base_vertex, mask, vs, fs, |texture| {
            stencil_layout(texture)
        })
    }
}

/// # Safety
/// Uphold the slot and output contracts of write_render_params and zero the block.
/// Only stencil slots reach pitch, which must read only their layout inputs.
unsafe fn render_params(
    words: *mut u32,
    base_vertex: i32,
    mask: u32,
    vs: &Textures,
    fs: &Textures,
    pitch: impl Fn(*const Texture) -> u32,
) {
    // SAFETY: The native allocation uses this mask and is zeroed before entry.
    let block = unsafe { core::slice::from_raw_parts_mut(words, params::render_words(mask)) };
    let stage = |vertex| if vertex { vs } else { fs };
    params::render(
        block,
        base_vertex,
        mask,
        |vertex, slot| {
            let t = stage(vertex)[slot].as_ptr();
            // SAFETY: All stages initialize these header inputs. Other
            // fields of unbound slots may be uninitialized.
            unsafe {
                [
                    (*t).width,
                    (*t).height,
                    layout_pitch(t, &pitch),
                    (*t).layers,
                ]
            }
        },
        |vertex, slot| {
            let t = &stage(vertex)[slot];
            // SAFETY: Only selected slots have initialized handles.
            if unsafe { (*t.as_ptr()).handle } == 0 {
                return None;
            }
            // SAFETY: This selected, bound texture is fully initialized.
            let t = unsafe { t.assume_init_ref() };
            // SAFETY: The adapter reads only this live descriptor.
            Some((t, unsafe { layout_pitch(t, &pitch) }))
        },
    );
}

use crate::compiler::BUFFERS;
use crate::pass::bindings;
use core::mem::offset_of;

// The native adapter retains ownership of upload bytes and mapped storage.
#[repr(C)]
#[cfg_attr(
    any(test, native_pipeline_test, native_mfcs_test, native_mip_cache),
    derive(Default)
)]
pub(crate) struct Buffer {
    pub(crate) handle: u32,
    pub(crate) va: u32,
    pub(crate) offset: u32,
    pub(crate) size: u32,
    pub(crate) bytes: *const c_void,
    pub(crate) bytes_len: u32,
    attr_stride: u32,
    pub(crate) surface_id: u32,
    pub(crate) owned_bo: u8,
    contents: *const c_void,
}

#[cfg(any(native_pipeline_test, native_mfcs_test))]
impl Buffer {
    #[cfg(native_mfcs_test)]
    pub(crate) fn upload(bytes: *const c_void, bytes_len: u32) -> Self {
        Self {
            bytes,
            bytes_len,
            ..Self::default()
        }
    }

    pub(crate) fn binding((handle, va, size): (u32, u32, u32)) -> Self {
        Self {
            handle,
            va,
            size,
            ..Self::default()
        }
    }
}

const _: () = {
    assert!(size_of::<Buffer>() == 48 && align_of::<Buffer>() == 8);
    assert!(offset_of!(Buffer, handle) == 0 && offset_of!(Buffer, va) == 4);
    assert!(offset_of!(Buffer, offset) == 8 && offset_of!(Buffer, size) == 12);
    assert!(offset_of!(Buffer, surface_id) == 32 && offset_of!(Buffer, owned_bo) == 36);
    assert!(offset_of!(Buffer, bytes) == 16 && offset_of!(Buffer, bytes_len) == 24);
    assert!(offset_of!(Buffer, attr_stride) == 28 && offset_of!(Buffer, contents) == 40);
};

/// # Safety
/// Initialize the upload pointer and, if null, the contents pointer.
/// A present source must supply its length and keep the selected in-bounds
/// bytes initialized, readable and unchanged during the copy.
pub(crate) unsafe fn copy_fragment_value(
    buffer: &MaybeUninit<Buffer>,
    offset: usize,
    out: &mut [u8],
) -> bool {
    let b = buffer.as_ptr();
    // SAFETY: Read only the selected source and its associated length.
    let (data, size) = unsafe {
        if !(*b).bytes.is_null() {
            ((*b).bytes, (*b).bytes_len)
        } else if !(*b).contents.is_null() {
            ((*b).contents, (*b).size)
        } else {
            return false;
        }
    };
    if offset > size as usize || out.len() > size as usize - offset {
        return false;
    }
    // SAFETY: Only this in-bounds field is initialized. Other mapped bytes
    // may be untouched, so never borrow the whole buffer.
    out.copy_from_slice(unsafe {
        core::slice::from_raw_parts(data.cast::<u8>().add(offset), out.len())
    });
    true
}

/// # Safety
/// The buffer must have an initialized bytes pointer and a length when non-null.
unsafe fn upload_len(buffer: &MaybeUninit<Buffer>) -> Option<u32> {
    let b = buffer.as_ptr();
    // SAFETY: A null pointer needs no length. Rust never follows the pointer.
    unsafe {
        if (*b).bytes.is_null() {
            None
        } else {
            Some((*b).bytes_len)
        }
    }
}

/// # Safety
/// Lend the immutable, aligned vertex binding array. For a recognized draw
/// with a bound, nonzero matrix, slot 2 must supply its bytes pointer and
/// length if non-null. If that check succeeds, slot 1 must supply its bytes
/// pointer and the associated upload length or native buffer size.
unsafe fn fixed_layout(
    draw: resources::BoundDraw,
    indexed: bool,
    has_matrix: bool,
    zero_matrix: bool,
    buffers: &[MaybeUninit<Buffer>; BUFFERS],
) -> resources::FixedLayout {
    draw.layout(
        indexed,
        has_matrix,
        zero_matrix,
        // SAFETY: Only a bound matrix reaches this query. Its bytes stay native.
        || unsafe { upload_len(&buffers[2]) },
        // SAFETY: Only the selected length is required on the accepted draw.
        || unsafe { upload_len(&buffers[1]).unwrap_or_else(|| (*buffers[1].as_ptr()).size) },
    )
}

use crate::render::{self, VertexLayout, VertexSlots};

/// # Safety
/// Lend aligned, immutable arrays of pipeline indices, layouts and buffers.
/// Selected slots supply a layout, attribute stride, bytes pointer, length
/// for non-null bytes and handle when no bytes are uploaded. The synchronous
/// callback owns the separate draw buffers and locked pass. Keep the context
/// and upload sources live for this call and do not unwind.
unsafe fn bind_vertices(
    count: u32,
    indices: &[u8; 16],
    layouts: &[MaybeUninit<VertexLayout>; BUFFERS],
    buffers: &[MaybeUninit<Buffer>; BUFFERS],
    perform: impl FnMut(u8, u8, u32, u32) -> bool,
) -> VertexSlots {
    render::bind_vertices(
        count,
        indices,
        // SAFETY: Only selected, in-range slots reach these reads. The layout
        // contains only integers and the buffer need not be fully initialized.
        |slot| unsafe {
            (
                layouts[slot].assume_init_read(),
                (*buffers[slot].as_ptr()).attr_stride,
            )
        },
        // SAFETY: Selected slots supply the pointer and any required length.
        |slot| unsafe { upload_len(&buffers[slot]) }.unwrap_or(0),
        // SAFETY: Only selected slots without an upload need a handle.
        |slot| unsafe { (*buffers[slot].as_ptr()).handle != 0 },
        perform,
    )
}

use crate::resources::retirement;

/// # Safety
/// Provide one exclusively writable pointer slot for the static diagnostic.
// SAFETY: Unique implementation of mfrp_metal_error in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_metal_error(
    fault: u32,
    why: &mut core::mem::MaybeUninit<*const core::ffi::c_char>,
) -> core::ffi::c_long {
    let (code, message) = retirement::metal_error(fault);
    why.write(message.as_ptr());
    code
}

use crate::pass::targets::{self, Color, Surface};
use core::ffi::c_int;
use record::Record;

/// # Safety
/// The encoder exclusively owns the live pass and keeps the preparation
/// context valid until completion or replacement.
// SAFETY: Metal supplies the nullable mirror callback declared in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pass_set_prepare_split(
    pass: *mut c_void,
    prepare: Option<unsafe extern "C" fn(*mut c_void)>,
    context: *mut c_void,
) {
    let pass = pass.cast::<Record>();
    // SAFETY: Neither field is accessed by a split during registration.
    unsafe {
        (*pass).prepare_split = prepare;
        (*pass).prepare_ctx = context;
    }
}

/// # Safety
/// Supply null or a live pass whose aspects the encoder owns exclusively.
// SAFETY: The byte arguments match the late depth/stencil entry in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pass_set_zs_store(pass: *mut c_void, stencil: u8, store: u8) -> c_int {
    // SAFETY: Forward both unnormalized bytes with the same pass ownership.
    unsafe { set_zs_store(pass, stencil, store) }.into()
}

/// # Safety
/// A non-null recording owns its initialized job and disjoint scratch slots.
unsafe fn set_zs_store(pass: *mut c_void, stencil: u8, store: u8) -> bool {
    if pass.is_null() {
        return false;
    }
    let pass = pass.cast::<Record>();
    // SAFETY: The pass and job hold distinct aspect pairs. Neither can be
    // replaced before the encoder has applied the requested store action.
    unsafe {
        targets::set_aspect_store(
            &mut (*pass).zs,
            (*pass).job.aspects(),
            &(*pass).zs_scratch,
            stencil,
            store != 0,
        )
    }
}

/// # Safety
/// Enter unlocked. A non-null pass owns initialized color and resolve
/// prefixes of at most eight targets. Its current job stays live through
/// the update. The separate diagnostic needs a writable first byte even
/// when the formatting limit is zero.
// SAFETY: The Metal encoder supplies the signature declared in mfcs.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn mfrp_pass_set_color_store(
    pass: *mut c_void,
    index: u32,
    store: u8,
    resolve: u8,
    error: *mut u8,
    size: usize,
) -> c_int {
    let pass = pass.cast::<Record>();
    // SAFETY: Clear the diagnostic before validating any attachment.
    unsafe { error.write(0) };
    let (colors, surfaces): (&mut [Color], &[Surface]) = if pass.is_null() {
        (&mut [], &[])
    } else {
        // SAFETY: The encoder owns both disjoint prefixes through the update.
        unsafe {
            let count = (*pass).nrt as usize;
            let colors = &mut (*pass).rts;
            let resolves = &(*pass).resolve_surf;
            (&mut colors[..count], &resolves[..count])
        }
    };
    let mut lock = None;
    let reason =
        targets::set_color_store(colors, surfaces, index, store != 0, resolve != 0, || {
            // SAFETY: Only a validated attachment reaches this point. The job is
            // distinct from the retained targets and remains locked until return.
            unsafe {
                lock = Some(crate::compiler_ffi::startup::acquire());
                (*pass).job.colors()
            }
        });
    if reason.text[0] != 0 {
        // SAFETY: Rejections precede locking and retain the diagnostic span.
        unsafe { report_diagnostic(error, size, &reason) };
        return 0;
    }
    drop(lock);
    1
}

/// # Safety
/// Read only a live pass between draws or pass null.
#[cfg(native_mfcs_test)]
pub(crate) unsafe fn barrier_count(pass: *const c_void) -> u32 {
    if pass.is_null() {
        return 0;
    }
    // SAFETY: The fixture owns this recording between synchronous draws.
    unsafe { (*pass.cast::<Record>()).barriers }
}
