//! Fixed desktop layers from graphics/metal/desktop_gpu.h and
//! native/desktop_pass.h at 7b1258d1. Copyright (c) 2026 cam396.
//! See third_party/licenses/cam396.txt.
use super::{Inputs, Renderer, geometry, pass};
use crate::bitmap::{Bitmap, Clip, Coverage};
use crate::desktop::pass::{Current, Step};
use crate::desktop::{self, Quad};
use crate::fixed_geometry;
use crate::fixed_pass::Target;
use crate::layer::Layer;
use core::mem::offset_of;

#[repr(C)]
#[derive(Default)]
pub(super) struct DesktopPass {
    pub(super) engine: *mut Renderer,
    pub(super) active: bool,
    pub(super) elapsed: u64,
}

layout!(DesktopPass, 24, 8, engine = 0, active = 8, elapsed = 16);

/// # Safety
/// A supported format requires one writable output slot. The bitmap and
/// coverage addresses are only compared, so no pixel data is borrowed.
pub(super) unsafe fn input(
    destination: *mut Quad,
    source: Bitmap,
    alpha: Coverage,
    target: Bitmap,
    area: Layer,
) -> bool {
    let Some(quad) = desktop::quad(
        source.image(),
        alpha.base.addr(),
        alpha.pitch,
        target.image(),
        [area.width, area.height],
    ) else {
        return false;
    };
    // SAFETY: Metal supplies an uninitialized slot. Failure leaves it untouched.
    unsafe { destination.write(quad) };
    true
}

/// # Safety
/// An active batch retains an exclusive renderer through synchronous submission.
pub(super) unsafe fn flush(batch: &mut DesktopPass) {
    // SAFETY: Only an active batch needs to read the renderer's pass status.
    if !batch.active || !unsafe { (*batch.engine).pass.active } {
        return;
    }
    let mut elapsed = 0;
    // SAFETY: The batch retains all mappings and a separate duration word.
    if unsafe { pass::end(batch.engine, &mut elapsed) } != 0 {
        batch.elapsed = batch.elapsed.wrapping_add(elapsed);
    }
    batch.active = false;
}

/// # Safety
/// Keep the client renderer and live surface bindings until submission.
/// A non-null input must be a retained quad returned by input.
pub(super) unsafe fn draw(
    batch: &mut DesktopPass,
    target: Bitmap,
    [destination, target_handle]: [u32; 2],
    input: *const Quad,
    [source, source_handle]: [u32; 2],
    area: Layer,
    clip: Clip,
) -> bool {
    let engine = batch.engine;
    let mut current = Current::default();
    if batch.active && !engine.is_null() {
        // SAFETY: The retained renderer has a live pass record. End
        // the shared borrow before changing any stream or submitting.
        let pass = unsafe { &(*engine).pass };
        if pass.active {
            current = Current {
                target: pass.target,
                dependencies: pass.dependency_count,
                draws: pass.draws,
                active: true,
            };
        }
    }
    let mut output = Target {
        address: destination,
        handle: target_handle,
        width: target.width,
        height: target.height,
        pitch: target.pitch,
        clear: 0xff00_0000,
        ..Target::default()
    };
    // SAFETY: Supplied inputs stay immutable through the final draw.
    let input = unsafe { input.as_ref() };
    let plan = current.plan(
        output,
        &area,
        clip,
        source,
        input.map_or(0, |quad| quad.alpha_offset),
    );
    if matches!(plan.step, Step::Skip) {
        return true;
    }
    let Some(input) = input else {
        return false;
    };
    if matches!(plan.step, Step::Reject) {
        return false;
    }
    if matches!(plan.step, Step::Restart) {
        // SAFETY: Restart owns an active pass and all referenced mappings.
        unsafe { flush(batch) };
    }
    if !matches!(plan.step, Step::Append) {
        output.load = plan.load;
        // SAFETY: An initialized renderer has room for the new prologue.
        if !unsafe { pass::begin(engine, output) } {
            return false;
        }
        batch.active = true;
    }
    let [x, y, width, height] = plan.window;
    let quad = fixed_geometry::Quad {
        x: area.x as f32,
        y: area.y as f32,
        width: area.width as f32,
        height: area.height as f32,
        u0: 0.0,
        v0: 0.0,
        u1: 1.0,
        v1: 1.0,
        rgba: [1.0; 4],
    };
    let constants = [
        input.width,
        input.height,
        input.pitch,
        input.flags,
        input.alpha_pitch,
    ];
    let bindings = Inputs {
        constants: constants.as_ptr(),
        storage: [source, plan.alpha, 0],
    };
    // SAFETY: The active pass owns both streams and a clip packet. The
    // generated program consumes the five words during this synchronous draw.
    unsafe {
        pass::clip(engine, x, y, width, height);
        geometry::draw_quad(
            engine,
            input.pipeline as i32,
            quad,
            bindings,
            source_handle,
            plan.blend.into(),
        )
    }
}

/// # Safety
/// Supply the separate output word block required by input.
// SAFETY: Sole desktop input symbol declared by native/desktop.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_desktop_input(
    destination: *mut Quad,
    source: Bitmap,
    alpha: Coverage,
    target: Bitmap,
    area: Layer,
) -> bool {
    // SAFETY: The caller retains the output until this decision returns.
    unsafe { input(destination, source, alpha, target, area) }
}

/// # Safety
/// Retain the active renderer and all its recorded resources.
// SAFETY: Sole desktop flush symbol declared by native/desktop.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_desktop_flush(batch: &mut DesktopPass) {
    // SAFETY: The caller retains the batch through the synchronous submit.
    unsafe { flush(batch) }
}

/// # Safety
/// Retain the client, renderer, surfaces and optional quad required by draw.
// SAFETY: Sole desktop draw symbol declared by native/desktop.h.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_desktop_draw(
    batch: &mut DesktopPass,
    target: Bitmap,
    destination: u32,
    target_handle: u32,
    input: *const Quad,
    source: u32,
    source_handle: u32,
    area: Layer,
    clip: Clip,
) -> bool {
    // SAFETY: The device retains all supplied objects through recording.
    unsafe {
        draw(
            batch,
            target,
            [destination, target_handle],
            input,
            [source, source_handle],
            area,
            clip,
        )
    }
}
