//! Large rotating texture uploads and short pictures sharing stream pages.
use super::offline::{Gpu, Image};
use super::{entry_ffi, v3d};
use crate::drawing_ffi::{ClientDraw, Source, submit};
use core::ptr::{from_ref, null_mut};
use std::{println, vec::Vec};

impl Gpu {
    fn upload_image(&self, dst: &Image, pixels: &[u32], size: [u32; 3], x: [u32; 2]) -> bool {
        let [width, height, stride] = size;
        assert!(width <= stride && (stride * height) as usize <= pixels.len());
        let texture = Source {
            width,
            height,
            pitch: stride * 4,
            len: stride * height * 4,
            bpp: 4,
            cpu: pixels.as_ptr().cast(),
            normalized: 1,
            ..Source::default()
        };
        let vertices = core::array::from_fn::<_, 4, _>(|i| {
            let u = (i & 1) as f32;
            let v = (i >> 1) as f32;
            [
                x[i & 1] as f32,
                v * dst.surface.height as f32,
                u,
                v,
                0.,
                0.,
                1.,
                1.,
                1.,
                1.,
            ]
        });
        let draw = ClientDraw {
            dst: dst.surface.clone(),
            op: 1, // MFWS_OP_IMG with MFWS_IN_TEX
            textures: [texture, Source::default()],
            clip_x1: dst.surface.width as i32,
            clip_y1: dst.surface.height as i32,
            verts: vertices.as_ptr().cast(),
            count: 4,
            strip: 1,
            ..ClientDraw::default()
        };
        // SAFETY: Both the pixel slice and strip survive synchronous staging.
        // The destination allocation remains live through the following flush.
        unsafe {
            submit(
                entry_ffi::draw_ops(),
                self.connection.unwrap_or(0),
                from_ref(&draw).cast(),
                null_mut(),
            ) != 0
        }
    }

    pub(super) fn large_uploads(&self) -> i32 {
        const BYTES: u32 = 1024 * 512 * 4;
        let target = || self.image(c"large upload destination", 64, 64, 256, 4, 64 * 256);
        let (Some(a), Some(b)) = (target(), target()) else {
            return 2;
        };
        let targets = [a, b];
        let mut pixels = Vec::new();
        if pixels.try_reserve_exact(1024 * 512).is_err() {
            return 2;
        }
        pixels.resize(1024 * 512, 0);
        for i in 0..24 {
            pixels[0] = i as u32 + 1;
            if !self.upload_image(&targets[i % 2], &pixels, [1024, 512, 1024], [0, 64]) {
                return 2;
            }
        }
        entry_ffi::flush_shared();
        // SAFETY: All 24 draws have retired and the staging pool remains resident.
        let Some((buffers, words)) = (unsafe { v3d::window::uploads(self.log()) }) else {
            return 1;
        };
        let mut uploads = 0;
        for bo in &buffers {
            match bo.label() {
                b"mfws_upload_lg" => {
                    if !(BYTES..BYTES + 65536).contains(&bo.bytes) {
                        return 1;
                    }
                    uploads += 1;
                }
                b"BCL" | b"RCL" | b"indirect" => {
                    if bo.bytes == 0 || bo.bytes >= bo.size / 2 {
                        return 1;
                    }
                    uploads += 1;
                }
                b"large upload destination" if bo.bytes != 0 => return 1,
                _ => {}
            }
        }
        if uploads != 4 || words.len() != 8 {
            return 1;
        }
        let mut seen = 0u32;
        for word in words {
            if !(17..=24).contains(&word) {
                return 1;
            }
            seen |= 1 << (24 - word);
        }
        if seen != 255 {
            return 1;
        }

        // A compact page begins parameters at 2 KiB and texture data at 6 KiB.
        let streams = |buffers: &[v3d::window::Upload]| {
            buffers
                .iter()
                .find(|b| b.label() == b"draw_streams")
                .map_or(0, |b| b.bytes)
        };
        if !(2049..=6144).contains(&streams(&buffers)) {
            return 1;
        }
        if !self.upload_image(&targets[0], &pixels, [16, 16, 1024], [0, 64]) {
            return 2;
        }
        entry_ffi::flush_shared();
        // SAFETY: The small upload is complete and its command list remains current.
        let Some((buffers, _)) = (unsafe { v3d::window::uploads(self.log()) }) else {
            return 1;
        };
        if !(6144 + 16 * 16 * 4..=16384).contains(&streams(&buffers)) {
            return 1;
        }
        for dst in targets {
            // SAFETY: The final flush retired both exclusively owned destinations.
            unsafe { v3d::destroy_buffer(self.device, dst.buffer) };
        }
        println!("PASS large uploads take turns with their buffers");
        0
    }

    pub(super) fn short_draws(&self) -> i32 {
        let mut targets = Vec::with_capacity(8);
        for _ in 0..8 {
            let Some(target) = self.image(c"short draw destination", 64, 16, 256, 4, 16 * 256)
            else {
                return 2;
            };
            targets.push(target);
        }
        let mut pixels = [0; 32 * 16];
        let hardware = self.connection.is_some();
        for pass in -1..if hardware { 9 } else { 1 } {
            v3d::window::reset_metrics();
            let start = v3d::now_ns();
            for i in 0..64 {
                pixels.fill(0xff230000 | (i as u32 + 1));
                if !self.upload_image(&targets[i % 8], &pixels, [32, 16, 32], [0, 64]) {
                    return 2;
                }
            }
            entry_ffi::flush_shared();
            let elapsed = v3d::now_ns().wrapping_sub(start);
            let metrics = v3d::window::metrics();
            if pass >= 0 {
                println!(
                    "short draws {} sync_KiB {} elapsed_us {}",
                    metrics.jobs,
                    metrics.sync_bytes / 1024,
                    elapsed / 1000
                );
            }
            if metrics.jobs != 64 {
                return 1;
            }
            if hardware {
                for (i, target) in targets.iter().enumerate() {
                    // SAFETY: This 64 by 16 mapped target is fully drawn and the
                    // queue has completed CPU synchronization before the read.
                    let output = unsafe {
                        core::slice::from_raw_parts(
                            v3d::window::mapping(target.buffer).cast::<u32>(),
                            64 * 16,
                        )
                    };
                    if output
                        .iter()
                        .any(|&pixel| pixel != (0xff230000 | (57 + i as u32)))
                    {
                        return 1;
                    }
                }
            }
        }
        for column in 0..16 {
            pixels.fill(0xff780000 | (column + 1));
            if !self.upload_image(
                &targets[0],
                &pixels,
                [32, 16, 32],
                [column * 4, column * 4 + 4],
            ) {
                return 2;
            }
        }
        entry_ffi::flush_shared();
        if hardware {
            // SAFETY: The final sixteen strips cover this whole synchronized BO.
            let output = unsafe {
                core::slice::from_raw_parts(
                    v3d::window::mapping(targets[0].buffer).cast::<u32>(),
                    64 * 16,
                )
            };
            if output
                .iter()
                .enumerate()
                .any(|(i, &pixel)| pixel != (0xff780000 | (i as u32 % 64 / 4 + 1)))
            {
                return 1;
            }
        }
        for dst in targets {
            // SAFETY: The final flush and mapping checks have returned.
            unsafe { v3d::destroy_buffer(self.device, dst.buffer) };
        }
        println!("PASS short draws and mixed stream boundaries");
        0
    }
}
