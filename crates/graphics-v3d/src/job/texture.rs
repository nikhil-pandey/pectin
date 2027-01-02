//! Texture and sampler state shared by draw and compute jobs. Adapted from
//! mfv3d_job.c and Mesa 26.3.2 v3dvx_image.c, v3dvx_device.c and
//! src/broadcom/cle/v3d_packet.xml. See third_party/licenses/mesa.txt.

use super::format::*;
use super::pack::Commands;
use super::{Surface, UIF_NO_XOR, UIF_XOR, uif_pad};
use core::mem::{align_of, offset_of, size_of};

#[cfg(native_device_test)]
#[path = "../device_test/texture.rs"]
mod fixture;

#[repr(C)]
#[derive(Default)]
pub(crate) struct TextureBinding {
    pub surface: *const Surface,
    pub(super) linear_filter: bool,
    pub(super) clamp_to_edge: bool,
    sampler_explicit: bool,
    min_linear: u8,
    mag_linear: u8,
    wrap_s: u8,
    wrap_t: u8,
    border: u8,
    swizzle_explicit: bool,
    swizzle: [u8; 4],
    mip_filter: u8,
    min_lod: u16,
    max_lod: u16,
    max_aniso: u8,
}

/// The explicit sampler and read swizzle selected by the Metal compiler.
#[cfg(not(test))]
#[repr(C)]
#[derive(Default)]
pub struct SamplerState {
    pub min_lod: u16,
    pub max_lod: u16,
    pub min_linear: u8,
    pub mag_linear: u8,
    pub wrap_s: u8,
    pub wrap_t: u8,
    pub border: u8,
    pub mip_filter: u8,
    pub max_aniso: u8,
    pub swizzle: [u8; 4],
}

#[cfg(not(test))]
impl TextureBinding {
    pub(crate) fn bind(&mut self, surface: *const Surface, state: &SamplerState) {
        self.surface = surface;
        self.sampler_explicit = true;
        self.min_linear = state.min_linear;
        self.mag_linear = state.mag_linear;
        self.wrap_s = state.wrap_s;
        self.wrap_t = state.wrap_t;
        self.border = state.border;
        self.mip_filter = state.mip_filter;
        self.min_lod = state.min_lod;
        self.max_lod = state.max_lod;
        self.max_aniso = state.max_aniso;
        self.swizzle_explicit = true;
        self.swizzle = state.swizzle;
    }
}

#[cfg(native_command_list)]
impl TextureBinding {
    pub(crate) fn lod_clamps(&mut self) {
        self.sampler_explicit = true;
        self.min_linear = 1;
        self.mag_linear = 1;
        self.mip_filter = 2;
        self.min_lod = 384;
        self.max_lod = 640;
        self.max_aniso = 16;
    }
}

const _: () = {
    assert!(size_of::<TextureBinding>() == 32 && align_of::<TextureBinding>() == 8);
    assert!(offset_of!(TextureBinding, linear_filter) == 8);
    assert!(offset_of!(TextureBinding, swizzle) == 17);
    assert!(offset_of!(TextureBinding, min_lod) == 22);
    assert!(offset_of!(TextureBinding, max_aniso) == 26);
};

#[repr(C)]
#[derive(Default, Clone, Copy)]
pub(crate) struct Offsets {
    pub texture: u32,
    pub sampler: u32,
}

// V3D71_Texture_Data_Formats. The shader and texture unit share the same
// underlying representation for a linear format and its sRGB counterpart.
fn texture_type(format: u32) -> u32 {
    match format {
        R8_UNORM => 0,
        R8_SNORM => 1,
        RG8_UNORM => 2,
        RG8_SNORM => 3,
        RGBA8_SNORM => 5,
        RGB565 => 6,
        RGBA4 => 7,
        RGB5A1 => 8,
        RGB10A2_UNORM | BGR10A2_UNORM => 9,
        R16F => 16,
        RG16F => 17,
        RGBA16F => 18,
        RG11B10F => 19,
        RGB9E5 => 20,
        D16 => 21,
        D32F => 23,
        D24S8 => 24,
        R32F => 29,
        RG32F => 30,
        RGBA32F => 31,
        ETC2_RGB8 | ETC2_RGB8_SRGB => 32,
        ETC2_RGB8A1 | ETC2_RGB8A1_SRGB => 33,
        EAC_R11 => 34,
        EAC_R11_SNORM => 35,
        EAC_RG11 => 36,
        EAC_RG11_SNORM => 37,
        ETC2_RGBA8 | ETC2_RGBA8_SRGB => 38,
        BC1 | BC1_SRGB => 48,
        BC2 | BC2_SRGB => 49,
        BC3 | BC3_SRGB => 50,
        ASTC_4X4..=ASTC_12X12_SRGB => 64 + (format - ASTC_4X4) % 14,
        R8_UINT => 97,
        R32_UINT => 109,
        BGR5A1 => 115,
        _ => 4, // RGBA8
    }
}

fn srgb(format: u32) -> bool {
    matches!(
        format,
        RGBA8_SRGB
            | BGRA8_SRGB
            | BC1_SRGB
            | BC2_SRGB
            | BC3_SRGB
            | ETC2_RGB8_SRGB
            | ETC2_RGB8A1_SRGB
            | ETC2_RGBA8_SRGB
            | ASTC_4X4_SRGB..
    )
}

impl TextureBinding {
    fn texture(&self, surface: &Surface, base: u32) -> [u8; 24] {
        let mut packet = [0; 24];
        let format = surface.format;
        let uif = matches!(surface.tiling, UIF_NO_XOR | UIF_XOR);
        let [r, g, b, a] = if self.swizzle_explicit {
            self.swizzle
        } else if matches!(format, D32F | D24S8 | D16) {
            [2, 0, 0, 1] // depth reads (R, 0, 0, 1)
        } else {
            [2, 3, 4, 5]
        };
        packet[..4].copy_from_slice(&(base | (u32::from(srgb(format)) << 2)).to_le_bytes());
        packet[4] = u8::from(super::swap_rb(format));
        packet[7..9].copy_from_slice(&((surface.width as u16) << 2).to_le_bytes());
        packet[9..11].copy_from_slice(&((surface.height as u16) | (1 << 14)).to_le_bytes()); // depth 1
        let kind = texture_type(format);
        packet[12] = (kind << 4) as u8;
        packet[13] = (kind >> 4) as u8 | (u8::from(uif) << 3) | (r << 4) | (g << 7);
        packet[14] = (g >> 1) | (b << 2) | (a << 5);
        if !self.sampler_explicit || self.mip_filter != 0 {
            packet[15] = surface.levels.saturating_sub(1) as u8;
        }
        if uif {
            packet[16] = 0x40
                | (u8::from(surface.tiling == UIF_XOR) << 4)
                | uif_pad(surface.height, format) as u8;
        }
        // Both chroma pointers use the 64-byte base. Chroma offsets are 1,1.
        let plane = u64::from(base >> 6);
        let chroma = 3 | (plane << 2) | (plane << 28);
        packet[17..].copy_from_slice(&chroma.to_le_bytes()[..7]);
        packet
    }

    fn sampler(&self) -> [u8; 24] {
        let mut packet = [0; 24];
        // The C API already provides LOD clamps in V3D's unsigned 4.8 form.
        // Default to a nearest mip filter, LOD 0..15 and repeat or clamp.
        let clamp = u8::from(self.clamp_to_edge);
        let nearest = u8::from(!self.linear_filter);
        packet[0] = 4 | (nearest << 1) | nearest;
        packet[3] = 0xf0;
        packet[6] = 0x40 | (clamp << 3) | clamp;
        if self.sampler_explicit {
            packet[0] = u8::from(self.mag_linear == 0)
                | (u8::from(self.min_linear == 0) << 1)
                | (u8::from(self.mip_filter != 2) << 2)
                | (u8::from(self.max_aniso > 1) << 3);
            packet[1] = self.min_lod as u8;
            packet[2] = (self.min_lod >> 8) as u8 | ((self.max_lod as u8) << 4);
            packet[3] = (self.max_lod >> 4) as u8;
            packet[6] = 0x40 | (self.wrap_t << 3) | self.wrap_s;
            let aniso = match self.max_aniso {
                0..=2 => 0,
                3..=4 => 1,
                5..=8 => 2,
                _ => 3,
            };
            packet[7] = (aniso << 5) | (self.border << 2);
        }
        packet
    }

    pub(crate) fn emit(
        &self,
        commands: &mut Commands<'_>,
        surface: &Surface,
        address: u32,
    ) -> Offsets {
        // The low five bits of both addresses carry TMU configuration.
        let texture = commands.align_state();
        commands.emit(&self.texture(surface, address));
        let sampler = commands.align_state();
        commands.emit(&self.sampler());
        Offsets { texture, sampler }
    }
}
