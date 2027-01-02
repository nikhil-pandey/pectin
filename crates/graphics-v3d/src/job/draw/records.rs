//! V3D 7.1 shader and vertex records, following Mesa 26.3.2
//! src/broadcom/cle/v3d_packet.xml and v3dx_draw.c through mfv3d_job.c.
//! See third_party/licenses/mesa.txt.

use super::{Buffers, Commands, Encoder, Program, VertexData};

impl Program<'_> {
    fn record(self, output: &mut [u8], buffers: &mut Buffers, uniforms: u32) {
        let code = buffers.add(self.code)
            | u32::from(self.threads == 4)
            | (u32::from(self.single_seg) << 1);
        output[..4].copy_from_slice(&code.to_le_bytes());
        output[4..8].copy_from_slice(&uniforms.to_le_bytes());
    }
}

impl VertexData {
    fn builtins(&self) -> u32 {
        u32::from(self.uses_vid != 0)
            | (u32::from(self.uses_iid != 0) << 1)
            | (u32::from(self.uses_biid != 0) << 2)
    }
}

impl Encoder<'_> {
    pub(super) fn geometry(
        &self,
        commands: &mut Commands<'_>,
        buffers: &mut Buffers,
        [bin, render]: [u32; 2],
        invocations: u8,
    ) {
        let p = self.inputs.pipeline;
        let mut record = [0; 16];
        self.inputs.gs_bin.record(&mut record, buffers, bin);
        self.inputs.gs.record(&mut record[8..], buffers, render);
        commands.emit(&record);

        // Common params use one clockwise triangle tessellation invocation.
        // Both triangle primitive classes emit triangle strips.
        let format = p.gs_prim.min(2);
        let instances = invocations & 31;
        commands.emit(&[0x40, 0x10, (format << 1) | (instances << 3), 0]);

        // Bin then render. Unused tessellation stages use one sector, 16-way
        // packing and the minimum batch and segment counts (encoded as zero).
        for (width, sectors, vertices) in [
            (p.vpm_bin_gs_width, p.vpm_bin_gd, p.vpm_bin_gv),
            (p.vpm_gs_width, p.vpm_gd, p.vpm_gv),
        ] {
            let pack = match width {
                16 => 0,
                8 => 1,
                4 => 2,
                _ => 3,
            };
            commands.emit(&[
                4,
                1,
                1,
                sectors as u8 | (pack << 6),
                0,
                0,
                0,
                (vertices as u8) << 1,
            ]);
        }
    }

    pub(super) fn shader(
        &self,
        commands: &mut Commands<'_>,
        buffers: &mut Buffers,
        [fsu, vsu, csu]: [u32; 3],
        point_size: bool,
    ) {
        let p = self.inputs.pipeline;
        let cs = self.info.cs;
        let vs = self.info.vs;
        let fs = self.info.fs;
        let pid = fs.uses_pid != 0
            || self
                .info
                .geometry
                .is_some_and(|(bin, render)| render.uses_pid != 0 || bin.uses_pid != 0);
        let depth = u32::from(fs.writes_z != 0) | (u32::from(fs.disable_ez != 0) << 1);
        let shading = u32::from(p.sample_rate)
            | (u32::from(pid) << 1)
            | (u32::from(fs.uses_pid != 0 && !p.has_gs) << 2)
            | (u32::from(fs.wait_first != 0) << 4)
            | (u32::from(fs.implicit_varyings == 0) << 5);

        // V3D 7.1.10 inserts base-vertex and draw-index bits for CS and VS.
        // The real pixel centre W bit also moves relative to depth writes.
        let mut header = u32::from(point_size) | (1 << 1) | (cs.builtins() << 2);
        if self.draw_index {
            header |= (vs.builtins() << 7)
                | (depth << 12)
                | (u32::from(fs.uses_center_w != 0) << 15)
                | (shading << 16);
        } else {
            header |= (vs.builtins() << 5)
                | (depth << 8)
                | (u32::from(fs.uses_center_w != 0) << 12)
                | (shading << 13);
        }
        let mut packet = [0; 32];
        packet[..4].copy_from_slice(&header.to_le_bytes());
        packet[3] = fs.num_inputs;
        packet[4] = (cs.vpm_output_size | (p.vpm_bin_ve << 4)) as u8;
        packet[5] = (cs.vpm_input_size | (p.vpm_bin_as.wrapping_sub(1) << 4)) as u8;
        packet[6] = (vs.vpm_output_size | (p.vpm_ve << 4)) as u8;
        packet[7] = (vs.vpm_input_size | (p.vpm_as.wrapping_sub(1) << 4)) as u8;
        // Generated packers also register code relocations in this order.
        self.inputs.fs.record(&mut packet[8..], buffers, fsu);
        self.inputs.vs.record(&mut packet[16..], buffers, vsu);
        self.inputs.cs.record(&mut packet[24..], buffers, csu);
        commands.emit(&packet);
    }

    pub(super) fn attributes(&self, commands: &mut Commands<'_>, buffers: &mut Buffers) {
        let p = self.inputs.pipeline;
        let d = self.inputs.draw;
        if p.num_vattrs == 0 {
            // V3D still needs one dummy float read by both shaders.
            let mut packet = [0; 16];
            packet[..4].copy_from_slice(&self.indirect_base.to_le_bytes());
            packet[4] = (2 << 2) | 1;
            packet[5] = 0x11;
            commands.emit(&packet);
            return;
        }
        let mut loaded = false;
        for i in 0..p.num_vattrs as usize {
            let slot = d.slot(i);
            let vb = if slot == 0 {
                &d.vb
            } else {
                &d.extra_vbs[slot - 1]
            };
            let address = buffers
                .add(self.inputs.vertex[slot])
                .wrapping_add(vb.offset)
                .wrapping_add(d.attr_offsets[i]);
            let mut coord = self.info.cs.vattr_sizes[i];
            // Mesa GFXH-930 / GFXH-1602. Force the first read when builtins
            // are used, otherwise force the last if there was no earlier read.
            loaded |= coord != 0;
            if !loaded
                && ((i == 0 && self.info.cs.builtins() != 0) || i + 1 == p.num_vattrs as usize)
            {
                coord = 1;
                loaded = true;
            }
            let mut packet = [0; 16];
            packet[..4].copy_from_slice(&address.to_le_bytes());
            packet[4] = attribute(d.attr_type[i]) | (p.vattr_components[i] & 3);
            packet[5] = coord | (self.info.vs.vattr_sizes[i] << 4);
            packet[6..8].copy_from_slice(&(d.attr_divisor[i] as u16).to_le_bytes());
            packet[8..12].copy_from_slice(&vb.stride.to_le_bytes());
            packet[12..].copy_from_slice(&0x00ff_ffffu32.to_le_bytes());
            commands.emit(&packet);
        }
    }
}

// mf_attr_type to GL_SHADER_STATE_ATTRIBUTE_RECORD. Integer, normalized
// and scaled reads share the same underlying component type.
fn attribute(kind: u8) -> u8 {
    const HALF: u8 = 1 << 2;
    const FLOAT: u8 = 2 << 2;
    const BYTE: u8 = 4 << 2;
    const SHORT: u8 = 5 << 2;
    const INT: u8 = 6 << 2;
    const PACKED: u8 = 7 << 2;
    const SIGNED: u8 = 1 << 5;
    const NORMALIZED: u8 = 1 << 6;
    const INTEGER: u8 = 1 << 7;
    match kind {
        1 => HALF,
        2 => BYTE | NORMALIZED,
        3 => BYTE | SIGNED | NORMALIZED,
        4 => SHORT | NORMALIZED,
        5 => SHORT | SIGNED | NORMALIZED,
        6 => INT | INTEGER,
        7 => INT | SIGNED | INTEGER,
        8 => SHORT | INTEGER,
        9 => BYTE | INTEGER,
        10 => BYTE,
        11 => BYTE | SIGNED | INTEGER,
        12 => BYTE | SIGNED,
        13 => SHORT,
        14 => SHORT | SIGNED | INTEGER,
        15 => SHORT | SIGNED,
        16 => INT,
        17 => INT | SIGNED,
        18 => PACKED | NORMALIZED,
        19 => PACKED | SIGNED | NORMALIZED,
        _ => FLOAT,
    }
}
