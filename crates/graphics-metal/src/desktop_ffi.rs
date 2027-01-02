//! Value layouts from blit.h and desktop.h. Only the shader name is borrowed.
#![allow(
    unsafe_code,
    reason = "native/desktop.h exports and synchronous C string borrows"
)]

use crate::bitmap::{Bitmap, Clip, Coverage};
use crate::desktop::pass::{self, Current, Plan, Solid, Step};
use crate::desktop::{self, Action, Image, Layer, Pipeline, Quad};
use crate::fixed_pass::Target;
use crate::layer::Layer as Area;
use core::ffi::{CStr, c_char};
use core::mem::{align_of, offset_of, size_of};

#[cfg(test)]
mod tests;

impl Bitmap {
    fn image(self) -> Image {
        Image {
            address: self.base.addr(),
            pitch: self.pitch,
            width: self.width,
            height: self.height,
            format: self.format,
        }
    }
}

#[repr(C)]
struct DesktopLayer {
    target: Bitmap,
    source: Bitmap,
    area: Area,
    x: usize,
    y: usize,
    samples: usize,
    bound: bool,
    surface: bool,
    origin: bool,
    quad: bool,
    shader: *const c_char,
}

const _: () = {
    assert!(size_of::<Current>() == 56 && align_of::<Current>() == 8);
    assert!(offset_of!(Current, target) == 0 && offset_of!(Current, dependencies) == 40);
    assert!(offset_of!(Current, draws) == 44 && offset_of!(Current, active) == 48);
    assert!(size_of::<Step>() == 4 && size_of::<Plan>() == 28 && align_of::<Plan>() == 4);
    assert!(offset_of!(Plan, window) == 0 && offset_of!(Plan, alpha) == 16);
    assert!(
        offset_of!(Plan, step) == 20
            && offset_of!(Plan, load) == 24
            && offset_of!(Plan, blend) == 25
    );
    assert!(size_of::<Solid>() == 48 && align_of::<Solid>() == 8);
    assert!(offset_of!(Solid, area) == 0 && offset_of!(Solid, rgba) == 32);
    assert!(size_of::<Bitmap>() == 48 && align_of::<Bitmap>() == 8);
    assert!(offset_of!(Bitmap, base) == 0 && offset_of!(Bitmap, pitch) == 8);
    assert!(offset_of!(Bitmap, length) == 16 && offset_of!(Bitmap, width) == 24);
    assert!(offset_of!(Bitmap, height) == 32 && offset_of!(Bitmap, format) == 40);
    assert!(size_of::<Coverage>() == 24 && align_of::<Coverage>() == 8);
    assert!(offset_of!(Coverage, base) == 0 && offset_of!(Coverage, pitch) == 8);
    assert!(offset_of!(Coverage, length) == 16);
    assert!(size_of::<DesktopLayer>() == 168 && align_of::<DesktopLayer>() == 8);
    assert!(offset_of!(DesktopLayer, target) == 0 && offset_of!(DesktopLayer, source) == 48);
    assert!(offset_of!(DesktopLayer, area) == 96 && offset_of!(DesktopLayer, x) == 128);
    assert!(offset_of!(DesktopLayer, y) == 136 && offset_of!(DesktopLayer, samples) == 144);
    assert!(offset_of!(DesktopLayer, bound) == 152 && offset_of!(DesktopLayer, surface) == 153);
    assert!(offset_of!(DesktopLayer, origin) == 154 && offset_of!(DesktopLayer, quad) == 155);
    assert!(offset_of!(DesktopLayer, shader) == 160 && size_of::<Action>() == 4);
    assert!(size_of::<Pipeline>() == 4 && size_of::<Quad>() == 28 && align_of::<Quad>() == 4);
    assert!(offset_of!(Quad, pipeline) == 0 && offset_of!(Quad, alpha_offset) == 4);
    assert!(offset_of!(Quad, width) == 8 && offset_of!(Quad, height) == 12);
    assert!(offset_of!(Quad, pitch) == 16 && offset_of!(Quad, flags) == 20);
    assert!(offset_of!(Quad, alpha_pitch) == 24);
};

// SAFETY: Unique native/desktop.h symbol for the copied target dimensions.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_desktop_size(width: usize, height: usize) -> bool {
    desktop::screen(width, height)
}

// SAFETY: Unique native/desktop_pass.h definition, using copied state only.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_desktop_pass(
    current: Current,
    output: Target,
    area: Area,
    clip: Clip,
    source: u32,
    offset: u32,
) -> Plan {
    current.plan(output, area, clip, source, offset)
}

// SAFETY: Unique native/desktop_pass.h definition, using copied fields only.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_desktop_solid(area: Area, clip: Clip, bgra: u32) -> Solid {
    pass::solid(area, clip, bgra)
}

/// # Safety
/// A non-null name must be a readable, immutable C string through return.
// SAFETY: Unique native/desktop.h symbol. The encoder retains its fragment name.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_fill_shader(name: *const c_char) -> bool {
    // SAFETY: The caller holds the non-null UTF8String for this synchronous call.
    !name.is_null() && desktop::fill_shader(unsafe { CStr::from_ptr(name) }.to_bytes())
}

/// # Safety
/// A non-null shader must be a readable, immutable C string through return.
// SAFETY: Unique native/desktop.h symbol. The encoder retains its fragment name.
#[unsafe(no_mangle)]
unsafe extern "C" fn pectin_metal_desktop_action(layer: DesktopLayer) -> Action {
    // SAFETY: The native caller retains the shader name for this decision.
    unsafe { desktop_action(&layer) }
}

/// # Safety
/// A non-null shader must be a readable, immutable C string through return.
unsafe fn desktop_action(layer: &DesktopLayer) -> Action {
    let shader = if layer.shader.is_null() {
        &[][..]
    } else {
        // SAFETY: The caller holds the non-null UTF8String through return.
        unsafe { CStr::from_ptr(layer.shader) }.to_bytes()
    };
    Layer {
        target: layer.target.image(),
        source: layer.source.image(),
        area: [layer.area.width, layer.area.height],
        origin: layer.origin.then_some([layer.x, layer.y]),
        samples: layer.samples,
        bound: layer.bound,
        surface: layer.surface,
        quad: layer.quad,
    }
    .action(shader)
}

// SAFETY: Unique native/desktop.h symbol. Bitmap addresses are only compared.
#[unsafe(no_mangle)]
extern "C" fn pectin_metal_desktop_quad(
    source: Bitmap,
    alpha: Coverage,
    target: Bitmap,
    area: Area,
) -> Quad {
    desktop::quad(
        source.image(),
        alpha.base.addr(),
        alpha.pitch,
        target.image(),
        [area.width, area.height],
    )
    .unwrap_or_default()
}
