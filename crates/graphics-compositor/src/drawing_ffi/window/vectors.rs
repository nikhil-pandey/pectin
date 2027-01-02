//! Shared inputs and paired GPU and CPU draws for the WindowServer stage cases.
mod effects;
mod formats;
mod targets;

use super::frame::compare_region;
use super::offline::{Gpu, Image};
use super::picture::{Picture, Texture};
use super::{entry_ffi, reference, v3d};
use crate::drawing_ffi::Source;
use std::{println, vec::Vec};

pub(super) use effects::{float_target, operations, planes};
pub(super) use formats::{blends, extended, inputs};
pub(super) use targets::{cache, distance, dual_output, single_output};

pub(super) struct Input {
    pub(super) texture: Texture,
    pub(super) source: Source,
}

impl Image {
    pub(super) fn base(&self) -> *mut u8 {
        // SAFETY: Fixture images are created mapped and the backing allocation
        // is retained by the device until all observations are complete.
        unsafe { v3d::window::mapping(self.buffer).cast() }
    }

    pub(super) fn initialize<T: Copy>(&mut self, pixels: &[T]) {
        let bytes = core::mem::size_of_val(pixels);
        assert!(bytes <= self.surface.len as usize);
        // SAFETY: Each caller initializes a fresh, unsubmitted allocation.
        // Copy as bytes so source alignment does not constrain the destination.
        unsafe {
            self.base()
                .copy_from_nonoverlapping(pixels.as_ptr().cast(), bytes);
        }
    }

    /// # Safety
    /// Read an initialized, retired allocation as its original pixel type.
    pub(super) unsafe fn pixels<T>(&self, count: usize) -> &[T] {
        assert!(count <= self.surface.len as usize / size_of::<T>());
        // SAFETY: The caller supplies the initialized type and a retired image.
        unsafe { core::slice::from_raw_parts(self.base().cast(), count) }
    }
}

impl Input {
    pub(super) fn image(image: &Image, format: i32, normalized: bool, linear: bool) -> Self {
        let mut source = image.surface.clone();
        source.fmt = format;
        source.normalized = normalized.into();
        source.linear = linear.into();
        let base = image.base().wrapping_add(source.offset as usize);
        Self::new(source, base)
    }

    pub(super) fn new(source: Source, base: *const u8) -> Self {
        let texture = Texture {
            base,
            width: source.width as i32,
            height: source.height as i32,
            pitch: source.pitch as i32,
            format: source.fmt,
            normalized: source.normalized,
            linear: source.linear,
            alpha: source.alpha_cpu,
            alpha_pitch: source.alpha_pitch as i32,
            ..Texture::default()
        };
        Self { source, texture }
    }
}

pub(super) struct Case<'a> {
    pub(super) label: &'static str,
    pub(super) picture: Picture<'a>,
    inputs: [Option<&'a Input>; 2],
}

impl<'a> Case<'a> {
    pub(super) fn new(
        label: &'static str,
        [x0, y0, x1, y1]: [i32; 4],
        mut picture: Picture<'a>,
        inputs: [Option<&'a Input>; 2],
    ) -> Self {
        picture.x0 = x0;
        picture.y0 = y0;
        picture.x1 = x1;
        picture.y1 = y1;
        picture.textures = inputs.map(|slot| slot.map(|input| &input.texture));
        Self {
            label,
            picture,
            inputs,
        }
    }

    pub(super) fn rect(&self) -> [usize; 4] {
        let p = &self.picture;
        [p.x0, p.y0, p.x1, p.y1].map(|n| n as usize)
    }

    pub(super) fn queue(&self, gpu: &Gpu, dst: &Source) -> i32 {
        let sources = self
            .inputs
            .map(|slot| slot.map(|input| input.source.clone()).unwrap_or_default());
        // SAFETY: Every active reference has a corresponding source record.
        // The stage workload keeps all input allocations live through flush.
        unsafe {
            self.picture
                .encode(gpu.connection.unwrap_or(0), dst, &sources)
        }
    }

    pub(super) fn model(&self, expected: &mut [u32], pitch: usize, format: i32) {
        let [x0, y0, x1, y1] = self.rect();
        assert!(x0 <= x1 && x1 <= pitch && y0 <= y1 && y1 <= expected.len() / pitch);
        // SAFETY: Bounds were checked above. The borrowed inputs are
        // initialized separately from the writable reference image.
        unsafe { reference::draw(expected, pitch, format, &self.picture) }
    }

    pub(super) fn compare(&self, image: &Image, expected: &[u32], tolerance: u8) -> bool {
        // SAFETY: Comparisons only run after the final flush on initialized
        // four-byte targets with contiguous rows.
        let actual = unsafe { image.pixels::<u32>(expected.len()) };
        compare_region(
            self.label,
            actual,
            expected,
            image.surface.width as usize,
            self.rect(),
            tolerance,
        )
    }
}

#[derive(Default)]
pub(super) struct Counts {
    pub(super) queued: i32,
    pub(super) expected: i32,
    pub(super) failed: bool,
}

impl Counts {
    pub(super) fn draw(&mut self, case: &Case<'_>, gpu: &Gpu, dst: &Source, flush_each: bool) {
        self.queued += case.queue(gpu, dst);
        self.expected += 1;
        if flush_each && std::env::var_os("FLUSH_EACH").is_some() {
            entry_ffi::flush_shared();
        }
    }

    pub(super) fn batch(
        &mut self,
        cases: &[Case<'_>],
        gpu: &Gpu,
        dst: &Source,
        expected: &mut [u32],
        format: i32,
    ) {
        for case in cases {
            self.draw(case, gpu, dst, true);
            case.model(expected, dst.width as usize, format);
        }
    }

    pub(super) fn finish(&mut self, basic: i32) {
        entry_ffi::flush_shared();
        println!(
            "{}",
            crate::runtime_ffi::statistics().text().to_string_lossy()
        );
        if basic != 7 || self.queued != self.expected {
            println!(
                "FAIL only {basic} of 7 + {} of {} draws were taken by the GPU path",
                self.queued, self.expected
            );
            self.failed = true;
        }
    }
}

pub(super) fn grid<T>(
    width: usize,
    height: usize,
    mut make: impl FnMut(usize, usize) -> T,
) -> Vec<T> {
    (0..width * height)
        .map(|n| make(n % width, n / width))
        .collect()
}
