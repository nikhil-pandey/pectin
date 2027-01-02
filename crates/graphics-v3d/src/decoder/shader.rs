//! Walk the QPU instructions beside the uniform stream. TMU configuration
//! writes can be separated from the trigger by other scheduled instructions.
#![forbid(unsafe_code)]
use super::Validator;
use pectin_graphics_layout::image::{block, format::ASTC_4X4};

impl Validator<'_> {
    pub(super) fn shader_record(&mut self, record: u32, attributes: u32, after_geometry: bool) {
        self.stats.shader_records = self.stats.shader_records.wrapping_add(1);
        if record & 31 != 0 && !after_geometry {
            error!(self, "shader record 0x{record:08x} not 32-byte aligned");
        }
        let bytes = 32 + attributes * 16;
        let Some([cs, cu, vs, vu, fs, fu]) = self.mesa.shaders(record, bytes) else {
            error!(
                self,
                "shader record 0x{record:08x} (+{bytes} bytes) not inside a job BO"
            );
            return;
        };
        self.shader(cs, cu, "coordinate shader");
        self.shader(vs, vu, "vertex shader");
        self.shader(fs, fu, "fragment shader");
        if [cu, vu, fu].iter().any(|&at| !self.mesa.resident(at, 4)) {
            error!(
                self,
                "shader record 0x{record:08x}: uniform stream outside the job BOs"
            );
        }
        for i in 0..attributes {
            let address = self.mesa.attribute(record.wrapping_add(32 + i * 16));
            if !self.mesa.resident(address, 4) {
                error!(
                    self,
                    "attribute {i} address 0x{address:08x} outside the job BOs"
                );
            }
        }
    }

    pub(super) fn geometry_record(&mut self, record: u32, attributes: u32) {
        if record & 31 != 0 {
            error!(self, "GS shader record 0x{record:08x} not 32-byte aligned");
        }
        let Some(
            [
                bin,
                bu,
                render,
                ru,
                format,
                instances,
                bin_size,
                render_size,
            ],
        ) = self.mesa.geometry(record)
        else {
            error!(
                self,
                "GS shader record 0x{record:08x} (+36 bytes) not inside a job BO"
            );
            return;
        };
        self.shader(bin, bu, "geometry shader (bin)");
        self.shader(render, ru, "geometry shader (render)");
        if !self.mesa.resident(bu, 4) || !self.mesa.resident(ru, 4) {
            error!(
                self,
                "GS shader record 0x{record:08x}: uniform stream outside the job BOs"
            );
        }
        if format > 2 || instances == 0 {
            error!(
                self,
                "GS shader record 0x{record:08x}: output format {format}, {instances} instances"
            );
        }
        for (mode, size) in [("bin", bin_size), ("render", render_size)] {
            if size == 0 {
                error!(
                    self,
                    "GS shader record 0x{record:08x}: {mode} GS output segment of 0 sectors"
                );
            }
        }
        self.stats.gs_records = self.stats.gs_records.wrapping_add(1);
        // The usual record immediately follows the two sets of geometry
        // parameters, without padding to the next 32-byte boundary.
        self.shader_record(record.wrapping_add(36), attributes, true);
    }

    fn shader(&mut self, address: u32, uniforms: u32, what: &str) {
        if address & 7 != 0 {
            error!(
                self,
                "{what} code address 0x{address:08x} not 8-byte aligned"
            );
        }
        let mut instructions = 0;
        let mut switches = 0;
        let mut reads = 0;
        let mut parameter = 0;
        for i in 0..16384 {
            let Some(word) = self.mesa.code(address.wrapping_add(i * 8)) else {
                break;
            };
            if word == 0 {
                break;
            }
            let Some(
                [
                    thrsw,
                    ldunif,
                    ldunifrf,
                    wrtmuc,
                    add_magic,
                    add,
                    mul_magic,
                    mul,
                    branch,
                ],
            ) = self.mesa.instruction(word)
            else {
                error!(
                    self,
                    "{what} instruction {i} (0x{word:016x}) does not decode"
                );
                return;
            };
            instructions += 1;
            switches += u32::from(thrsw);
            if ldunif != 0 || ldunifrf != 0 || branch != 0 || wrtmuc != 0 {
                let Some(value) = self.mesa.uniform(uniforms.wrapping_add(reads * 4)) else {
                    error!(
                        self,
                        "{what}: uniform {reads} (instruction {i}) outside the job BOs"
                    );
                    return;
                };
                if wrtmuc != 0 {
                    self.config(what, parameter, value);
                    parameter += 1;
                }
                reads += 1;
            }
            // TMUA, TMUAU, TMUS, TMUSCM, TMUSF, TMUSLOD reset the
            // parameter index after any uniform read by this instruction.
            for (magic, target) in [(add_magic, add), (mul_magic, mul)] {
                if magic != 0 && matches!(target, 12 | 13 | 33 | 40..=42) {
                    parameter = 0;
                }
            }
        }
        if instructions == 0 {
            error!(
                self,
                "{what} at 0x{address:08x} is empty or outside the job BOs"
            );
        } else if switches == 0 {
            error!(
                self,
                "{what} at 0x{address:08x} ({instructions} instructions) has no thread end"
            );
        }
    }

    fn config(&mut self, what: &str, parameter: u32, value: u32) {
        let state = value & !31;
        if parameter == 1 {
            let Some([min, max, enabled, limit]) = self.mesa.sampler(state) else {
                error!(
                    self,
                    "{what}: TMU config P1 (sampler) 0x{value:08x} points outside the job BOs"
                );
                return;
            };
            self.stats.samplers = self.stats.samplers.wrapping_add(1);
            self.stats.sampler_min_lod = f32::from_bits(min);
            self.stats.sampler_max_lod = f32::from_bits(max);
            self.stats.sampler_aniso = enabled != 0;
            self.stats.sampler_max_aniso = limit;
        } else if parameter == 0 {
            let Some([kind, width, height, pointer]) = self.mesa.texture(state) else {
                error!(
                    self,
                    "{what}: TMU config P0 (texture) 0x{value:08x} points outside the job BOs"
                );
                return;
            };
            let (w, h, bpp) = match kind {
                0 | 97 => (1, 1, 1), // R8 and R8UI
                2 | 21 => (1, 1, 2), // RG8 and DEPTH_COMP16
                18 => (1, 1, 8),     // RGBA16F
                64..=77 => {
                    let block = block(ASTC_4X4 + kind - 64);
                    (u32::from(block.width), u32::from(block.height), 16)
                }
                _ => (1, 1, 4),
            };
            let bytes = width
                .div_ceil(w)
                .wrapping_mul(height.div_ceil(h))
                .wrapping_mul(bpp);
            // The low six bits encode flip, transfer function and reverse.
            let base = pointer & !63;
            if !self.mesa.resident(base, bytes.max(1)) {
                error!(
                    self,
                    "{what}: texture {width}x{height} at 0x{base:08x} is not inside a job BO"
                );
            }
        }
    }
}
