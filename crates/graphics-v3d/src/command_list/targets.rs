//! Render target, packet and sampler checks for the offline command lists.
use super::*;
use crate::job::{
    draw,
    render::{DepthTarget, LOAD},
};
use crate::job_ffi::render::set_zs_targets;
use std::format;

fn target(surf: Surface, layer_stride: u32) -> Target {
    Target {
        surf,
        layer_stride,
        load: CLEAR,
        store: true,
        clear: [0.0; 4],
        resolve: Surface::default(),
    }
}

/// # Safety
/// Keep the device and target buffers alive until the returned job is destroyed.
unsafe fn begin(dev: *mut Device, target: &Target, samples: u32, layers: u32) -> Option<Box<Job>> {
    let mut job = Box::<Job>::new_uninit();
    let size = [target.surf.width, target.surf.height];
    // SAFETY: Setup copies the single live target and initializes the
    // stationary job before reporting success. Invalid combinations may
    // be rejected before initialization and must never be read.
    unsafe {
        if !setup::begin_targets(
            dev,
            job.as_mut_ptr(),
            null_mut(),
            (target, 1),
            size,
            samples,
            layers,
        ) {
            return None;
        }
        Some(job.assume_init())
    }
}

/// # Safety
/// Supply a live exclusive job before drawing, with no depth attachment.
unsafe fn depth(job: &mut Job) {
    // SAFETY: The transient depth buffer has no external backing BO.
    unsafe { set_zs_targets(job, [DepthTarget::default(); 2], D32F, 1.0, 0) }
}

/// # Safety
/// Keep the idle framebuffer and its device alive until this job is released.
pub(super) unsafe fn edge(dev: *mut Device, fb: Surface) {
    let t = Target {
        load: LOAD,
        ..target(fb, 0)
    };
    let [w, h] = SCREEN;
    // SAFETY: All bounds lie within the single live framebuffer.
    unsafe {
        let mut job = begin(dev, &t, 1, 1).expect("edge begin");
        job.render_bbox_only = true;
        job.bb_x0 = w - 1;
        job.bb_y0 = h - 1;
        job.bb_x1 = w;
        job.bb_y1 = h;
        end(&mut job, "edge");
        let [x0, y0, x1, y1] = job.store_bounds.coordinates();
        check!(
            job.perf_st_emit == 1
                && x0 > 0
                && y0 > 0
                && x0 < w as i32 - 1
                && y0 < h as i32 - 1
                && x1 == w as i32
                && y1 == h as i32,
            "last stored supertile must expand the clip and end at the framebuffer edge"
        );
        destroy(&mut job);
    }
}

impl Scene<'_> {
    /// # Safety
    /// Retain this scene and its idle mapped buffers throughout encoding.
    pub(super) unsafe fn resolve(&self) {
        let size @ [w, h] = [64, 48];
        // SAFETY: The four-sample target uses twice the pitch and height.
        // Both BOs, the texture, vertex data, pipeline and single draw target
        // remain live until decoding completes and the job is destroyed.
        unsafe {
            let mut pipe = quad::build(self.dev, Case::Resolve, None).expect("4x pipeline compile");
            check!(pipe.msaa && !pipe.sample_rate, "4x pipeline compile");
            let samples = buffer(self.dev, 2 * w * 4 * 2 * h, c"ms_samples");
            let resolve = buffer(self.dev, w * 4 * h, c"ms_resolve");
            let mut t = target(
                job::raster_surface(samples, 0, w, h, 2 * w * 4, RGBA8_UNORM),
                0,
            );
            t.resolve = job::raster_surface(resolve, 0, w, h, w * 4, RGBA8_UNORM);
            let mut job = begin(self.dev, &t, 4, 1).expect("job C begin");
            check!(
                job.msaa && job.tile_w * job.tile_h < 64 * 64,
                "job C: 4x tile buffer (tile {}x{})",
                job.tile_w,
                job.tile_h
            );
            depth(&mut job);
            let rt = draw::Target::all_channels();
            let mut draw = self.quad(&pipe, size);
            draw.rt = &rt;
            check!(encode(&mut job, &draw), "job C draw");
            check!(
                !encode(&mut job, &self.quad(&self.pipe, SCREEN)) && job.failed,
                "job C: 1x pipeline not refused"
            );
            job.failed = false;
            let submit = end(&mut job, "C");
            let (errors, _) =
                self.log
                    .validate(c"== job C (4x quad + resolve) ==\n", &job, &submit);
            output::dump(self.dir, "msaa.clif", &job, &submit);
            let clif = output::read(self.dir, "msaa.clif", 1 << 20);
            for want in [
                "Multisample Mode (4x): 1",
                "Rasterizer Oversample Mode: 1",
                "Decimate mode: 3 /* all samples */",
                "Decimate mode: 1 /* 4x */",
            ] {
                check!(clif.contains(want), "job C: no '{want}' in msaa.clif");
            }
            println!(
                "job C: 4x quad + resolve, tile {}x{}, {errors} validation error(s)",
                job.tile_w, job.tile_h
            );
            destroy(&mut job);
            destroy_pipeline(self.dev, &mut pipe);
            release_buffer(self.dev, samples);
            release_buffer(self.dev, resolve);
        }
    }

    /// # Safety
    /// Retain this scene and its idle mapped buffers throughout encoding.
    pub(super) unsafe fn layers(&self) {
        let size @ [w, h] = [200u32, 136];
        let layers = 3;
        let pitch = w * 4;
        let stride = (pitch * h + 255) & !255;
        // SAFETY: The mapping covers all three aligned layers. The invalid
        // sample count and primitive are rejected before any resource access
        // specific to those shapes. All live inputs outlast the valid draw.
        unsafe {
            let mut pipe =
                quad::build(self.dev, Case::Layers, None).expect("layered pipeline compile");
            check!(
                pipe.has_gs
                    && pipe.gs.qpu_count != 0
                    && pipe.gs_bin.qpu_count != 0
                    && pipe.vpm_gd != 0
                    && pipe.vpm_bin_gd != 0,
                "layered pipeline compile (GS {}/{} instructions, Gd {}/{})",
                pipe.gs_bin.qpu_count,
                pipe.gs.qpu_count,
                pipe.vpm_bin_gd,
                pipe.vpm_gd
            );
            let bo = buffer(self.dev, stride * layers, c"layers");
            let t = target(job::raster_surface(bo, 0, w, h, pitch, RGBA8_UNORM), stride);
            let mut job = begin(self.dev, &t, 1, layers).expect("job D begin");
            if let Some(mut bad) = begin(self.dev, &t, 4, layers) {
                check!(false, "job D: layered 4x targets not refused");
                destroy(&mut bad);
            }
            depth(&mut job);
            let rt = draw::Target::all_channels();
            let mut draw = self.quad(&pipe, size);
            draw.rt = &rt;
            draw.instances(layers);
            check!(encode(&mut job, &draw), "job D draw");
            draw.lines();
            check!(
                !encode(&mut job, &draw) && job.failed,
                "job D: lines through a triangle layer GS not refused"
            );
            job.failed = false;
            let submit = end(&mut job, "D");
            let (errors, st) =
                self.log
                    .validate(c"== job D (layered quad, 3 layers) ==\n", &job, &submit);
            check!(
                st.gs_records == 1,
                "job D: {} GS shader records",
                st.gs_records
            );
            output::dump(self.dir, "layered.clif", &job, &submit);
            let clif = output::read(self.dir, "layered.clif", 1 << 21);
            // Match whole, newline-delimited records even when two share a delimiter.
            let records = |name: &str| {
                let marker = format!("\n{name}\n");
                clif.as_bytes()
                    .windows(marker.len())
                    .filter(|&w| w == marker.as_bytes())
                    .count()
            };
            let lists = records("GENERIC_TILE_LIST");
            let bases = records("MULTICORE_RENDERING_TILE_LIST_BASE");
            check!(
                clif.contains("\nGL_G_SHADER\n")
                    && clif.contains("Number of Layers: 3")
                    && clif.contains("Geometry Render Mode Shader Code Address: [gs+")
                    && clif.contains("Geometry Bin Mode Shader Code Address: [gs_bin+"),
                "job D: GS shader state / 3 layers / GS code missing from layered.clif"
            );
            check!(
                lists == layers as usize && bases == layers as usize,
                "job D: {lists} generic tile lists, {bases} tile list bases for {layers} layers"
            );
            for k in 1..layers {
                let want = format!("0x{:08x}", (*bo).offset.wrapping_add(k * stride));
                check!(
                    clif.contains(&want),
                    "job D: no store to layer {k} ({want})"
                );
            }
            println!(
                "job D: layered quad, {layers} layers {w}x{h}, {lists} generic tile lists, {errors} validation error(s)"
            );
            destroy(&mut job);
            destroy_pipeline(self.dev, &mut pipe);
            release_buffer(self.dev, bo);
        }
    }

    /// # Safety
    /// Retain this scene and its idle mapped buffers throughout encoding.
    pub(super) unsafe fn points(&self) {
        let size @ [w, h] = [64, 64];
        let layers = 2;
        let pitch = w * 4;
        let stride = pitch * h;
        // SAFETY: Both independently owned point pipelines remain live for
        // the complete job. The target covers two non-overlapping layers.
        unsafe {
            let mut plain = quad::build(self.dev, Case::Points, None)
                .expect("job E: per-vertex point size pipeline compile");
            let mut layered = quad::build(self.dev, Case::LayeredPoints, None)
                .expect("job E: layered per-vertex point size pipeline compile");
            let bo = buffer(self.dev, stride * layers, c"points");
            let t = target(job::raster_surface(bo, 0, w, h, pitch, RGBA8_UNORM), stride);
            let mut job = begin(self.dev, &t, 1, layers).expect("job E begin");
            depth(&mut job);
            let rt = draw::Target::all_channels();
            let mut draw = self.quad(&plain, size);
            draw.rt = &rt;
            draw.points();
            check!(encode(&mut job, &draw), "job E draw (points)");
            draw.pipeline = &layered;
            draw.instances(layers);
            check!(encode(&mut job, &draw), "job E draw (layered points)");
            let submit = end(&mut job, "E");
            let (errors, _) =
                self.log
                    .validate(c"== job E (points sized per vertex) ==\n", &job, &submit);
            output::dump(self.dir, "points.clif", &job, &submit);
            let clif = output::read(self.dir, "points.clif", 1 << 21);
            let on = clif.matches("Point size in shaded vertex data: 1").count();
            let off = clif.matches("Point size in shaded vertex data: 0").count();
            check!(
                on == 2 && off == 0,
                "job E: {on} shader records with the point size in the VPM, {off} without (want 2, 0)"
            );
            println!(
                "job E: points sized per vertex, {on} shader records take the size from the VPM, {errors} validation error(s)"
            );
            destroy(&mut job);
            destroy_pipeline(self.dev, &mut plain);
            destroy_pipeline(self.dev, &mut layered);
            release_buffer(self.dev, bo);
        }
    }

    /// # Safety
    /// Retain this scene and its idle mapped buffers throughout encoding.
    pub(super) unsafe fn depth_bias(&self) {
        // SAFETY: The existing framebuffer, quad and texture cover the full
        // viewport and all six vertices until this job is released.
        unsafe {
            let mut job = clear(self.dev, &self.fb);
            depth(&mut job);
            let mut draw = self.quad(&self.pipe, SCREEN);
            draw.depth_bias();
            check!(encode(&mut job, &draw), "job F draw");
            let submit = end(&mut job, "F");
            let (errors, _) = self
                .log
                .validate(c"== job F (depth bias clamp) ==\n", &job, &submit);
            output::dump(self.dir, "depth_bias.clif", &job, &submit);
            let clif = output::read(self.dir, "depth_bias.clif", 1 << 21);
            let limit = clif
                .split_once("Limit: ")
                .and_then(|(_, tail)| tail.split_ascii_whitespace().next())
                .map(|token| token.get(..31).unwrap_or(token))
                .unwrap_or("");
            check!(
                limit
                    .parse::<f64>()
                    .is_ok_and(|n| (n - 0.0045).abs() < 1e-6),
                "job F: DEPTH_OFFSET Limit is '{limit}' (want 0.0045)"
            );
            println!(
                "job F: depth bias clamp, DEPTH_OFFSET Limit {limit}, {errors} validation error(s)"
            );
            destroy(&mut job);
        }
    }

    /// # Safety
    /// Retain this scene and its idle mapped buffers throughout encoding.
    pub(super) unsafe fn sampler(&self) {
        // SAFETY: The same texture mapping is used for the encoded sampler
        // record. No GPU work runs on the offline device.
        unsafe {
            let mut job = clear(self.dev, &self.fb);
            let mut draw = self.quad(&self.pipe, SCREEN);
            draw.textures[0].lod_clamps();
            check!(encode(&mut job, &draw), "job G draw");
            let submit = end(&mut job, "G");
            let (errors, st) = self.log.validate(
                c"== job G (sampler LOD clamps, anisotropy) ==\n",
                &job,
                &submit,
            );
            let (lo, hi, aniso, max) = (
                st.sampler_min_lod,
                st.sampler_max_lod,
                st.sampler_aniso,
                st.sampler_max_aniso,
            );
            check!(
                st.samplers > 0 && lo == 1.5 && hi == 2.5 && aniso && max == 3,
                "job G: SAMPLER_STATE has LOD {lo}..{hi}, anisotropy {}/{max} (want 1.5..2.5, enabled, 3 = 16x)",
                u8::from(aniso)
            );
            println!(
                "job G: SAMPLER_STATE Min/Max Level-of-Detail {lo}/{hi}, anisotropy {} (Maximum Anisotropy {max}), {errors} validation error(s)",
                if aniso { "on" } else { "off" }
            );
            destroy(&mut job);
        }
    }
}
