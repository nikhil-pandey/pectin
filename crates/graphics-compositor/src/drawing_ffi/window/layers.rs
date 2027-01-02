//! Original stage-model draw order, offline upload observations and GPU readback.
mod blits;
mod captures;
mod compare;
mod float;
mod planes;

use super::entry_ffi;
use super::frame::{compare_region, texel};
use super::offline::{Gpu, Image};
use super::picture::Picture;
use super::v3d::window::half;
use super::vectors::{self, Case, Counts, Input, grid};
use crate::drawing_ffi::Source;
use crate::stage;
use core::ffi::CStr;
use std::{println, vec};

fn allocation_failure() -> i32 {
    println!("FAIL BO allocation");
    2
}

impl Gpu {
    fn layer(&self, name: &CStr, width: u32, height: u32, bpp: u32) -> Result<Image, i32> {
        self.image(name, width, height, width * bpp, bpp, width * height * bpp)
            .ok_or_else(allocation_failure)
    }

    pub(super) fn layers(
        &self,
        target: &Image,
        texture: &Image,
        mask: &Image,
        expected: &mut [u32],
        basic: i32,
    ) -> Result<bool, i32> {
        let mut counts = Counts::default();

        let mut rgba_image = self.layer(c"rgba", 64, 64, 4)?;
        let mut rg_image = self.layer(c"rg", 64, 64, 2)?;
        let mut second = self.layer(c"rgba_target", 64, 64, 4)?;
        rgba_image.initialize(&grid(64, 64, |x, y| {
            [(x * 4) as u8, (y * 4) as u8, 128, (255 - x * 2) as u8]
        }));
        rg_image.initialize(&grid(64, 64, |x, y| [(x * 4) as u8, (255 - y * 3) as u8]));
        let bgra = Input::image(texture, 0, false, false);
        let rgba = Input::image(&rgba_image, 1, false, false);
        let rg = Input::image(&rg_image, 3, true, true);
        let r8 = Input::image(mask, 2, false, false);
        let inputs = vectors::inputs([&rgba, &bgra, &rg, &r8]);
        counts.batch(&inputs, self, &target.surface, expected, 0);

        let mut ref2 = vec![0xff402010u32; 4096];
        second.surface.fmt = 1;
        second.initialize(&ref2);
        let red = Case::new(
            "rgba red",
            [0, 0, 32, 64],
            Picture {
                color: [1., 0., 0., 1.],
                op: stage::COLOR,
                ..Picture::default()
            },
            [None, None],
        );
        let image = Case::new(
            "rgba image",
            [32, 0, 64, 64],
            Picture {
                uv: [[0., 0., 32., 64.], [0.; 4]],
                color: [1.; 4],
                op: stage::IMG,
                blend: 1,
                ..Picture::default()
            },
            [Some(&bgra), None],
        );
        counts.draw(&red, self, &second.surface, false);
        counts.draw(&image, self, &second.surface, false);
        red.model(&mut ref2, 64, 1);
        image.model(&mut ref2, 64, 1);

        let mut xr_image = self.layer(c"xr10_tex", 64, 64, 4)?;
        let mut float_image = self.layer(c"fp16_tex", 64, 64, 8)?;
        let mut xr_output = self.layer(c"xr10_target", 64, 64, 4)?;
        let mut parent = self
            .image(c"parent_buf", 64, 64, 256, 4, 4096 + 64 * 256)
            .ok_or_else(allocation_failure)?;
        parent.surface.offset = 4096;
        let mut cpu_pixels = vec![0u32; 72 * 64];
        for y in 0..64 {
            for x in 0..64 {
                cpu_pixels[y * 72 + x] = u32::from_le_bytes([
                    (255 - y * 4) as u8,
                    (x * 4) as u8,
                    (x * 3 + y) as u8,
                    255,
                ]);
                // SAFETY: The 4096-byte parent prefix precedes all 4096
                // initialized words. This allocation has not been submitted.
                unsafe {
                    parent
                        .base()
                        .add(4096)
                        .cast::<u32>()
                        .add(y * 64 + x)
                        .write(texel(63 - x, y));
                }
            }
        }
        xr_image.initialize(&grid(64, 64, |x, y| {
            (((384 + (x * 13) % 520) << 20) | ((384 + (y * 11) % 520) << 10) | (300 + x * y % 700))
                as u32
        }));
        float_image.initialize(&grid(64, 64, |x, y| {
            [
                x as f32 / 40.,
                y as f32 / 64.,
                -0.1 + (x + y) as f32 / 128.,
                (x + y) as f32 / 126.,
            ]
            .map(half)
        }));
        let rgba_normal = Input::image(&rgba_image, 1, true, false);
        let xr = Input::image(&xr_image, 4, false, false);
        let float = Input::image(&float_image, 5, false, false);
        let cpu = Input::new(
            Source {
                width: 64,
                height: 64,
                pitch: 288,
                len: 288 * 64,
                bpp: 4,
                normalized: 1,
                linear: 1,
                cpu: cpu_pixels.as_ptr().cast(),
                ..Source::default()
            },
            cpu_pixels.as_ptr().cast(),
        );
        let subimage = Input::image(&parent, 0, false, false);
        let blends = vectors::blends([&rgba_normal, &bgra, &rgba, &float, &xr, &cpu, &subimage]);
        counts.batch(&blends, self, &target.surface, expected, 0);

        let mut extended_pixels = grid(64, 64, |x, y| {
            (((384 + (x * 16) % 511) << 20) | ((384 + y * 8) << 10) | (200 + x * 10)) as u32
        });
        xr_output.surface.fmt = 4;
        xr_output.initialize(&extended_pixels);
        let extended = vectors::extended([&rgba, &bgra]);
        counts.batch(&extended, self, &xr_output.surface, &mut extended_pixels, 2);

        let mut third = self.layer(c"wave2_target", 256, 160, 4)?;
        let mut ref3 = vec![0xff304860u32; 256 * 160];
        third.initialize(&ref3);
        let raw = Input::image(&float_image, 6, true, true);
        let linear = Input::image(texture, 0, true, true);
        let effects = vectors::operations([&rgba, &bgra, &linear, &raw]);
        counts.batch(&effects, self, &third.surface, &mut ref3, 0);

        let mut float_output = self.layer(c"f16_target", 64, 64, 8)?;
        let float_cases = vectors::float_target([&bgra]);
        let float_pixels = float::render(self, &mut counts, &mut float_output, &float_cases);

        let mut fourth = self.layer(c"wave3_target", 256, 192, 4)?;
        let mut planar = self
            .image(c"xr10_2p", 64, 64, 256, 4, 4096 * 5 + 64)
            .ok_or_else(allocation_failure)?;
        let mut ref4 = vec![0xff304050u32; 256 * 192];
        fourth.initialize(&ref4);
        let [mapped, staged] = planes::dual_input(&mut planar);
        let words = planes::dark_words();
        let high = planes::high_bytes();
        let integral = planes::summed_area();
        let single = planes::staged(&words, 64, 9, false);
        let unorm = planes::staged(&high, 64, 10, false);
        let area = planes::staged(&integral, 65, 7, true);
        let coverage = Input::image(mask, 2, true, false);
        let normal = Input::image(texture, 0, true, false);
        let plane_cases = vectors::planes([
            &mapped, &staged, &single, &unorm, &area, &coverage, &normal, &bgra,
        ]);
        counts.batch(&plane_cases, self, &fourth.surface, &mut ref4, 0);
        let mut pixels = grid(2048, 1408, |x, y| {
            u32::from_le_bytes([((x + y) >> 4) as u8, (y >> 3) as u8, (x >> 3) as u8, 255])
        });
        let cached = planes::snapshot(self, &mut counts, &fourth.surface, &mut ref4, &mut pixels);

        let mut dual_target = self
            .image(c"xr10_2p_dst", 64, 64, 256, 4, 4096 * 5 + 64)
            .ok_or_else(allocation_failure)?;
        let dual_cases = vectors::dual_output([&bgra]);
        let dual_pixels = planes::output(self, &mut counts, &mut dual_target, &dual_cases, true);

        let mut sdf_target = self.layer(c"sdf_f16", 64, 64, 8)?;
        let distance = float::union(self, &mut counts, &mut sdf_target);
        let mut sdf = Input::image(&sdf_target, 6, true, true);
        // The scalar reference samples the independent CPU union.
        sdf.texture.base = distance.as_ptr().cast();
        let distance_cases = vectors::distance([&sdf]);
        for case in &distance_cases {
            counts.draw(case, self, &fourth.surface, false);
            case.model(&mut ref4, 256, 0);
        }

        let mut single_target = self.layer(c"xr10_1p_dst", 64, 64, 4)?;
        let copies = blits::Blits::allocate(self)?;
        let single_cases = vectors::single_output();
        let single_pixels =
            planes::output(self, &mut counts, &mut single_target, &single_cases, false);
        entry_ffi::end_encoding();
        let copies = blits::Blits::render(
            self,
            &mut counts,
            copies,
            &bgra.source,
            &sdf.source,
            &distance,
        );
        let captures = captures::Captures::render(self, &mut counts, &bgra, &linear, &rgba, &sdf)?;
        let video = self.video()?;
        counts.failed |= video.failed;
        counts.finish(basic);
        if self.connection.is_none() {
            return Ok(counts.failed);
        }

        let mut failed = counts.failed;
        for case in &inputs {
            failed |= case.compare(target, expected, 2);
        }
        // SAFETY: The final flush retired all initialized targets.
        let actual = unsafe { second.pixels::<u32>(4096) };
        failed |= compare_region("rgba8 target", actual, &ref2, 64, [0, 0, 64, 64], 2);
        for case in &blends {
            failed |= case.compare(target, expected, 2);
        }
        for case in &effects {
            failed |= case.compare(&third, &ref3, 2);
        }
        for (index, case) in plane_cases.iter().enumerate() {
            // Only the final destination in the four-pass chain is visible.
            if !(6..9).contains(&index) {
                failed |= case.compare(&fourth, &ref4, 2);
            }
        }
        // SAFETY: The 256x192 BGRA target was initialized above and flushed.
        let actual = unsafe { fourth.pixels::<u32>(256 * 192) };
        for (label, bounds) in cached {
            failed |= compare_region(label, actual, &ref4, 256, bounds, 2);
        }
        failed |= compare::floats(
            "sdf_out+union f16",
            &sdf_target,
            &distance,
            [0, 0, 64, 64],
            [0.1, 0.02, 0.02, 0.02],
        );
        for (case, tolerance) in distance_cases.iter().zip([4, 2]) {
            failed |= case.compare(&fourth, &ref4, tolerance);
        }
        for case in &dual_cases {
            failed |= compare::extended(case, &dual_target, &dual_pixels);
        }
        for case in &extended {
            failed |= compare::extended(case, &xr_output, &extended_pixels);
        }
        for case in &float_cases {
            failed |= compare::floats(
                case.label,
                &float_output,
                &float_pixels,
                case.rect(),
                [0.015; 4],
            );
        }
        for case in &single_cases {
            failed |= compare::extended(case, &single_target, &single_pixels);
        }
        failed |= copies.compare();
        failed |= captures.compare();
        failed |= video.compare();
        Ok(failed)
    }
}
