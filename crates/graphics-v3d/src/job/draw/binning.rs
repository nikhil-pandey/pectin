//! Per-draw binning commands, adapted from mfv3d_job.c, Mesa 26.3.2
//! src/broadcom/cle/v3d_packet.xml, v3dvx_cmd_buffer.c and v3dx_emit.c.
//! See third_party/licenses/mesa.txt.

use super::{
    Blend, Buffers, Commands, Draw, Encoder, Job, LINE_STRIP, LINES, POINTS, StencilFace,
    TRIANGLE_FAN, TRIANGLE_STRIP, Target, Viewport,
};
use crate::job::render::Rect;
use crate::job::target::half;

impl Commands<'_> {
    fn word(&mut self, opcode: u8, value: u32) {
        let [a, b, c, d] = value.to_le_bytes();
        self.emit(&[opcode, a, b, c, d]);
    }

    fn pair(&mut self, opcode: u8, first: u32, second: u32) {
        let mut packet = [0; 9];
        packet[0] = opcode;
        packet[1..5].copy_from_slice(&first.to_le_bytes());
        packet[5..].copy_from_slice(&second.to_le_bytes());
        self.emit(&packet);
    }

    fn stencil(&mut self, face: &StencilFace, front: bool, back: bool) {
        self.emit(&[
            80,
            face.reference,
            face.compare_mask,
            face.func | (face.fail_op << 3) | (face.depth_fail_op << 6),
            (face.depth_fail_op >> 2)
                | (face.pass_op << 1)
                | (u8::from(front) << 4)
                | (u8::from(back) << 5),
            face.write_mask,
        ]);
    }

    fn blend(&mut self, mask: u8, target: &Blend) {
        self.emit(&[
            84,
            target.mode_a | (target.src_a << 4),
            target.dst_a | (target.mode_rgb << 4),
            target.src_rgb | (target.dst_rgb << 4),
            mask,
        ]);
    }

    fn varyings(&mut self, opcode: u8, flags: [u32; 3]) {
        let mut first = true;
        for (i, value) in flags.into_iter().enumerate() {
            if value != 0 {
                // The first packet clears all higher and any lower groups.
                // Later ones change only their own 24 varyings.
                let clear = if first {
                    0x40 | (u8::from(i != 0) << 4)
                } else {
                    0
                };
                let [a, b, c, _] = value.to_le_bytes();
                self.emit(&[opcode, clear | i as u8, a, b, c]);
                first = false;
            }
        }
        if first {
            self.emit(&[opcode - 1]); // ZERO_ALL_*_FLAGS
        }
    }
}

impl Draw {
    fn configure(&self, commands: &mut Commands<'_>, msaa: bool, blend: bool) {
        let depth = if self.depth_enable {
            self.depth_func
        } else {
            7
        };
        // Metal's winding is top-left, while V3D evaluates it bottom-left.
        // Oversampling needs the perpendicular end-cap line rule.
        commands.emit(&[
            96,
            u8::from(self.cull_mode != 1)
                | (u8::from(self.cull_mode != 2) << 1)
                | (u8::from(self.front_ccw) << 2)
                | (u8::from(self.depth_bias_enable) << 3)
                | (u8::from(msaa) << 4)
                | (u8::from(self.depth_bounds_enable) << 5)
                | (u8::from(msaa) << 6),
            (u8::from(self.depth_clamp) << 2)
                | (u8::from(self.wireframe) << 3)
                | (depth << 4)
                | (u8::from(self.depth_enable && self.depth_write) << 7),
            (u8::from(self.stencil_enable) << 2)
                | (u8::from(blend) << 3)
                | (u8::from(self.wirepoints) << 4)
                | (u8::from(self.provoking_first) << 5)
                | (if self.opengl_depth { 1 } else { 2 } << 6),
        ]);
        if self.stencil_enable {
            commands.stencil(&self.stencil_front, true, !self.stencil_two_sided);
            if self.stencil_two_sided {
                commands.stencil(&self.stencil_back, false, true);
            }
        }
    }

    fn blend(&self, commands: &mut Commands<'_>, targets: Option<&[Target]>, enabled: bool) {
        if let Some(targets) = targets {
            let mut disable = 0;
            let mut mask = 0;
            for (i, target) in targets.iter().enumerate() {
                disable |= u32::from(!target.write_mask & 15) << (4 * i);
                mask |= u8::from(target.blend) << i;
            }
            commands.word(87, disable);
            commands.emit(&[83, mask]);
            for (i, target) in targets.iter().enumerate() {
                if target.blend {
                    commands.blend(1 << i, &target.factors);
                }
            }
            if mask != 0 && self.has_blend_color {
                let [r, g, b, a] = self.blend_color.map(|v| u32::from(half(v)));
                commands.pair(86, r | (g << 16), b | (a << 16));
            }
        } else {
            commands.word(87, u32::from(self.write_disable & 15));
            commands.emit(&[83, u8::from(enabled)]);
            if enabled {
                // WindowServer's premultiplied source-over default.
                const SOURCE_OVER: Blend = Blend {
                    src_rgb: 1,
                    dst_rgb: 7,
                    mode_rgb: 0,
                    src_a: 1,
                    dst_a: 7,
                    mode_a: 0,
                };
                commands.blend(
                    1,
                    if self.blend_custom {
                        &self.factors
                    } else {
                        &SOURCE_OVER
                    },
                );
            }
        }
    }

    fn samples_and_depth(&self, commands: &mut Commands<'_>) {
        // Coverage and depth offsets use only the upper half of binary32.
        // V3D does not reset the sample mask to all samples between draws.
        let (mask, coverage) = if self.has_sample_mask {
            (self.sample_mask, self.sample_coverage)
        } else {
            (15, 1.0)
        };
        commands.word(91, u32::from(mask) | (coverage.to_bits() & 0xffff_0000));
        if self.depth_bounds_enable {
            commands.pair(
                93,
                self.depth_bounds_min.to_bits(),
                self.depth_bounds_max.to_bits(),
            );
        }
        if self.depth_bias_enable {
            let bias = (self.depth_bias_factor.to_bits() >> 16)
                | (self.depth_bias_units.to_bits() & 0xffff_0000);
            commands.pair(106, bias, self.depth_bias_limit.to_bits());
        } else {
            commands.pair(106, 0, 0);
        }
    }

    fn clip(&self, job: &mut Job, commands: &mut Commands<'_>, viewport: &Viewport) {
        let mut x0 = self.vp_x.min(self.vp_x + self.vp_w) as u32;
        let mut y0 = self.vp_y.min(self.vp_y + self.vp_h) as u32;
        let mut x1 = self.vp_x.max(self.vp_x + self.vp_w).min(job.width as f32) as u32;
        let mut y1 = self.vp_y.max(self.vp_y + self.vp_h).min(job.height as f32) as u32;
        if self.has_scissor {
            x0 = x0.max(self.sc_x0);
            y0 = y0.max(self.sc_y0);
            x1 = x1.min(self.sc_x1);
            y1 = y1.min(self.sc_y1);
        }
        if x1 > x0 && y1 > y0 {
            job.expand(Rect {
                x0: x0 as i32,
                y0: y0 as i32,
                x1: x1 as i32,
                y1: y1 as i32,
            });
        }
        commands.pair(
            107,
            (x0 & 0xffff) | (y0 << 16),
            (x1.saturating_sub(x0) & 0xffff) | (y1.saturating_sub(y0) << 16),
        );
        commands.pair(
            110,
            (viewport.scale_x * 64.0).to_bits(),
            (viewport.scale_y * 64.0).to_bits(),
        );
        commands.pair(111, viewport.scale_z.to_bits(), viewport.zmin.to_bits());
        let near = if self.opengl_depth {
            2.0 * viewport.zmin - viewport.zmax
        } else {
            viewport.zmin
        };
        commands.pair(
            109,
            near.min(viewport.zmax).to_bits(),
            near.max(viewport.zmax).to_bits(),
        );
        commands.pair(
            108,
            offset(self.vp_x + viewport.scale_x),
            offset(self.vp_y - viewport.scale_y),
        );
        commands.word(
            104,
            if self.point_size > 0.0 {
                self.point_size
            } else {
                1.0
            }
            .to_bits(),
        );
        commands.word(
            105,
            if self.line_width > 0.0 {
                self.line_width
            } else {
                1.0
            }
            .to_bits(),
        );
    }
}

fn offset(value: f32) -> u32 {
    // Negative translations require a signed coarse offset in 64-pixel
    // units. Round the remaining unsigned 14.8 value like Mesa's llroundf.
    let mut coarse = 0i32;
    let mut fine = value;
    if value < 0.0 {
        let tiles = value / 64.0;
        coarse = tiles as i32;
        coarse = coarse.saturating_sub(i32::from(coarse as f32 > tiles));
        fine -= 64.0 * coarse as f32;
    }
    let fixed = (f64::from(fine) * 256.0 + 0.5) as u32;
    ((coarse as u32) << 22) | (fixed & 0x00ff_ffff)
}

impl Encoder<'_> {
    pub(super) fn binning(
        &self,
        job: &mut Job,
        commands: &mut Commands<'_>,
        buffers: &mut Buffers,
        viewport: &Viewport,
        record: u32,
    ) {
        let d = self.inputs.draw;
        let p = self.inputs.pipeline;
        let blend = self
            .targets
            .map_or(p.blend_enable, |targets| targets.iter().any(|t| t.blend));
        d.configure(commands, job.msaa, blend);
        d.blend(commands, self.targets, blend);
        let counting = self.inputs.counter.present();
        if counting || job.counting {
            let address = if counting {
                job.counted = true;
                buffers
                    .add(self.inputs.counter)
                    .wrapping_add(d.counter_offset)
            } else {
                0
            };
            commands.word(92, address);
            job.counting = counting;
        }
        d.samples_and_depth(commands);
        commands.varyings(98, self.info.fs.flat);
        commands.varyings(100, self.info.fs.noperspective);
        commands.varyings(89, self.info.fs.centroid);
        d.clip(job, commands, viewport);
        commands.emit(&[71, (p.vpm_bin_vc | (p.vpm_vc << 4)) as u8]);
        commands.word(if p.has_gs { 66 } else { 64 }, record | p.num_vattrs.max(1));
        self.primitives(commands, buffers);
    }

    fn primitives(&self, commands: &mut Commands<'_>, buffers: &mut Buffers) {
        let d = self.inputs.draw;
        if d.base_vertex != 0 || d.first_instance != 0 {
            commands.pair(43, d.base_vertex as u32, d.first_instance);
        }
        let mut mode = match d.prim_type {
            POINTS => 0,
            LINES => 1,
            LINE_STRIP => 3,
            TRIANGLE_STRIP => 5,
            TRIANGLE_FAN => 6,
            _ => 4,
        };
        let mut count = d.vertex_count;
        let mut first = d.first_vertex;
        let index = self.inputs.index;
        if index.present() {
            let size = if d.index_buffer_size != 0 {
                d.index_buffer_size
            } else {
                index.size.saturating_sub(d.index_offset)
            };
            commands.pair(44, buffers.add(index).wrapping_add(d.index_offset), size);
            let kind = match d.index_type {
                1 => 2, // U32
                2 => 0, // U8
                _ => 1, // U16
            };
            mode |= kind << 6;
            first = first.wrapping_shl(kind.into());
            count |= u32::from(d.primitive_restart) << 31;
        }
        // Indexed and vertex-array primitive packets differ only in opcode
        // and the already resolved mode, restart bit and index units.
        let mut packet = [0; 14];
        packet[0] = if index.present() { 32 } else { 36 };
        packet[1] = mode;
        packet[2..6].copy_from_slice(&count.to_le_bytes());
        let pos = if d.instance_count > 1 {
            packet[0] += 2;
            packet[6..10].copy_from_slice(&d.instance_count.to_le_bytes());
            10
        } else {
            6
        };
        packet[pos..pos + 4].copy_from_slice(&first.to_le_bytes());
        commands.emit(&packet[..pos + 4]);
    }
}
