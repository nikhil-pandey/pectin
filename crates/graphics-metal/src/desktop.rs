//! QuartzCore layer selection and fixed-quad inputs from graphics/metal/desktop.h
//! and desktop_gpu.h at d5eb7eab. Shader names and cutoffs describe those draws.
#![forbid(unsafe_code)]

pub(crate) mod pass;

pub(crate) fn screen(width: usize, height: usize) -> bool {
    width >= 1024 && height >= 700
}

pub(crate) fn fill_shader(name: &[u8]) -> bool {
    matches!(name, b"Xhfc" | b"Xhfcx")
}

pub(crate) fn noise_table(width: usize, height: usize, format: usize, surface: bool) -> bool {
    !surface && width == 32 && height == 32 && format == 80
}

fn widget_axis(extent: usize) -> bool {
    matches!(extent, 164 | 180 | 344 | 360)
}

#[repr(u32)]
#[cfg_attr(test, derive(Debug, PartialEq))]
pub(crate) enum Action {
    Skip,
    Image,
    Fill,
}

pub(crate) struct Image {
    pub address: usize,
    pub pitch: usize,
    pub width: usize,
    pub height: usize,
    pub format: usize,
}

pub(crate) struct Layer {
    pub target: Image,
    pub source: Image,
    pub area: [usize; 2],
    pub origin: Option<[usize; 2]>,
    pub samples: usize,
    pub bound: bool,
    pub surface: bool,
    pub quad: bool,
}

impl Layer {
    pub fn action(self, shader: &[u8]) -> Action {
        let dst = self.target;
        let src = self.source;
        let desktop = screen(dst.width, dst.height);
        if !self.bound {
            let full = self.area == [dst.width, dst.height];
            return if desktop
                && full
                && self.origin.unwrap_or_default() == [0, 0]
                && fill_shader(shader)
            {
                Action::Fill
            } else {
                Action::Skip
            };
        }
        if self.samples == 0 || src.address == 0 {
            return Action::Skip;
        }
        if (dst.width >= 128 || dst.height >= 128)
            && noise_table(src.width, src.height, src.format, self.surface)
        {
            return Action::Skip;
        }
        // Refraction, backdrop blur and shadow inputs are auxiliary textures.
        if shader.starts_with(b"glass_backgrou")
            || shader.starts_with(b"TmuaBpld")
            || shader.starts_with(b"TdkfBvcm")
        {
            return Action::Skip;
        }
        if !desktop {
            let smaller = src.width < dst.width || src.height < dst.height;
            if smaller && self.origin.is_none() && !self.quad {
                return Action::Skip;
            }
        } else if widget_axis(src.width)
            && widget_axis(src.height)
            && self.origin.is_none_or(|[x, y]| x <= 12 && y <= 12)
        {
            return Action::Skip;
        }
        Action::Image
    }
}

// The generated pectin_programs.h assigns these slots in shader recipe order.
// native/desktop.h checks them against the table actually used for drawing.
#[repr(i32)]
#[derive(Clone, Copy, Default)]
pub(crate) enum Pipeline {
    #[default]
    Unsupported = -1,
    Bgra = 1,
    Half = 2,
    Xr = 3,
    Mask = 4,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Quad {
    pub pipeline: Pipeline,
    pub alpha_offset: u32,
    pub width: u32,
    pub height: u32,
    pub pitch: u32,
    pub flags: u32,
    pub alpha_pitch: u32,
}

pub(crate) fn quad(
    source: Image,
    alpha_address: usize,
    alpha_pitch: usize,
    target: Image,
    [width, height]: [usize; 2],
) -> Option<Quad> {
    if target.format != 80 || !target.pitch.is_multiple_of(4) || width < 4 || height < 4 {
        return None;
    }
    let mut alpha_offset = 0;
    let (pipeline, unit) = match source.format {
        80 | 81 => (Pipeline::Bgra, 4),
        115 => (Pipeline::Half, 8),
        1 | 10 | 11 => (Pipeline::Mask, 1),
        550 | 551 => {
            if alpha_address <= source.address {
                return None;
            }
            let offset = alpha_address - source.address;
            // At and above 64 MiB retain the existing single-plane XR dispatch.
            if offset < 64 * 1024 * 1024 {
                alpha_offset = offset as u32;
            }
            (Pipeline::Xr, 4)
        }
        554 | 555 => (Pipeline::Xr, 4),
        _ => return None,
    };
    if !source.pitch.is_multiple_of(unit) {
        return None;
    }
    // The fixed shader takes five 32-bit words. Only the main pitch is in samples.
    Some(Quad {
        pipeline,
        alpha_offset,
        width: source.width as u32,
        height: source.height as u32,
        pitch: (source.pitch / unit) as u32,
        flags: u32::from(alpha_offset != 0),
        alpha_pitch: alpha_pitch as u32,
    })
}
