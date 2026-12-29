//! WindowServer COPY_CLAMP draws, adapted from graphics/compositor/mfws_glue.inc
//! at d11b3e3. Keep the distinction between a refused blit and an empty copy.
#![forbid(unsafe_code)]

use crate::surface::Format;

pub(crate) const MAX_RECTS: usize = 96;
pub(crate) type Vertices = [[f32; 10]; 6];

#[repr(C)]
pub(crate) struct Blit {
    pub source_size: [usize; 2],
    pub target_size: [usize; 2],
    pub source_origin: [usize; 2],
    pub target_origin: [usize; 2],
    pub extent: [usize; 2],
    pub source_pixel: usize,
    pub target_pixel: usize,
}

#[repr(u32)]
#[derive(Default)]
pub(crate) enum Action {
    #[default]
    Reject,
    Empty,
    Draw,
}

#[derive(Default)]
#[repr(C)]
pub(crate) struct Quad {
    pub area: [i32; 4], // x, y, width, height
    pub uv: [f32; 4],
    pub clamp: [f32; 4],
    pub edge: i32,
    pub blend: i32,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct BlitPlan {
    pub action: Action,
    pub quad: Quad,
}

fn full_clamp([width, height]: [usize; 2]) -> [f32; 4] {
    [
        0.0,
        0.0,
        width.wrapping_sub(1) as f32,
        height.wrapping_sub(1) as f32,
    ]
}

impl Blit {
    pub(crate) fn plan(self) -> BlitPlan {
        let source = Format::from_metal(self.source_pixel, false);
        if !matches!(
            source,
            Some(Format::Bgra | Format::Rgba | Format::Rgba16Float)
        ) || source != Format::from_metal(self.target_pixel, true)
        {
            return BlitPlan::default();
        }

        // Coordinates and clipping are NSUInteger until the draw call.
        let mut extent = self.extent;
        for (axis, length) in extent.iter_mut().enumerate() {
            *length = (*length)
                .min(self.source_size[axis].saturating_sub(self.source_origin[axis]))
                .min(self.target_size[axis].saturating_sub(self.target_origin[axis]));
            if *length == 0 {
                return BlitPlan {
                    action: Action::Empty,
                    ..BlitPlan::default()
                };
            }
        }
        let [sx, sy] = self.source_origin;
        let [dx, dy] = self.target_origin;
        let [width, height] = extent;
        BlitPlan {
            action: Action::Draw,
            quad: Quad {
                area: [dx as i32, dy as i32, width as i32, height as i32],
                uv: [
                    sx as f32,
                    sy as f32,
                    (sx + width) as f32,
                    (sy + height) as f32,
                ],
                clamp: full_clamp(self.source_size),
                edge: 1,
                blend: 0,
            },
        }
    }
}

#[repr(C)]
pub(crate) struct Surfaces {
    pub source: i32,
    pub target: i32,
    pub tint: bool,
}

#[repr(C)]
#[derive(Default)]
pub(crate) struct Draw {
    pub clip: [i32; 4],
    pub clamp: [f32; 4],
    pub format: i32,
    pub edge: i32,
    pub blend: i32,
    pub count: u32,
    pub colors: bool,
}

// Two triangles with white, premultiplied modulation.
pub(crate) fn vertices(xy: [f32; 4], uv: [f32; 4], second: [f32; 4]) -> Vertices {
    [(0, 1), (2, 1), (0, 3), (2, 1), (2, 3), (0, 3)].map(|(x, y)| {
        [
            xy[x], xy[y], uv[x], uv[y], second[x], second[y], 1.0, 1.0, 1.0, 1.0,
        ]
    })
}

impl Surfaces {
    pub(crate) fn draw(
        self,
        clip: [i32; 4],
        clamp: [f32; 4],
        edge: i32,
        blend: i32,
        count: u32,
    ) -> Draw {
        // MFWS_FMT_RGBA16F_RAW preserves linear samples during the copy.
        let format = if self.source == Format::Rgba16Float as i32 {
            6
        } else {
            self.source
        };
        Draw {
            clip,
            clamp,
            format,
            edge,
            blend,
            count,
            colors: self.target == Format::Bgr10a2 as i32 || self.tint,
        }
    }

    pub(crate) fn quad(self, quad: Quad) -> (Draw, Vertices) {
        let [x, y, w, h] = quad.area;
        let clip = [x, y, x.wrapping_add(w), y.wrapping_add(h)];
        let draw = self.draw(clip, quad.clamp, quad.edge, quad.blend, 6);
        (draw, vertices(clip.map(|n| n as f32), quad.uv, [0.0; 4]))
    }

    pub(crate) fn damage(
        self,
        size: [usize; 2],
        rects: &[[i32; 4]],
        mut emit: impl FnMut(usize, Vertices),
    ) -> Draw {
        for (index, rect) in rects.iter().enumerate() {
            let xy = rect.map(|n| n as f32);
            emit(index, vertices(xy, xy, [0.0; 4]));
        }
        let clip = [0, 0, size[0] as i32, size[1] as i32];
        self.draw(clip, full_clamp(size), 1, 0, 6 * rects.len() as u32)
    }
}
