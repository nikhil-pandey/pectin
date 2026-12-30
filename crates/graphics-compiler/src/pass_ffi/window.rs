//! WindowServer bindings are fully initialized local snapshots. The caller
//! retains the underlying textures and buffers through submission.
use crate::pass::Texture;
use crate::pass::window::{self, Draw, Plan, Sharing, Stage};
use core::ffi::{CStr, c_char, c_int, c_void};
use pectin_graphics_compositor::compiler::{self as compositor, SurfaceRef};

type Off = unsafe extern "C" fn(*const c_char) -> c_int;

/// # Safety
/// Lend the target, both initialized stages and two terminated pipeline
/// names. The diagnostic function reads a static word synchronously and
/// cannot mutate the draw or reenter the renderer.
// SAFETY: Unique draw planning entry in native/window_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_window_draw(
    draw: Draw,
    target: &Texture,
    vertex: &Stage,
    fragment: &Stage,
    vertex_name: *const c_char,
    fragment_name: *const c_char,
    off: Off,
) -> Plan {
    // SAFETY: Both names live in the retained pipeline's AIR descriptor.
    let (vs, fs) = unsafe { (CStr::from_ptr(vertex_name), CStr::from_ptr(fragment_name)) };
    draw.plan(
        target,
        vertex,
        fragment,
        vs.to_bytes(),
        fs.to_bytes(),
        |word| {
            // SAFETY: The callback only inspects this static diagnostic word.
            unsafe { off(word.as_ptr()) != 0 }
        },
    )
}

/// # Safety
/// Same binding and callback requirements as pectin_window_draw.
// SAFETY: Unique sharing query in native/window_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_window_share(
    sharing: Sharing,
    target: &Texture,
    vertex: &Stage,
    fragment: &Stage,
    off: Off,
) -> bool {
    sharing.eligible(target, [vertex, fragment], || {
        // SAFETY: The native query receives a static, terminated word.
        unsafe { off(c"sharedjob".as_ptr()) != 0 }
    })
}

/// # Safety
/// Enter without the compositor lock. Lend both fully initialized stages,
/// the target and any shared mfws_surface for this call. Keep all submitted
/// buffers alive through completion.
// SAFETY: Unique WindowServer submission entry in native/window_pass.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_window_submit(
    target: &Texture,
    vertex: &Stage,
    fragment: &Stage,
    share: *const c_void,
    writes: bool,
) {
    if !share.is_null() {
        // SAFETY: The encoder just described this renderable target.
        unsafe { compositor::submit_others(share) };
    } else if writes {
        // SAFETY: The caller retains all submitted storage.
        unsafe { compositor::submit() };
    } else {
        let mut refs = [SurfaceRef {
            handle: 0,
            surface_id: 0,
        }; window::MAX_READS];
        let reads = window::reads([vertex, fragment], &mut refs);
        let pixels = u64::from(target.width) * u64::from(target.height);
        // SAFETY: The initialized prefix lives through the locked read query.
        unsafe { compositor::submit_before(target.surface_ref(), pixels, reads) };
    }
}
